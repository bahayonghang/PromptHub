"""Check paired GPUI v3 foreground captures, separately from the v2 migration gates."""

import argparse
from collections import defaultdict
import hashlib
import json
from pathlib import Path
import re


PLAN_BYTES = Path(__file__).with_name('gpui-v3.json').read_bytes().replace(b'\r\n', b'\n')
PLAN = json.loads(PLAN_BYTES)
PLAN_SHA = hashlib.sha256(PLAN_BYTES).hexdigest()
if PLAN_SHA != '3eb593bd275155b0501c0f41adc6a303da38a72c52c1b1fb5aa0ba8815a765aa':
    raise ValueError('unreviewed GPUI v3 plan')


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def fields(obj, keys):
    require(type(obj) is dict and set(obj) == set(keys.split()), 'unexpected or missing fields')


def tick(value):
    require(type(value) is int and value > 0, 'invalid QPC stamp')
    return value


def trial(name, row, hz, following=None):
    """Score one observed input; a later intentional change cuts the stability window."""
    fields(row, 'target ready down activation interval enabled frames checked confirmed until stale')
    target, _, _, metric = PLAN['cases'][name]
    click = metric not in ('search', 'scroll')
    disabled = metric == 'disabled'
    require(row['target'] == target and row['enabled'] is not disabled and type(row['enabled']) is bool,
            'wrong or unavailable target')
    ready, down, activation, until = (tick(row[k]) for k in ('ready', 'down', 'activation', 'until'))
    ms = lambda dt: dt * 1000 / hz
    require(ready <= down <= activation < until and ms(down - ready) <= PLAN['readyMs'],
            'readiness or observation order')
    if click:
        require(abs(ms(activation - down) - PLAN['holdMs']) <= PLAN['toleranceMs'], 'incorrect button hold')
    else:
        require(down == activation, 'wrong activation clock')
    if following is None:
        checked, confirmed = tick(row['checked']), tick(row['confirmed'])
        require(activation < checked <= confirmed <= until and ms(confirmed - checked) >= PLAN['confirmMs'],
                'missing settled confirmation')
    else:
        require(row['checked'] is None and row['confirmed'] is None and until == following['down'],
                'wrong calibrated observation interval')
        checked = until
    require(row['stale'] is False and type(row['frames']) is list, 'stale publication')
    clocks = {}
    previous = down - 1
    for frame in row['frames']:
        require(type(frame) is list and len(frame) == 4 and all(type(v) is bool for v in frame[1:]), 'invalid frame')
        stamp, press, result, echo = frame
        require(previous < tick(stamp) < until, 'nonmonotone presentation')
        previous = stamp
        if stamp < activation:
            require(not result and not echo and not (disabled and press), 'premature activation')
            require(press or 'press' not in clocks, 'press regression')
            if press:
                clocks.setdefault('press', ms(stamp - down))
        else:
            require(not press and (not echo or metric == 'search') and not (disabled and result), 'wrong frame state')
            for key, matches in ((metric, result), ('echo', echo)):
                require(matches or key not in clocks, 'regression after a correct frame')
                if matches:
                    require(key in clocks or stamp <= checked, 'no match before readback')
                    clocks.setdefault(key, ms(stamp - activation))
    if disabled:
        return {}
    require(not click or 'press' in clocks, 'no held feedback')
    if metric == 'search':
        require('echo' in clocks, 'missing committed echo')
    if name == 'a' and metric not in clocks and following is not None:
        require(following['target'] == 'search-input' and 0 < ms(following['activation'] - activation) < PLAN['timeoutMs'],
                'unproven supersession')
        clocks['superseded'] = 1
    else:
        require(metric in clocks, 'missing visible outcome')
    require(max(clocks.values()) <= PLAN['timeoutMs'], 'presentation timeout')
    return clocks


def sequence(spec, rows, hz):
    burst = spec['mode'] == 'burst'
    require(type(rows) is list and len(rows) == len(spec['steps']) and (not burst or len(rows) >= 3),
            'missing or extra attempt')
    stats = defaultdict(list)
    for i, (name, row) in enumerate(zip(spec['steps'], rows)):
        actual = row['down'] - rows[i-1]['down'] if i else 0
        require(type(row['interval']) is int and row['interval'] == actual, 'wrong interval')
        if i and burst:
            elapsed = actual * 1000 / hz
            planned = spec['intervalsMs'][i-1]
            require(0 < elapsed <= 150 and abs(elapsed - planned) <= (3 if planned == 30 else PLAN['toleranceMs']),
                    'missed burst cadence')
        if i:
            require(rows[i-1]['until'] == row['down'], 'gap or overlap at next input')
        if name == 'a' and burst:
            require(spec['steps'][i+1] == 'ab', 'wrong superseding query')
        following = rows[i+1] if burst and i+1 < len(rows) else None
        stats[name].append(trial(name, row, hz, following))
    return stats


def summarize(rows):
    quota = PLAN['quota']
    require(len(rows) >= quota, 'activation quota')
    result = dict(activations=len(rows), superseded=sum(row.get('superseded', 0) for row in rows))
    metrics = set().union(*rows) - {'superseded'}
    if 'echo' in metrics:
        metrics.add('search')
    for key in sorted(metrics):
        values = sorted(row[key] for row in rows if key in row)
        n = len(values)
        require(n >= quota, 'incomplete metric quota')
        p95 = values[(95*n-1)//100]
        limit = PLAN['budgetsMs'].get(key)
        result[key] = dict(n=n, p95=p95, maximum=values[-1],
                           outliers=sum(v > limit for v in values) if limit else None,
                           passed=p95 <= limit if limit else None)
    return result


def digest(text, n=64):
    require(type(text) is str and re.fullmatch(f'[0-9a-f]{{{n}}}', text), 'invalid build or run ID')


def identity(header, pins, size, approvals=None):
    fields(header, 'version method run planSha256 snapshotSha256 databaseSha256 size frequency pair installed launch environment')
    fields(pins, 'adapter profile delivery source exeSha256 helperSha256 recorderSha256 installationSha256')
    require(header['version'] == 3 and header['method'] == PLAN['method'] and header['planSha256'] == PLAN_SHA and
            type(header['size']) is int and header['size'] == size and header['snapshotSha256'] == PLAN['snapshots'][str(size)],
            'wrong plan or fixture')
    digest(header['run'], 32)
    digest(header['databaseSha256'])
    tick(header['frequency'])
    tick(header['launch'])
    require(pins == header['pair'] and pins['adapter'] == 'gpui' and pins['profile'] == 'release' and
            pins['delivery'] in ('development', 'nsis', 'msi'), 'wrong adapter, pair or delivery')
    digest(pins['source'], 40)
    for key in ('exeSha256', 'helperSha256', 'recorderSha256'):
        digest(pins[key])
    require(pins['exeSha256'] != pins['helperSha256'], 'invalid pair')
    if pins['delivery'] == 'development':
        require(pins['installationSha256'] is None and header['installed'] is None and approvals is None,
                'not a development capture')
    else:
        digest(pins['installationSha256'])
        proof = header['installed']
        fields(proof, 'installationSha256 receiptSha256 processSha256 helperSha256 ownerMatches visible registered testRoots installedPair')
        digest(proof['receiptSha256'])
        require(type(approvals) is dict and approvals.get(header['run']) == proof['receiptSha256'],
                'unapproved installed handoff')
        require(proof['installationSha256'] == pins['installationSha256'] and proof['processSha256'] == pins['exeSha256']
                and proof['helperSha256'] == pins['helperSha256'] and proof['ownerMatches'] is True
                and proof['registered'] is True and proof['installedPair'] is True and proof['visible'] is True
                and proof['testRoots'] is False, 'unverified installation')
    env = header['environment']
    fields(env, 'machine power winBuild cpuCount memoryMiB gpuVendor gpuDevice width height refreshHz dpi dotnet')
    digest(env['machine'], 32)
    digest(env['power'], 32)
    for key in ('winBuild', 'cpuCount', 'memoryMiB', 'gpuVendor', 'gpuDevice', 'width', 'height'):
        tick(env[key])
    require(env['dpi'] == 96 and env['refreshHz'] == 60 and env['width'] >= 1280 and env['height'] >= 900
            and re.fullmatch(r'10\.\d+\.\d+', env['dotnet']), 'wrong recording environment')


def decode(data):
    def unique(pairs):
        obj = dict(pairs)
        require(len(obj) == len(pairs), 'duplicate JSON property')
        return obj
    return json.loads(data, object_pairs_hook=unique)


def rectangle(obj):
    fields(obj, 'X Y Width Height')
    require(all(type(v) is int and v >= 0 for v in obj.values()), 'invalid measured geometry')
    x, y, w, h = (obj[k] for k in ('X', 'Y', 'Width', 'Height'))
    return x, y, x+w, y+h


def observation(name, obs, row, header, calibrated, client):
    fields(obs, 'name began ready down activation target point control source viewport row anchor state')
    target, source, outcome, metric = PLAN['cases'][name]
    require((obs['name'], obs['source'], obs['target']) == (name, source, target) and
            all(obs[k] == row[k] for k in ('down', 'activation', 'ready')), 'wrong route or event')
    start = header['launch'] if name == 'startup' else tick(obs['began'])
    budget = PLAN['startupMs'] if name == 'startup' else PLAN['readyMs']
    require(header['launch'] <= tick(obs['began']) <= row['ready'] <= row['down'] and
            (row['down']-start)*1000 <= budget*header['frequency'], 'readiness deadline')
    if name == 'startup':
        require((row['down']-row['ready'])*1000 <= PLAN['toleranceMs']*header['frequency'], 'delayed first click')
    x, y, right, bottom = rectangle(obs['control'])
    require(client[0] <= x < right <= client[2] and client[1] <= y < bottom <= client[3], 'offscreen control')
    px, py = obs['point']
    require(type(px) is int and type(py) is int and
            ((px, py) == (0, 0) if metric == 'search' else x <= px < right and y <= py < bottom), 'missed hit')
    if calibrated:
        require(all(obs[k] is None for k in ('state', 'viewport', 'row', 'anchor')), 'unexpected burst polling')
        return
    state = {'abc': 'no-matches', 'down': 'library', 'saved-on': 'general-on', 'saved-off': 'general-off'}.get(outcome, outcome)
    if state == 'library' and header['size'] == 0:
        state = 'empty'
    require(obs['state'] == state, 'wrong observed outcome')
    view, first = rectangle(obs['viewport']), rectangle(obs['row'])
    if state in ('library', 'grid', 'favorites', 'a', 'ab'):
        require(client[0] <= view[0] <= first[0] < first[2] <= view[2] <= client[2] and
                client[1] <= view[1] <= first[1] < first[3] <= view[3] <= client[3], 'row outside viewport')
        step = PLAN['querySteps']['all' if state in ('library', 'grid') else state]
        if metric == 'scroll':
            require(re.fullmatch('PH[0-9]{5}', obs['anchor']) and
                    1 <= int(obs['anchor'][2:]) <= min(header['size'], 50), 'wrong scroll anchor')
        else:
            require(obs['anchor'] == f'PH{step:05}', 'wrong first row')
    else:
        require(view == first == (0, 0, 0, 0) and obs['anchor'] == '', 'unexpected mounted rows')


def linked_dispatch(proof, trace_sha, lines):
    """Join independent handler events to SendInput tags, never to visible transition counts."""
    fields(proof, 'traceSha256 complete dropped handlers')
    require(proof['traceSha256'] == trace_sha and proof['complete'] is True and
            type(proof['dropped']) is int and proof['dropped'] == 0 and type(proof['handlers']) is list,
            'unlinked or incomplete dispatch trace')
    events = {}
    for event in proof['handlers']:
        fields(event, 'input target effect handled state layout paint')
        tag = tick(event['input'])
        require(tag not in events, 'duplicate handler')
        events[tag] = event
    for group in lines[1:-1]:
        for obs, row in zip(group['observations'], group['attempts'], strict=True):
            if not row['enabled']:
                continue
            event = events.pop(row['activation'], None)
            require(event and event['target'] == row['target'] and event['effect'] == PLAN['cases'][obs['name']][2],
                    'lost or misdirected handler')
            # Superseded queries still require a handler and the committed echo.
            first = next((frame[0] for frame in row['frames'] if frame[2]), None)
            if first is None:
                first = next((frame[0] for frame in row['frames'] if frame[3]), None)
            require(first and row['activation'] <= tick(event['handled']) <= tick(event['state']) <=
                    tick(event['layout']) <= tick(event['paint']) <= first, 'uncorrelated handler or paint')
    require(not events, 'unexpected or disabled handler')


def recording(data, pins, size, stats, approvals, dispatch=None):
    lines = [decode(line) for line in data.splitlines()]
    groups = [s for s in PLAN['sequences'] if size or not s.get('populated')]
    require(len(lines) == len(groups)+2, 'partial or extra records')
    header = lines[0]
    identity(header, pins, size, approvals)
    env = header['environment']
    client = rectangle(lines[1]['client'])
    require(client[2] - client[0] == 1200 and client[3] - client[1] == 800 and
            client[2] <= env['width'] and client[3] <= env['height'], 'wrong client geometry')
    previous = None
    calibrated_cases = {}
    for index, (spec, group) in enumerate(zip(groups, lines[1:-1])):
        fields(group, 'index mode client setup observations attempts')
        require(rectangle(group['client']) == client, 'client moved')
        attempts, observations, setup = (group[k] for k in ('attempts', 'observations', 'setup'))
        require(type(group['index']) is int and group['index'] == index and group['mode'] == spec['mode']
                and len(observations) == len(spec['steps']) and type(setup) is list, 'incorrect sequence')
        series = sequence(spec, attempts, header['frequency'])
        search = spec['steps'][0] == 'a'
        reset_scroll = spec['steps'][0] == 'scroll' and group['mode'] == 'single'
        if search:
            require(len(setup) == 3 and tick(setup[0]) < tick(setup[1]) <= attempts[0]['ready']
                    and tick(setup[2]) == attempts[-1]['until'], 'missing focus/reset')
        elif reset_scroll:
            require(len(setup) == len(attempts) and setup[0] == attempts[-1]['until'] and
                    all(tick(a) < tick(b) for a, b in zip(setup, setup[1:])), 'missing scroll reset')
        else:
            require(not setup, 'unexpected setup')
        boundary = setup[0] if search else attempts[0]['down']
        if previous is not None:
            require(previous == boundary, 'unobserved gap between groups')
        else:
            require(header['launch'] <= boundary, 'input before launch')
        if index and lines[index]['setup']:
            require(lines[index]['setup'][-1] < boundary, 'overlapping setup')
        previous = None if setup else attempts[-1]['until']
        for i, (name, obs, row) in enumerate(zip(spec['steps'], observations, attempts, strict=True)):
            burst = group['mode'] == 'burst'
            observation(name, obs, row, header, burst and i+1 < len(attempts), client)
            key = (name, i if name == 'scroll' else 0)
            if burst:
                require(calibrated_cases.get(key) == obs['control'], 'missing or mismatched calibration')
            else:
                calibrated_cases[key] = obs['control']
        for name, rows in series.items():
            stats[spec['mode'] + '/' + name].extend(rows)
    fields(lines[-1], 'complete end')
    require(lines[-1]['complete'] is True and tick(lines[-1]['end']) == previous, 'incomplete capture')
    if dispatch is not None:
        linked_dispatch(dispatch[header['run']], hashlib.sha256(data).hexdigest(), lines)
    return header


def compare(size, before, baseline, after, candidate, approvals=None, dispatch=None):
    require(baseline['source'] == PLAN['baseline'] != candidate['source'] and
            baseline['delivery'] == candidate['delivery'] and baseline['recorderSha256'] == candidate['recorderSha256'],
            'wrong source, delivery or recorder')
    report = dict(version=3, size=size, planSha256=PLAN_SHA)
    runs = set()
    common = None
    for role, directory, pins in (('baseline', before, baseline), ('candidate', after, candidate)):
        stats, traces = defaultdict(list), {}
        for path in sorted(directory.iterdir()):
            require(path.is_file() and not path.is_symlink() and path.suffix == '.jsonl', 'unexpected capture entry')
            data = path.read_bytes()
            header = recording(data, pins, size, stats, approvals, dispatch)
            require(header['run'] not in runs, 'duplicate run')
            runs.add(header['run'])
            traces[header['run']] = hashlib.sha256(data).hexdigest()
            conditions = {k: header[k] for k in ('snapshotSha256', 'databaseSha256', 'frequency', 'environment')}
            if common is None:
                common = conditions
            require(conditions == common, 'unmatched environment or fixture')
        require(len(traces) >= PLAN['quota'], 'startup quota')
        metrics = {key: summarize(values) if key != 'single/disabled' else dict(probes=len(values))
                   for key, values in sorted(stats.items())}
        passed = all(not isinstance(m, dict) or m['passed'] is not False for entry in metrics.values() for m in entry.values())
        report[role] = dict(pair=pins, traces=traces, metrics=metrics, withinBudgets=passed,
                            dispatch='linked' if dispatch is not None else 'unverified',
                            passed=passed if dispatch is not None else None)
    require(len(report['baseline']['traces']) == len(report['candidate']['traces']), 'unpaired launch count')
    if approvals is not None:
        require(set(approvals) == runs and len(set(approvals.values())) == len(runs), 'unmatched receipt set')
    if dispatch is not None:
        require(type(dispatch) is dict and set(dispatch) == runs, 'unmatched dispatch set')
    report.update(common)
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--size', type=int, choices=tuple(map(int, PLAN['snapshots'])), required=True)
    for role in ('baseline', 'candidate'):
        parser.add_argument('--'+role, type=Path, nargs=2, metavar=('SHARD_DIR', 'PINS'), required=True)
    parser.add_argument('--installed-receipts', type=Path, help='approved run ID to #60 handoff SHA-256 map')
    parser.add_argument('--dispatch-evidence', type=Path, help='independent run ID to linked handler trace map')
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    try:
        report = compare(args.size, args.baseline[0], decode(args.baseline[1].read_bytes()),
                         args.candidate[0], decode(args.candidate[1].read_bytes()),
                         decode(args.installed_receipts.read_bytes()) if args.installed_receipts else None,
                         decode(args.dispatch_evidence.read_bytes()) if args.dispatch_evidence else None)
        with args.output.open('x', encoding='utf-8') as out:
            json.dump(report, out, indent=2, allow_nan=False)
            out.write('\n')
    except (ValueError, TypeError, KeyError, IndexError, OverflowError, OSError) as error:
        # Do not print private paths or untrusted provider values.
        parser.error(f'invalid capture or archive ({type(error).__name__}); preserve all inputs')
    if not report['candidate']['withinBudgets']:
        return 1
    return 0 if report['candidate']['passed'] else 3


if __name__ == '__main__':
    raise SystemExit(main())

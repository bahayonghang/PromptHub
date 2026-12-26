"""Check unscored, anonymized Windows UIA walks against the legacy v1 manifests."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import re
import sys

NATIVE = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(NATIVE))
from capture.score import page, read_manifest
from native_reference import Invalid, reference, require, unique


def observed_page(walk):
    """Join overlapping viewports, without sorting, filling gaps or dropping duplicate rows."""
    require(type(walk) is list and walk, 'missing UIA observations')
    bounds = walk[0]['range']
    require(len(bounds) == 3 and all(type(n) is int and n >= 0 for n in bounds), 'bad range')
    first, last, total = bounds
    require(first == int(total > 0) and last == min(50, total), 'not the first page')
    ids = []
    for view in walk:
        require(view['range'] == bounds, 'range changed during walk')
        rows = view['rows']
        require(type(rows) is list and all(re.fullmatch(r'PH[0-9]{5}', row) for row in rows),
                'expected synthetic IDs only')
        if ids:
            require(rows and rows[0] in ids, 'no overlap between viewports')
            overlap = ids[ids.index(rows[0]):]
            require(len(rows) > len(overlap) and rows[:len(overlap)] == overlap,
                    'inconsistent overlap or no forward progress')
            rows = rows[len(overlap):]
        require(rows or (total == 0 and len(walk) == 1), 'missing results')
        ids.extend(rows)
    require(len(ids) == last == len(set(ids)), 'incomplete or repeated rows')
    return {'layout': 'list', 'total': total, 'anchor': ids[0] if ids else None, 'pageIds': ids}


def verify_switch(actions, steps):
    """The first presented viewport proves the anchor; the rest prove the whole page."""
    require(len(steps) == len(actions), 'missing or extra layout step')
    for step, action in zip(steps, actions):
        require(step['action'] == action['id'], 'wrong layout action')
        require(step['container'] in ('prompt-list', 'prompt-grid'), 'unknown presentation')
        result = observed_page(step['views'])
        require(step['anchor'] in step['views'][0]['rows'], 'anchor not in initial viewport')
        result.update(layout=step['container'].removeprefix('prompt-'), anchor=step['anchor'])
        page(result, action['expected'])


def validate(trace, layout=False):
    size = trace['size']
    require(type(size) is int and size in (25, 10000), 'unexpected sample')
    manifest, raw = read_manifest(NATIVE, size, reference(NATIVE))
    # Retain the exact bytes consumed on Windows even in a later LF checkout.
    require(trace['lineEndings'] in ('lf', 'crlf'), 'missing manifest encoding')
    raw = raw.replace(b'\r\n', b'\n')
    if trace['lineEndings'] == 'crlf':
        raw = raw.replace(b'\n', b'\r\n')
    require(trace['manifestSha256'] == sha256(raw).hexdigest()
            and trace['snapshotSha256'] == manifest['snapshotSha256'], 'wrong inputs')
    switches = ('list-grid', 'grid-list')
    cases = [case for case in manifest['cases']
             if case['id'] != 'scroll' and (case['id'] in switches) == layout]
    require(list(trace['walks']) == [case['id'] for case in cases], 'missing or reordered case')
    for case in cases:
        walk = trace['walks'][case['id']]
        if layout:
            verify_switch(case['actions'], walk)
            continue
        action = case['actions'][-1]
        require(walk['action'] == action['id'], 'wrong action')
        page(observed_page(walk['views']), action['expected'])


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('record', type=Path)
    parser.add_argument('--layout', action='store_true', help='verify both layout transitions')
    args = parser.parse_args()
    record = json.loads(args.record.read_bytes(), object_pairs_hook=unique)
    traces = record['layoutTraces' if args.layout else 'searchTraces']
    require([trace['size'] for trace in traces] == [25, 10000], 'both samples required')
    for trace in traces:
        validate(trace, args.layout)
        print(f"{trace['size']}: {len(trace['walks'])} unscored first-page walks matched")

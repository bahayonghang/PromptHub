import copy
import json
from pathlib import Path
import tempfile
import unittest

import gpui_score as score


def sample(target='nav-settings', outcome='general-on', start=1000):
    return dict(target=target, ready=start-5, down=start, dispatch=start+70, interval=0,
                enabled=True, effects=[outcome], frames=[[start+10, True, False, False],
                [start+60, True, False, False], [start+90, False, True, False]],
                checked=start+100, confirmed=start+350, stale=False)


class Trial(unittest.TestCase):
    def test_release_is_not_button_down_or_last_frame(self):
        row = sample()
        row['frames'].append([1250, False, True, False])
        self.assertEqual(score.trial('settings', row, 1000), {'press': 10, 'page': 20})
        for patch in (dict(target='nav-palette'), dict(effects=[]), dict(effects=['general-on'] * 2),
                      dict(effects=['appearance']), dict(enabled=False), dict(stale=True),
                      dict(dispatch=1000), dict(ready=1001), dict(confirmed=1150)):
            with self.subTest(patch=patch), self.assertRaises(ValueError):
                score.trial('settings', row | patch, 1000)

    def test_a_final_screen_cannot_erase_missing_press_regression_or_timeout(self):
        row = sample()
        for frames in [row['frames'][2:], row['frames'] + [[1200, False, False, False], [1220, False, True, False]],
                       row['frames'][:1] + [[1020, False, False, False]] + row['frames'][1:],
                       row['frames'][:2] + [[2071, False, True, False]]]:
            with self.subTest(frames=frames), self.assertRaises(ValueError):
                score.trial('settings', row | dict(frames=frames, checked=2080, confirmed=2340), 1000)


def query(term, start, finish, publish=True):
    frames = [[start+12, False, False, True]]
    if publish:
        frames.append([start+55, False, True, True])
    return dict(target='search-input', ready=start-2, down=start, dispatch=start, interval=0,
                enabled=True, effects=[term] if publish else [], frames=frames, checked=finish,
                confirmed=finish if term != 'abc' else finish+250, stale=False)


class Series(unittest.TestCase):
    def setUp(self):
        self.rows = [query('a', 1000, 1029, False), query('ab', 1030, 1160), query('abc', 1170, 1250)]
        self.rows[1]['interval'] = 30
        self.rows[2]['interval'] = 140
        self.spec = dict(mode='burst', steps=['a', 'ab', 'abc'], intervalsMs=[30, 140])

    def test_overlapping_queries_keep_echo_but_not_superseded_results(self):
        stats = score.sequence(self.spec, self.rows, 1000)
        self.assertEqual(stats['a'], [{'echo': 12, 'superseded': 1}])
        self.assertEqual(stats['ab'], [{'echo': 12, 'search': 55}])
        for i, patch in [(1, dict(interval=29)), (1, dict(target='search-clear')),
                         (1, dict(effects=[])), (2, dict(stale=True)), (2, dict(effects=['a']))]:
            rows = copy.deepcopy(self.rows)
            rows[i].update(patch)
            with self.subTest(patch=patch), self.assertRaises(ValueError):
                score.sequence(self.spec, rows, 1000)
        with self.assertRaises(ValueError):
            score.sequence(self.spec, self.rows[:-1], 1000)
        with self.assertRaises(ValueError):
            score.trial('a', query('a', 1000, 1010, False) | dict(confirmed=1270), 1000)

    def test_cadence_is_measured_not_claimed(self):
        rows = [sample(), sample('appearance', 'appearance', 1151), sample('back', 'library', 1291)]
        for i in (0, 1):
            rows[i]['confirmed'] = rows[i]['checked']
        rows[1]['interval'], rows[2]['interval'] = 151, 140
        spec = dict(mode='burst', steps=['settings', 'appearance', 'back'], intervalsMs=[140, 140])
        with self.assertRaisesRegex(ValueError, 'cadence'):
            score.sequence(spec, rows, 1000)

    def test_quota_is_per_case_and_metric_not_pool_or_input_count(self):
        rows = [dict(echo=10, search=200)] * 95 + [dict(echo=18, search=201)] * 5
        result = score.summarize(rows + [dict(echo=10, superseded=1)])
        self.assertEqual(result['search'], dict(n=100, p95=200, maximum=201, outliers=5, passed=True))
        self.assertEqual(result['superseded'], 1)
        self.assertFalse(score.summarize(rows[1:] + [dict(echo=10, search=999)])['search']['passed'])
        with self.assertRaises(ValueError):
            score.summarize(rows[1:] + [dict(echo=10, superseded=1)])
        with self.assertRaises(ValueError):
            score.summarize([dict(echo=10, superseded=1)] * 100)

    def test_disabled_probe_firing_is_not_a_success(self):
        probe = sample('page-previous') | dict(enabled=False, frames=[], effects=[])
        self.assertEqual(score.trial('disabled', probe, 1000), {})
        with self.assertRaises(ValueError):
            score.trial('disabled', probe | dict(effects=['library']), 1000)


class Identity(unittest.TestCase):
    def setUp(self):
        self.pins = dict(adapter='gpui', profile='release', delivery='development', source=score.PLAN['baseline'],
                         exeSha256='1'*64, helperSha256='2'*64, recorderSha256='3'*64, installationSha256=None)
        self.header = dict(version=3, method='gpui-uia-sendinput-dxgi-v3', run='f'*32,
                           planSha256=score.PLAN_SHA, snapshotSha256=score.PLAN['snapshots']['25'],
                           databaseSha256='7'*64, size=25, frequency=10000000, pair=self.pins, installed=None,
                           launch=100, environment=dict(machine='a'*32, power='b'*32, winBuild=26100, cpuCount=12,
                            memoryMiB=8192, gpuVendor=4318, gpuDevice=111, width=1920, height=1080,
                            refreshHz=60, dpi=96, dotnet='10.0.1'))

    def test_wrong_adapter_pair_and_smoke_cannot_score(self):
        score.identity(self.header, self.pins, 25)
        for patch in (dict(adapter='web'), dict(profile='smoke'), dict(helperSha256='0'*64),
                      dict(source='e'*40), dict(delivery='msi')):
            with self.subTest(patch=patch), self.assertRaises(ValueError):
                score.identity(self.header | dict(pair=self.pins | patch), self.pins, 25)

    def test_installed_needs_independent_installation_process_window_and_helper(self):
        pins = self.pins | dict(delivery='nsis', installationSha256='5'*64)
        proof = dict(installationSha256='5'*64, processSha256='1'*64, helperSha256='2'*64, receiptSha256='a'*64,
                     ownerMatches=True, visible=True, registered=True, testRoots=False, installedPair=True)
        header = self.header | dict(pair=pins, installed=proof)
        approved = {header['run']: 'a'*64}
        score.identity(header, pins, 25, approved)
        with self.assertRaises(ValueError):
            score.identity(header, pins, 25)
        for patch in (dict(receiptSha256='9'*64), dict(ownerMatches=False), dict(visible=False), dict(testRoots=True), dict(registered=False),
                      dict(installedPair=False), dict(helperSha256='1'*64), dict(processSha256='2'*64)):
            with self.subTest(patch=patch), self.assertRaises(ValueError):
                score.identity(header | dict(installed=proof | patch), pins, 25, approved)
        with self.assertRaises(ValueError):
            score.identity(header | dict(installed=None), pins, 25, approved)

    def test_measured_client_viewport_and_first_row_must_contain_the_hit_and_expected_result(self):
        def box(x, y, w, h):
            return dict(X=x, Y=y, Width=w, Height=h)
        row = sample('filter-favorites', 'favorites')
        obs = dict(name='favorites', began=990, ready=995, down=1000, dispatch=1070, target=row['target'],
                   point=[104, 120], control=box(80, 110, 130, 36), source='library',
                   viewport=box(260, 130, 900, 540), row=box(260, 132, 440, 68), anchor='PH00005', state='favorites')
        for patch in ({}, dict(anchor='PH00001'), dict(point=[50, 65]), dict(row=box(100, 132, 440, 68)),
                      dict(state='loading'), dict(state='failure'), dict(state='no-matches')):
            with self.subTest(patch=patch):
                def observe():
                    score.observation('favorites', obs | patch, row, self.header, False, (40, 40, 1240, 840))
                if patch:
                    with self.assertRaises(ValueError):
                        observe()
                else:
                    observe()


    def test_paired_empty_shards_require_frozen_order_all_launches_and_same_environment(self):
        def trace(header):
            lines = [header]
            start = 1000
            for spec in score.PLAN['sequences']:
                if spec.get('populated'):
                    continue
                group = dict(index=len(lines)-1, mode=spec['mode'], client=box(40, 40, 1200, 800),
                             setup=[], observations=[], attempts=[])
                for i, name in enumerate(spec['steps']):
                    target, source, outcome, _ = score.PLAN['cases'][name]
                    row = sample(target, outcome, start)
                    burst = spec['mode'] == 'burst'
                    row['interval'] = (140 if burst else 450) if i else 0
                    if burst and i+1 < len(spec['steps']):
                        row['confirmed'] = row['checked']
                    group['attempts'].append(row)
                    group['observations'].append(dict(name=name, began=start-15, ready=row['ready'], down=start,
                        dispatch=row['dispatch'], target=target, point=[100, 100], control=box(80, 80, 40, 40),
                        source=source, viewport=box(), row=box(), anchor='',
                        state='empty' if outcome == 'library' else outcome.replace('saved-', 'general-')))
                    start += 140 if burst and i+1 < len(spec['steps']) else 450
                lines.append(group)
            lines.append(dict(complete=True, end=start))
            return lines

        def box(x=0, y=0, w=0, h=0):
            return dict(X=x, Y=y, Width=w, Height=h)

        header = self.header | dict(size=0, snapshotSha256=score.PLAN['snapshots']['0'], frequency=1000)
        candidate = self.pins | dict(source='f'*40, exeSha256='6'*64)
        with tempfile.TemporaryDirectory() as temp:
            dirs = [Path(temp) / role for role in ('baseline', 'candidate')]
            for j, directory in enumerate(dirs):
                directory.mkdir()
                for i in range(100):
                    run = f'{j*100+i:032x}'
                    data = trace(header | dict(pair=[self.pins, candidate][j], run=run))
                    (directory / f'{i}.jsonl').write_text(''.join(json.dumps(v)+'\n' for v in data), 'utf-8')
            def compare():
                return score.compare(0, dirs[0], self.pins, dirs[1], candidate)
            report = compare()
            self.assertTrue(report['candidate']['passed'])
            self.assertEqual(report['baseline']['metrics']['single/startup']['page']['n'], 100)
            last = dirs[1] / '99.jsonl'
            lines = last.read_text('utf-8').splitlines()
            for idx, patch in [(0, dict(environment=header['environment'] | dict(power='9'*32))),
                               (1, dict(index=7)), (1, dict(client=box(40, 40, 900, 800))),
                               (2, dict(observations=[])), (-1, dict(complete=False))]:
                altered = lines[:]
                altered[idx] = json.dumps(json.loads(lines[idx]) | patch)
                last.write_text('\n'.join(altered)+'\n', 'utf-8')
                with self.assertRaises(ValueError):
                    compare()
            last.unlink()
            with self.assertRaises(ValueError):
                compare()


if __name__ == '__main__':
    unittest.main()

"""Exercise both fixture sizes through the same CLI used for capture."""

import json
from pathlib import Path
import subprocess
import sys
import unittest


HERE = Path(__file__).resolve().parent


class FixtureTests(unittest.TestCase):
    def test_two_fresh_libraries_replay_all_pinned_cases(self):
        result = subprocess.run(
            [sys.executable, '-B', HERE / 'generate.py', '--check'],
            check=True, stdout=subprocess.PIPE, text=True,
        )
        report = json.loads(result.stdout)
        # Worked first-page examples include private PH00011 in a folder but
        # exclude private PH00022 from Atlas. A tag substring is not membership.
        samples = {
            'search-zero': ((0, 0), []),
            'search-broad': ((11, 4546), [2, 4, 6, 8, 10, 12, 14, 16, 18, 20, 24]),
            'search-narrow': ((1, 1), [7]),
            'search-ime': ((4, 1299), [3, 10, 17, 24]),
            'folder': ((8, 3333), [2, 5, 8, 11, 14, 17, 20, 23]),
            'tag': ((6, 2500), [4, 8, 12, 16, 20, 24]),
            'favorite': ((5, 2000), [5, 10, 15, 20, 25]),
        }
        for index, size in enumerate((25, 10000)):
            manifest = json.loads((HERE / 'v1' / f'{size}.json').read_text('utf-8'))
            self.assertEqual(report[str(size)], [manifest['snapshotSha256']] * 2)
            outcomes = {case['id']: case['actions'][-1]['expected'] for case in manifest['cases']}
            self.assertEqual(outcomes['startup']['total'], size)
            self.assertEqual(outcomes['startup']['pageIds'],
                             [f'PH{i:05}' for i in range(1, min(size, 50) + 1)])
            for case, (counts, first) in samples.items():
                with self.subTest(size=size, case=case):
                    expected = outcomes[case]
                    self.assertEqual(expected['total'], counts[index])
                    self.assertEqual(len(expected['pageIds']), min(counts[index], 50))
                    self.assertEqual(expected['pageIds'][:len(first)], [f'PH{i:05}' for i in first])
                    self.assertEqual(expected['anchor'], f'PH{first[0]:05}' if first else None)
            self.assertEqual(outcomes['list-grid'], {**outcomes['startup'], 'layout': 'grid'})
            self.assertEqual(outcomes['grid-list'], outcomes['startup'])
            self.assertEqual(outcomes['scroll'], outcomes['startup'])


if __name__ == '__main__':
    unittest.main()

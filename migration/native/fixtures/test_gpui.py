import json
import sqlite3
import unittest
from contextlib import closing

import gpui


class SyntheticLibraries(unittest.TestCase):
    def test_fresh_roots_match_real_fts_and_favorite_counts(self):
        for size, a, ab, favorites in [(0, 0, 0, 0), (25, 12, 6, 5), (10000, 5000, 2500, 2000)]:
            with self.subTest(size=size), gpui.fixture(size) as root:
                marker = json.loads((root / 'fixture.json').read_bytes())
                self.assertEqual(marker['size'], size)
                with closing(sqlite3.connect((root / 'data/prompthub.db').as_uri() + '?mode=ro', uri=True)) as db:
                    self.assertEqual(db.execute('select count(*) from prompts').fetchone(), (size,))
                    self.assertEqual(db.execute('select count(*) from prompt_versions').fetchone(), (size,))
                    for term, count in [('a', a), ('ab', ab), ('abc', 0)]:
                        self.assertEqual(db.execute('select count(*) from prompts_fts where prompts_fts match ?',
                                                    (term,)).fetchone(), (count,))
                    self.assertEqual(db.execute('select count(*) from prompts where is_favorite').fetchone(),
                                     (favorites,))
                if size:
                    self.assertEqual(marker['results']['ab']['ids'][:2], ['PH00004', 'PH00008'])
                self.assertEqual(marker['results']['abc'], {'total': 0, 'ids': []})
            self.assertFalse(root.exists())

    def test_frozen_queries_agree_with_every_measured_first_page(self):
        with gpui.fixture(25) as root:
            results = json.loads((root / 'fixture.json').read_bytes())['results']
            self.assertEqual(set(results), set(gpui.PLAN['querySteps']))
            for term, step in gpui.PLAN['querySteps'].items():
                page = results[term]
                self.assertEqual(page['total'], 25 // step if step else 0)
                self.assertEqual(page['ids'], [f'PH{i:05}' for i in range(step, 26, step)] if step else [])

    def test_wrong_favorite_membership_with_correct_count_fails_verification(self):
        with closing(sqlite3.connect(':memory:')) as db:
            gpui.populate(db, 25)
            db.execute("UPDATE prompts SET is_favorite = NOT is_favorite WHERE id IN ('PH00001','PH00005')")
            with self.assertRaisesRegex(ValueError, 'synthetic query mismatch'):
                gpui.verify(db, 25)

    def test_deterministic_identity_and_no_arbitrary_library_sizes(self):
        with gpui.fixture(25) as first, gpui.fixture(25) as second:
            self.assertNotEqual(first, second)
            self.assertEqual((first / 'fixture.json').read_bytes(), (second / 'fixture.json').read_bytes())
        with self.assertRaises(ValueError), gpui.fixture(24):
            self.fail('invalid size was accepted')


if __name__ == '__main__':
    unittest.main()

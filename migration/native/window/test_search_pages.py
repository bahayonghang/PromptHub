"""Functional checks for the native window, separate from timing qualification."""
from copy import deepcopy
import unittest

from search_pages import Invalid, observed_page, verify_switch


class SearchPageTests(unittest.TestCase):
    def test_only_an_unbroken_walk_proves_the_order_and_total(self):
        ids = [f"PH{i:05}" for i in range(1, 5)]
        first = {"range": [1, 4, 4], "rows": ids[:2]}
        last = {"range": [1, 4, 4], "rows": ids[1:]}
        self.assertEqual(observed_page([first, last]), {
            "layout": "list", "total": 4, "anchor": ids[0], "pageIds": ids,
        })
        for walk in ([first], [first, {**last, "rows": ids[-1:]}],
                     [first, {**last, "range": [1, 4, 5]}],
                     [first, {**last, "rows": [ids[1], ids[0], ids[3]]}],
                     [first, {**last, "rows": [ids[1], "private", ids[3]]}]):
            with self.subTest(walk=walk), self.assertRaises(Invalid):
                observed_page(walk)

    def test_view_switch_requires_the_presented_layout_anchor_and_order_at_each_step(self):
        ids = ['PH00001', 'PH00002']
        views = [{'range': [1, 2, 2], 'rows': ids}]
        layouts = ('list', 'grid', 'list')
        actions = [
            {'id': str(i), 'expected': {
                'layout': layout, 'total': 2, 'anchor': ids[0], 'pageIds': ids,
            }} for i, layout in enumerate(layouts)
        ]
        steps = [
            {'action': str(i), 'container': f'prompt-{layout}', 'anchor': ids[0], 'views': views}
            for i, layout in enumerate(layouts)
        ]
        verify_switch(actions, steps)
        for index, change in [
            (1, {'container': 'prompt-list'}),
            (2, {'anchor': ids[1]}),
            (2, {'views': [{'range': [1, 2, 2], 'rows': ids[::-1]}]}),
            (2, {'action': '1'}),
        ]:
            with self.subTest(change=change), self.assertRaises(Invalid):
                broken = deepcopy(steps)
                broken[index].update(change)
                verify_switch(actions, broken)
        with self.assertRaises(Invalid):
            verify_switch(actions, steps[1:])

    def test_an_empty_state_cannot_be_a_disappearing_page(self):
        empty = {"range": [0, 0, 0], "rows": []}
        self.assertEqual(observed_page([empty])["total"], 0)
        for walk in ([], [empty, empty], [{**empty, "rows": ["PH00001"]}],
                     [{**empty, "range": [1, 50, 300]}]):
            with self.subTest(walk=walk), self.assertRaises(Invalid):
                observed_page(walk)

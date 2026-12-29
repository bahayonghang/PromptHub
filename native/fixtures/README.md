# GPUI v3 fixtures

For the [GPUI foreground recorder](../capture/README.md#gpui-foreground-replay-v3-50--60),
run `python -B -X utf8 native/fixtures/test_gpui.py` for disposable
checks or `python -B -X utf8 native/fixtures/gpui.py --size 25`
for one retained synthetic root. Sizes 0, 25 and 10000 use the frozen
[plan](../capture/gpui-v3.json). Its `querySteps`
defines the first ID and stride for each ordered result (`0` means empty).
The generator checks SQLite and FTS counts, ordered page IDs and the pinned
logical snapshot before retaining a root. Never reuse a launched root.

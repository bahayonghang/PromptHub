# T01 delivery isolation addendum

Date: 2026-09-30 (America/Chicago).

The earlier `result.md` remains a historical T01 receipt. Its statement that DSH arrays are covered is superseded: DSH exists only in the unrelated uncommitted Trellis runtime upgrade, so its two expected arrays were removed from this task's adapter tests. All approved Grok/Kimi approval and exact resume checks remain unchanged. The other committed platform arrays retain default/false/true coverage.

The repair passes all 35 methods on both the current beta.4 runtime and an isolated HEAD beta.3 runtime with the task-only adapter. The isolated baseline before the repair had 19 subtest failure entries, including 4 DSH entries. Both repaired boundaries report 0 failure entries and 0 errors.

Full construction rules, counts, scope, hashes, and retained receipts are in `../../09-30-audit-harness-guidance/execution/delivery-isolation-result.md`. `delivery-test_cli_adapter.py.before` preserves the pre-repair test. `delivery-task-only-cli-adapter.py` is the isolated adapter artifact; SHA256 is `e75ef46364bdb1a8bb34f775e98742027ab3a174caa6eac0b4784946f1f61258`.

No adapter source or unrelated runtime change was edited during this repair. Native harness acceptance and the parent's final repository gates remain separate.

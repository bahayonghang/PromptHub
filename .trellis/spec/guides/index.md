# Thinking Guides

Start with [cross-layer contracts](../cross-layer/index.md) for executable
requirements. Use these checklists to choose what to inspect:

- [Cross-layer changes](./cross-layer-thinking-guide.md): a view, helper
  request, persistent model, package or platform integration changes.
- [Code reuse](./code-reuse-thinking-guide.md): another consumer needs the
  same validation, state transition, worker result or platform policy.
- [Window and tray](../cross-layer/window-close-tray.md): close, hide, quit,
  activation or restart paths might disagree.
- [Memory](./mini-memory.md): updating durable project knowledge. The root
  [repository instructions](../../../AGENTS.md) govern recording policy.

## Local desktop checks

**User-confirmed default (2026-12-27):** Use the current Windows desktop
for this and future checks. Exercise core workflows and inspect the main
screens in the running app. Skip peripheral features and visual edge cases.
Use synthetic data in a separate test root, not personal libraries, real
credentials or production installations. Report only what was observed;
local checks do not establish installer or release qualification.

Use an existing absolute `PROMPTHUB_TEST_APP_DATA_ROOT` for ordinary isolated
desktop and helper processes. [The development launcher](../cross-layer/data-path-startup.md#development-launch)
rejects that override and can modify an existing library. Never substitute it
for an isolated test. Keep historical observations in
[the evidence archive](../../../docs/history/evidence/) separate from new results.

For GPUI #49, the user also approved closing individual issues against
this core scope. Name skipped checks in the issue comment. Keep the issue
open if a core behavior is unproven. This does not waive dependency gates.

## Reviewing a finding

Trace the actual data source and trust boundary, including whether input is
user-controlled, installed metadata or a bundled fixture. Compare the claimed
behavior with the relevant code and tests. For a regression test, identify
which observable failure it would catch if the behavior were removed.

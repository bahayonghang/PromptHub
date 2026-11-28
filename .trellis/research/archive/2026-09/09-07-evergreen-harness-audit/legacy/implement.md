# Root execution plan

## Current completed preparation

- [x] Read project structure and root/nested rules.
- [x] Execute existing just ci without product edits and retain its log.
- [x] Inspect historical CI failure via gh without reruns or external writes.
- [x] Reproduce five-harness phase filtering and inspect native/local capability sources.
- [x] Create eight linked planning children with bounded files and checks.
- [x] Complete mechanical precheck and independent strong-model review. Report: .trellis/reviews/09-07-evergreen-harness-audit.md; zero unresolved findings after the V2 unlock publication correction.
- [ ] Present the current plan for explicit user approval.

## Before implementation

- [ ] Record selected child IDs and approval of the listed product/toolchain choices.
- [ ] Re-check git/task state; do not activate the root as a substitute for choosing an implementation child.
- [ ] Load current relevant specs and JSONL before dispatch. Do not use self-fixing trellis-check for a read-only audit.
- [ ] Keep model/provider price verification separate from harness capability; do not launch paid comparative trials.

## Execute approved children

Use the ordering in design.md and each child's exact file ownership.
Preserve the root as integration owner; activate only the approved child through task.py start.
Run focused regressions before each fix, then each child gate. Backend crypto/security changes receive independent strong review.
Do not overlap writers to evaluation.rs, shared specs, or READMEs.
Do not turn any missing external evidence into an unapproved installation, UI operation, provider call, or CI push.

## Required integration checks

- [ ] python -X utf8 -m unittest discover -s .trellis/scripts/tests -p test_workflow_phase.py
- [ ] python -X utf8 -m unittest discover -s .trellis/scripts/tests -p test_cli_adapter.py
- [ ] just ci after the final approved application/CI-affecting change.
- [ ] Verify five-platform phase content, not only return codes.
- [ ] Verify accepted knowledge writeback and canonical sibling imports; run git diff --check.
- [ ] Summarize passed, failed, skipped, and UNVERIFIED evidence separately.

Reuse a full gate already run against the same final relevant files; do not repeat without a change or unresolved concern.
The toolchain floor needs its own exact-baseline evidence, not inference from a newer local compiler.
Native five-session integration, live providers, installers and updater signing remain outside this approval target.

## Closeout

Do not mark the implementation parent complete merely because planning is ready.
Return the approved diff and required evidence. Commit/archive/push and external knowledge publication remain separate authorized delivery actions.

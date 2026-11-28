# T01: Harness permission and named-session contracts

## Goal

Harness permission and named-session contracts. Parent requirements: R3, R4, R6. Priority: P1.

## Confirmed Finding

Four existing Python failures concern Grok/Kimi permission argv and Grok named resume. The obsolete marker assertion belongs to T06.

## Scope

- `.trellis/scripts/common/cli_adapter.py`
- `.trellis/scripts/tests/test_cli_adapter.py`

## Acceptance Criteria

- T01-AC1: For launch, explicit skip_permissions=False emits no approval-mode flag for Grok or Kimi.
- T01-AC2: Grok resume emits the exact requested ID, adds no approval flags, and retains the existing method signature.
- T01-AC3: True/false behavior matches the approved per-version policy table, and unrelated adapter tests pass.

## Authorization and Exclusions

Keep this task in planning. Approval of the final parent plan is required before task.py start. Preserve pre-existing changes. No commit, archive, push, release, live credentials, or production data operation is included.

Strong review owns permission semantics. Do not patch ignored generated adapters or change trust.

# Approval-ready remediation sequence

Status: implementation approved on 2026-09-30. See approval.md. The user has now
selected the T05 recommended scope amendment and authorized local task commits
and archival after repair/checks. T08-A is separately approved and passed;
authenticated/native sessions remain outside that approval.

## Sequence

| Phase | Task | Required result before moving on |
| --- | --- | --- |
| 1 | T01 permission/resume and T02 calendar fix | Focused adapter tests and three-zone date tests pass. Preserve the known T06 marker failure separately. |
| 2 | T03 dependencies and T04 import atomicity | Compatible advisory remediation and returned-error regressions pass. Node22/Rust1.88 availability is a distinct T08 preparation gate. |
| 3 | T05 strong design gate, then scoped implementation | Approve write-path inventory/handoff design before start. Never enable configured migration through a resolver-only patch. |
| 4 | T06 baseline five-harness guidance | Full Python suite passes; context, version, permission, model and entrypoint contracts agree. Unknown native results remain UNVERIFIED. |
| 5 | T07 verification wiring and parent integration | All required product, harness, timezone, workflow and advisory gates pass under approved supported tools. |
| 6 | T08 separately approved isolated acceptance | Fresh native harness and product receipts collected only under an approved exact environment/session plan; T06 appends evidence afterward. |

Independent files may be handled concurrently after approval. Do not create a second agent merely for model variety. Keep strong review separate from bounded implementation.

## Child map

- T01 / P1: [requirements](../09-30-audit-harness-contracts/prd.md), [design](../09-30-audit-harness-contracts/design.md), [files and checks](../09-30-audit-harness-contracts/implement.md).
- T02 / P1: [requirements](../09-30-audit-calendar-dates/prd.md), [design](../09-30-audit-calendar-dates/design.md), [files and checks](../09-30-audit-calendar-dates/implement.md).
- T03 / P1: [requirements](../09-30-audit-dependency-security/prd.md), [design](../09-30-audit-dependency-security/design.md), [files and checks](../09-30-audit-dependency-security/implement.md).
- T04 / P1: [requirements](../09-30-audit-portable-atomicity/prd.md), [design](../09-30-audit-portable-atomicity/design.md), [files and checks](../09-30-audit-portable-atomicity/implement.md).
- T05 / P1: [requirements](../09-30-audit-data-path-startup/prd.md), [design](../09-30-audit-data-path-startup/design.md), [files and checks](../09-30-audit-data-path-startup/implement.md).
- T06 / P2: [requirements](../09-30-audit-harness-guidance/prd.md), [design](../09-30-audit-harness-guidance/design.md), [files and checks](../09-30-audit-harness-guidance/implement.md).
- T07 / P2: [requirements](../09-30-audit-evergreen-gates/prd.md), [design](../09-30-audit-evergreen-gates/design.md), [files and checks](../09-30-audit-evergreen-gates/implement.md).
- T08 / P2: [requirements](../09-30-audit-native-acceptance/prd.md), [design](../09-30-audit-native-acceptance/design.md), [files and checks](../09-30-audit-native-acceptance/implement.md).

## Final integration checks

- Supported Node22/Rust1.88: just ci.
- All current Python workflow/adapter/structural tests; no heading-only phase output.
- Calendar regression under UTC, America/Chicago and Asia/Shanghai.
- npm audit and cargo audit; explicit disposition for informational warnings and any separately approved exceptions.
- actionlint for both workflows; preserve failing job propagation and evidence uploads.
- Task context validation, instruction links/imports, and git diff --check including new files.
- Compare protected product/contracts and all pre-existing working-tree changes against the baseline.
- Strong reviewer checks every child acceptance clause and the shared wire/error/SSRF/private-data boundaries.

Native, live-provider, hosted and fresh-session checks keep their own statuses.
The authorized archive records local delivery and remaining external acceptance
separately. Archival must not relabel unrun native controls as fully accepted.

## Approval checkpoints

Only explicit approval authorizes the selected implementation scope. A question, clarification, or status request does not authorize implementation. T05's mutation inventory and safe handoff design must be reviewed before task.py start; any expanded file/API/schema scope needs revised approval. T08 global/isolated installation changes and authenticated/native session execution require a concrete additional plan. These gates are deliberate limits, not hidden completed work.

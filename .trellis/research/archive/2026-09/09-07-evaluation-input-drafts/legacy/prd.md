# Allow editable JSON input drafts

## Goal

Users must be able to type incomplete JSON and save a valid test-input object without losing text or saving stale values.

## Confirmed evidence

Priority: P2. Source: src/features/evaluation/components/MatrixSetupPanel.tsx:157; src/features/evaluation/components/MatrixSetupPanel.tsx:160; src/features/evaluation/EvaluationWorkbench.tsx:266.
See the root research/audit.md for evidence level and baseline results. Current task status remains planning.

## Requirements

- R1：Users must be able to type incomplete JSON and save a valid test-input object without losing text or saving stale values.
- R2：Preserve existing contracts outside this child and verify the correction with focused, meaningful checks.
- R3：Record the approved invariant and tool applicability in the owning project documentation after validation.

## Acceptance Criteria

- [ ] AC1（R1，R2）：A real component test types a JSON object through incomplete states, preserves the raw text, then submits the exact expected string-valued object.
- [ ] AC2（R1，R2）：Invalid JSON, arrays, null, and non-object input do not call saveTestSet and present an understandable localized validation state.
- [ ] AC3（R1，R2）：Adding/removing cases does not mix drafts between rows; correcting an invalid row permits save, and loading/replacing a case list resets the corresponding drafts intentionally.
- [ ] AC4（R2）：All checks in implement.md pass, or unavailable external acceptance remains explicitly pending; no unsupported success claim.
- [ ] AC5（R3）：The owning project guide/spec records the accepted behavior and relevant tools after execution.

## Scope and authorization

This turn creates planning artifacts only. Implementation requires approval of the current root plan. No real credentials, schema changes, external writes, commits, global installation, or task activation.
The regression must drive the real save path via a controlled owner test harness, not only unit-test JSON.parse. Native Windows WebView acceptance remains UNVERIFIED unless separately performed.

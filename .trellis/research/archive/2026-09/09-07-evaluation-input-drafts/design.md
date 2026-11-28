# Design

## Boundary and mechanism

Keep raw inputsJson with the owning workbench's editable case draft so row add/remove changes happen together. Do not duplicate mutable parsed input state in the panel. Derive validity for display, then parse/normalize at the trusted save boundary before creating TestCaseInput values; preserve the existing conversion of JSON object values to strings. Pass display text/validity and update callbacks to the panel. Use the existing localized UI pattern for invalid drafts and disable invalid save. Keep draft state local; no new store, dependency, schema, or global config. Component tests use injected props/gateway and real DOM interactions without module mocking.

## Owned files

- src/features/evaluation/EvaluationWorkbench.tsx
- src/features/evaluation/components/MatrixSetupPanel.tsx
- src/features/evaluation/components/MatrixSetupPanel.test.tsx (new)
- src/locales/en.json
- src/locales/zh.json
- src/locales/zh-TW.json
- src/locales/ja.json
- src/locales/fr.json
- src/locales/de.json
- src/locales/es.json
- src/features/evaluation/i18nKeys.test.ts
- .trellis/spec/frontend/state-management.md

## Scheduling

Independent of backend changes. Exclusive ownership of evaluation UI/locales and frontend state-management spec.

## Harness and model allocation

Strong model in Claude Code or Codex sets UX/state ownership and reviews the result. A lower-cost Claude/Codex or OMP model can execute this bounded change; Kimi coder is also suitable after phase-context repair and explicit model selection.
The harness is not a model ranking. Verify model availability and actual account price before calling a choice cheaper. No billable comparative trial is required.

## Durable writeback

- .trellis/spec/frontend/state-management.md
Applicability: application invariants apply to all five tools; native adapter details apply only to the named tools. Project docs remain the source of truth. No user-global skill or team-vault update is included in this execution target.

## Rollback and limits

Revert only this child's patch before delivery if a required invariant fails. Preserve other children and all unrelated user data. No compatibility shim or database migration is introduced. Missing native/provider/CI evidence remains UNVERIFIED.


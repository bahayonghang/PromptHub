# Design

## Boundary and mechanism

Use canonical claude/omp/kimi identifiers in the existing workflow's platform marker lists, including matching closing markers; leave human-readable product names in prose. The caller contract is already canonical in CLIAdapter and installed command/skill entrypoints. Keep the existing normalization/filtering implementation; do not introduce aliases, compatibility tables, or a general validator. Add a stdlib unittest that exercises the actual phase extraction with these platform IDs and Codex mode resolution, asserting necessary instruction content rather than line counts. Test the resolved base workflow used by this project. Track the local managed-template delta in the owning harness documentation; external Trellis generator changes are not authorized here.

## Owned files

- .trellis/workflow.md
- .trellis/scripts/tests/test_workflow_phase.py (new)

## Scheduling

First tooling repair. May run alongside application work because files do not overlap. Before five-harness-guidance.

## Harness and model allocation

Strong model reviews platform/caller contract and absence of permission drift. A cheaper Codex/Claude/OMP execution role can make the mechanical marker correction and focused unittest; do not dispatch through a broken phase route before the explicit task package is loaded.
The harness is not a model ranking. Verify model availability and actual account price before calling a choice cheaper. No billable comparative trial is required.

## Durable writeback

- docs/harness-workflows.md is updated by the five-harness-guidance child with this child's accepted result.
Applicability: application invariants apply to all five tools; native adapter details apply only to the named tools. Project docs remain the source of truth. No user-global skill or team-vault update is included in this execution target.

## Rollback and limits

Revert only this child's patch before delivery if a required invariant fails. Preserve other children and all unrelated user data. No compatibility shim or database migration is introduced. Missing native/provider/CI evidence remains UNVERIFIED.


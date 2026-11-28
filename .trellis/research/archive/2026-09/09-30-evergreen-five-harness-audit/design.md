# Architecture and remediation design

## Existing boundaries

React feature API/store/UI -> src/runtime Runtime Bridge -> Tauri commands -> service functions -> SQLite/filesystem/network. Services remain Tauri-independent. domain.action names, CommandResult envelopes, ErrorCode strings, readiness, SSRF checks and private-content boundaries remain stable.

Root AGENTS.md owns application rules. Nested AGENTS.md owns layer additions. CLAUDE.md imports the sibling rule file. docs/harness-workflows.md owns durable native-harness differences. Generated local adapters are evidence, not the source to hand-patch. Current Trellis scripts are part of the pre-existing dirty baseline and require diff ownership during later changes.

## Chosen contract proposals

1. T01 retains skip_permissions=True as the public launch default. Explicit False omits mode flags. Grok1.0.45 True/default uses supported --always-approve. Kimi2.0 True/default keeps --yolo, whose current meaning is Ask When Needed; do not upgrade to --auto. Resume keeps its existing no-permission-parameter API and carries the exact Grok ID.
2. T02 separates calendar labels from instants. The Dashboard remains host-local.
3. T03 preserves Node22/Rust1.88 and chooses compatible security upgrades from actual dependency evidence. No speculative exposure claim or blanket exception.
4. T04 keeps SQLite uncommitted until media install succeeds. Successful cleanup removes new files; failed cleanup reports residue while preserving the original error and rolling back database changes. Process-crash atomicity is a separate contract.
5. T05 selects only the existing data directory, keeps sibling media/rule/backup/log roots, and anchors configuration at the platform default data/data-path.json. The selected path must not become the new pointer authority. A strong-reviewed handoff inventory is required before code: drain accepted/in-flight writes, prevent new/background writes, create a consistent SQLite snapshot, validate target, publish pointer last, and preserve a read-only pending-restart interval. Failure before publication restores the source operation and old pointer. A broader mutation seam, schema, topology or wire change reopens approval.
6. T06 replaces stale literal-marker expectations with actual alias/output coverage. Research uses role-isolated context; implement/check use their appropriate manifests. Existing valid renderers must not be rewritten to satisfy obsolete assertions.
7. T07 separates deterministic product/harness gates from online advisory jobs and from native acceptance. Weekly/manual workflow definitions are a proposal, not a currently scheduled app automation or an executed hosted job.
8. T08 distinguishes the working desktop Codex executable from the broken PATH launcher. It proposes pinned isolated setup and fresh-session plans; no global reinstall, interactive trust change or authenticated smoke is implicit.

## Tool and model use

Use the current strong model for security, permissions, transaction/filesystem behavior, data-path state, shared contracts, and final review. Codex and Claude Code are recommended source-review/execution coordinators. Grok plan/explore can review explicit context; shell-capable roles execute commands. Kimi follows current custom-role/skill routing. OMP role/model resolution is described from local declarations and installed source; native acceptance remains UNVERIFIED. Do not enable --plan-yolo under a manual approval workflow.

Bounded cheaper-model work: T02, approved T01 arrays/tests, T06 tables/links, T07 deterministic wiring, and named T04/T05 fixtures. Select the model from verified account availability and price. No harness is inherently the cheaper model. trellis-check self-fixes; independent review needs explicit read-only authority.

## Evidence and rollback

Preserve current raw failures and hashes. T01/T06 local Python fixes cannot substitute for fresh-session hooks/trust. Windows service tests cannot establish native WebView behavior or other OS results. Local actionlint cannot establish hosted execution. Revert only owned changes when a child fails its contract; preserve the 21 existing tracked changes. No destructive recovery or schema rollback is included.

## Durable writeback

Application invariants go to relevant cross-layer/frontend specs and AGENTS verification guidance. Native differences and dated receipts go to docs/harness-workflows.md. The chosen target is project documentation/specifications. External generator repair, global skills, and Basic Memory remain outside scope. T06 owns baseline guidance, T08 generates later evidence, then T06 appends those receipts; the order is acyclic.

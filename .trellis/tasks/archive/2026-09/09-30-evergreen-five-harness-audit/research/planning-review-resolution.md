# Planning review dispositions

Date: 2026-09-30. Initial independent reports remain unchanged except for their reviewers' appended follow-up sections.

| Review issue | Disposition |
| --- | --- |
| T01 resume API does not accept a permission Boolean | Resolved: permission setting applies to launch only; resume keeps its signature and no added mode flags. |
| T01 policy table unspecified | Resolved as an approval proposal: default True preserved; Grok true/default uses --always-approve, Kimi true/default retains --yolo / Ask When Needed, false adds no mode flags. No live bypass was run. |
| T01 full-suite dependency on T06 | Resolved: focused adapter acceptance first; known marker failure stays open; aggregate suite must pass after T06. |
| T06/T08 circular dependency | Resolved: T06 baseline guidance, T08 separately approved acceptance, T06 evidence-only append. |
| T08 authenticated sessions exceed current authorization | Resolved: exact isolated setup/session plan needs separate approval; otherwise acceptance remains open. |
| T04 cleanup postconditions conflict | Resolved: complete removal is required when cleanup succeeds; failed cleanup preserves the original error and logs new residue while DB rollback remains required. |
| T04 native smoke ownership missing | Resolved: T08 owns the isolated export/preview/import gate. |
| T05 migration handoff unspecified | Explicit pre-implementation gate added to PRD/design/implementation: write-path inventory, strong-reviewed quiescence/snapshot/pointer protocol and regression schedule. T05 is not start-ready until that gate closes. |
| Static Kimi/OMP evidence described as verified native routes | Wording corrected in all child designs and parent design; native acceptance remains UNVERIFIED. |
| Next reply treated as approval | Parent plan now requires explicit approval; questions/status requests do not authorize implementation. |

The reviewers found no remaining scope-level planning contradiction after the stated corrections. Their initial findings and independent recheck limits remain visible. No product or adapter changes were made.

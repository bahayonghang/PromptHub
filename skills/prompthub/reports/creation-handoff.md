# PromptHub 1.0.0 delivery

The production-tier package has one discoverable [skill entry](../SKILL.md). Its user, permission and rollback instructions live in the [package README](../README.md). The [source comparison](prior-art-research.md) identifies the contributions and omissions for PromptShelf, Heptabase CLI and add-prompt.

| Evidence | What it establishes |
| --- | --- |
| [Trigger evaluation](trigger-eval.json) | Static classification on the listed bilingual requests, exclusions and neighboring tasks. |
| [Skill IR](skill-ir.json) | Portable package metadata, workflow, and relative resource paths exported from the installed source format. |
| [Output regression cases](../evals/output-cases.md) | Deterministic fixtures exercise stored text, identity, versioning, visibility and failed/uncertain writes. Natural-language decisions require a host observation. |
| [Native acceptance](native-acceptance.md) | Inspect individual records for actual host discovery/calls, installed helper, app state, desktop history, tray/focus and OS coverage. An unobserved host or OS remains unverified. |

The pinned Qiaomu validator accepts this package. Its advisory checks look for an npm installation command, additional adapter targets and argparse help. PromptHub documents a direct directory copy, targets Codex for host acceptance, and invokes its launcher through JSON stdin.

The design advantage over a general-purpose file writer is the desktop's transactional result for a specific library record. Verified behavior is limited to the individual checks and conditions in the linked evidence. The package is delivered inside PromptHub. There is no separate skill release or other host acceptance claim.

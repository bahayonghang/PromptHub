# Sources and design decisions

[Spec #12](https://github.com/bahayonghang/PromptHub/issues/12) records the 2026-11-29 skills.sh and SkillsMP search using “save prompt library” and “local desktop notes tags”. The three pinned source packages serve as design references. Catalog popularity provides no evidence of PromptHub compatibility.

| Source | Adopted | Changed or omitted |
| --- | --- | --- |
| [PromptShelf](https://github.com/etsoftwarestudio/promptshelf/blob/8baabf08ff25d84446b3cef0ff12a1b77d643463/skills/promptshelf/SKILL.md) | Send text through stdin, present structured summaries and read by ID. | A PromptHub save commits directly to the current desktop library. Skip the draft inbox, variable filling and execution of retrieved prompts. |
| [Heptabase CLI](https://github.com/heptameta/heptabase-cli-skills/blob/e7bdc81c46f95e0bbde93108bc713e5e6fb9d02b/skills/heptabase-cli/SKILL.md) | Verify the helper supplied by the desktop before sending content. | Require a matching release and protocol. The PromptHub helper can complete operations after the desktop exits. |
| [add-prompt](https://github.com/ryangriffinau/skills/blob/a76a4e6f30f747a161c047861f93937e5579bb72/skills/meta/add-prompt/SKILL.md) | Preserve wording and verify discovery separately from actual host invocation. | Prompt text remains a local database record. Only the skill package is installed; saving a prompt never publishes it. |

PromptHub's own protocol distinguishes a committed write from an unconfirmed receipt. Its ID, version and tag semantics come from the desktop library. [Qiaomu](https://github.com/joeseesun/qiaomu-meta-skill/tree/2f4427576423ad8f0934b296c27c9d9de0da5bf8) supplies the evaluation method and tools.

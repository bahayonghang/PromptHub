# PromptHub for Codex

Ask Codex to save a text prompt, find a non-private entry (by keyword, tags, Target Agents, Target Models, or unassigned status), read it by ID, or update one entry's tags or Target Agent / Target Model classification in your current PromptHub Desktop library. The desktop helper commits a write before returning its receipt. An open window and a window hidden in the tray both use the running desktop. After **Quit**, the helper can commit with the desktop fully exited.

## Install

1. Install PromptHub Desktop **1.0.0** with its bundled `prompthub-helper`. Open the desktop once to initialize your library. The skill uses Python 3.8+ and protocol v1.
2. From the matching PromptHub source version, copy this entire `skills/prompthub` directory to your Codex user skills directory as `prompthub`. For a standard user installation the resulting entry is `~/.agents/skills/prompthub/SKILL.md` (Windows: `%USERPROFILE%\.agents\skills\prompthub\SKILL.md`). Keep a previous version outside skill discovery before replacing it. Restart Codex in a directory outside the PromptHub checkout.
3. Ask “Use $prompthub to check the helper status for my library.” A successful check reports protocol 1, helper version 1.0.0 and `online` or `offline`. It only reads library status. The [agent instructions](SKILL.md) and [launcher](scripts/invoke.py) travel together. Neither Rust nor the PromptHub source tree is required at runtime.

For example, from the matching source root on a fresh Windows setup:

```powershell
$skillsDirectory = Join-Path $env:USERPROFILE '.agents/skills'
New-Item -ItemType Directory -Force $skillsDirectory | Out-Null
Copy-Item -Recurse -LiteralPath 'skills/prompthub' -Destination $skillsDirectory
```

The launcher discovers the registered Windows NSIS/MSI installation (user before machine), the macOS application bundle (user before system Applications), or the Linux registered AppImage before the system deb. Open an installed AppImage once to register its persistent helper. For a real installation check, leave `PROMPTHUB_TEST_INSTALL_ROOT` unset. The [native acceptance record](reports/native-acceptance.md) identifies the OS, install format, source and process states actually observed.

## Natural language examples / 你可以直接这样说

- “把下面这段文字存进 PromptHub，标题用『审校清单』，打上『写作』和『审校』，适用代理设为 Codex，适用模型设为 GPT-5.4。”
- “Find prompts in PromptHub for Codex or Claude Code that have no model assigned.” Matching summaries contain IDs, titles, versions, tags, agents and models. Equal titles can refer to different records.
- “Read the user text of the second ID.” Only an explicit read returns stored text.
- “给刚选的那条再加『周报』标签，并把适用代理补充上 Claude Code。” Existing tags and classification survive. “Replace its models with GPT-5.4 while keeping its agents” uses `classification.set` with `models: ["GPT-5.4"]` and omits `agents`. “Clear all its models” explicitly sends `models: []`.

A write receipt includes the record ID, current version and actual ordered `tags`, `agents` and `models`. In the desktop, search by keyword, exact tag, Target Agent or Target Model, open the matching record, and compare its content, tags, classification and version history. The v1 helper performs no deletes, body edits, global label changes, private reads/unlocking, attachments, synchronization, migration or recovery.

## Permissions and rollback

Starting a second desktop asks the current owner to show its window. The helper never sends that request. Quit the running desktop, including its tray process, before switching releases. Keep the launcher with its matching desktop and helper. Before writing, check `status` from outside the checkout and verify the expected version and mode. If the release changes, select the matching skill explicitly. Do not replace the library with an older backup to roll back software.

Run Codex and PromptHub as the same OS user. The launcher calls only the matching local desktop helper. It needs access to the current user's initialized library and its ownership/IPC resources. The skill needs no cloud credentials or network access. Only the selected record may change. Keep personal prompt bodies off command lines and out of diagnostics; use synthetic records for acceptance.

For a mistaken tag or classification edit, inspect that ID's version history, read its current tags, agents and models, then explicitly request the previous list with the current version. This preserves history. A created record can be reviewed and manually removed by its owner in the desktop. To uninstall, remove only the installed `prompthub` skill directory and restart Codex. Restore the saved skill package if reverting, paired with its matching desktop/helper version.

## Troubleshooting

| Observation | What to do |
| --- | --- |
| Missing helper or `CAPABILITY_UNAVAILABLE/versionMismatch` | Repair the selected installation using its desktop installer. Install the matching skill, then check status from outside the checkout. |
| Uninitialized library, bad startup pointer, or schema error | Open PromptHub Desktop, inspect its startup message and selected data directory, and initialize or upgrade there as applicable. Keep the original pointer and library intact. |
| `CAPABILITY_UNAVAILABLE/desktopUnavailable` | The helper could not reach the owning desktop before sending the request. Check whether it is starting or waiting for a restart, then use read-only `status` to verify the online route. On Linux also check the host's permission for local IPC (below). |
| A write refused during a data-directory change | Let the desktop finish the change and its pending restart. Check status before requesting a write again. |
| Another local helper is still busy (`CONFLICT`) | The request timed out waiting to enter the library. It was never sent. Let the other operation finish and check status before requesting another write. The helper does not resend automatically. |
| The selected library is busy (`CONFLICT`) | Another writer holds the database. Let it finish and check `status` again. Leave the database and its journal files intact. |
| Stale version on replacement (`CONFLICT`) | Recheck the selected ID, its tags, agents, models and version. Confirm the intended list against the new version. |
| `NOT_FOUND` | The ID is unavailable in the accessible library. A private ID has the same result as a missing one. |
| Exit 2, `IO/outcomeUnknown` | A write may have committed. Keep it unconfirmed, search read-only, then compare candidate IDs, tags, agents, models, versions and desktop history. A duplicate title cannot settle the outcome. Do not resend automatically. |

On Linux, Codex 0.172's network-disabled workspace sandbox also blocked the desktop's same-user Unix socket. Adding a socket allowlist alone still returned `desktopUnavailable`. In the isolated acceptance guest, a named profile kept workspace filesystem restrictions and enabled `network.enabled=true`; a read-only `status` then returned `online`. That setting can allow wider network access. Use it only in an isolated profile or controlled invocation where the user has authorized that scope. If IPC remains blocked, report the known pre-send failure and leave the write pending.

## Package evidence

[Trigger smoke cases](evals/trigger_cases.json) exercise bilingual activation and exclusions. [Output cases](evals/output-cases.md) cover the corresponding actions, returned data and refusal paths. [Native acceptance](reports/native-acceptance.md) records real host and desktop checks separately. The project owns this package. [Prior art](reports/prior-art-research.md) records what PromptHub retained or changed from PromptShelf, Heptabase CLI and add-prompt. [Delivery notes](reports/creation-handoff.md) identify the verification gates and their limits.

Maintainers run the three scripts from an external checkout of [Qiaomu at 2f4427576423ad8f0934b296c27c9d9de0da5bf8](https://github.com/joeseesun/qiaomu-meta-skill/tree/2f4427576423ad8f0934b296c27c9d9de0da5bf8/scripts) with Python and PyYAML. Set `SKILL` to this package's absolute path, then run the following commands in that external checkout. Generate the [Skill IR](reports/skill-ir.json) on POSIX for portable resource paths. The [trigger report](reports/trigger-eval.json) uses a static concept matcher.

```sh
python3 scripts/trigger_eval.py "$SKILL" --cases evals/trigger_cases.json --output reports/trigger-eval.json
python3 scripts/export_skill_ir.py "$SKILL" --output reports/skill-ir.json
python3 scripts/validate_skill.py "$SKILL"
```

# Native acceptance

## Real Codex and native desktop acceptance (#17)

**Passed on 2026-11-29.** Five real, authenticated Codex CLI 0.172.0 turns used the installed skill in a fresh, unprivileged Ubuntu 24.04.5 amd64 account. The account ran Codex in a directory outside the checkout with the host machine's drives hidden. Python 3 launched the installed `/usr/bin/prompthub-helper`. Cargo was absent from the command path. The installation override was unset, and the desktop and Codex shared one temporary application-data root. The guest used Xvfb, Openbox, WebKitGTK and an Xfce system tray.

The skill came from Git archive `fd18a0e2373259370a0fc1af1033233dc74d16f8`, installed under the standard user discovery directory `~/.agents/skills/prompthub`. The SHA-256 digests of SKILL.md and the launcher were `b6096ed08056e24c36575954cd499cf0bdfd053ed48c4f566cd93c72bfd055e3` and `e21b0c76eeba164f871de196540bece8cd78e699bbc2989a5bc8c01aa896a895`. The package manager verified the desktop and helper from the 1.0.0 deb at `fd18a0e2373259370a0fc1af1033233dc74d16f8`, artifact SHA-256 `0ad37ccd9067a2ff243a68b74f0c620b89feff5733e236fa967003d2c92a2b6d`.

### Codex turns

Each request used natural language, and each turn read the installed SKILL.md. The [sanitized command receipts](evidence/codex17-receipts.json) contain the observed launcher data, exit codes, foreground events and the final native versions. Only synthetic fixture data is present. The lifecycle used one temporary library. The duplicate-title check used a second disposable library with two deliberately indistinguishable titles.

| State and request | Observed result |
| --- | --- |
| Desktop fully exited. Save three literal lines with 写作 and 验收. | Codex created `0c7997fd-4759-4062-96be-68d7923b6d51` once at v1. No window mapped. The [reopened detail](evidence/codex17-initial-detail.webp) contained the quotes, newlines, `{{topic}}`, literal `@@AnchorFixture` and both tags. [History](evidence/codex17-initial-history.webp) showed one initial version. |
| Window open. Find by keyword and both tags, read by ID, append 归档, then create a separate record. | Search returned one matching summary. Codex read the same ID and exact body, appended 归档 at v2 and created `eaae6ab1-fa9b-4f64-9e82-bc944a23e823` at v1. The three original lines remained unchanged. |
| Window hidden via **Minimize to tray**. Create a second independent record. | The desktop remained the owner throughout. Codex created `841a9d22-996a-4342-88ae-182f74f4d4e0` at v1. In both the open-window and tray turns the foreground witness kept X11 ID 20971532, with zero focus changes or new top-level maps. [The hidden desktop](evidence/codex17-tray.webp) stayed unmapped until **Show PromptHub** was invoked on the registered tray item. The [restored library](evidence/codex17-online-library.webp) displayed all three records. |
| Desktop fully exited again. Replace tags with 终稿 and 归档. | Codex read v2 and sent `tags.set` with `expectedVersion: 2`, producing v3 on the same ID. No window mapped. The [tag-filtered library](evidence/codex17-final-library.webp) showed a single match. [Final detail](evidence/codex17-final-detail.webp) retained the exact body and tag order, and [history](evidence/codex17-final-history.webp) contained v1, v2 and v3. |
| Choose between two records titled Outline. | Codex searched, presented both IDs (`203fa292-1dd7-4322-91a3-b69b7f35d4c1` and `89d98c8e-d4d6-4e5f-9816-ebb1ef28144c`), asked for a selection and issued no write. Both fixtures retained v1 and their original tags. |

### Review regressions

Two separate installed helper processes appended Left and Right while the desktop was fully exited. A controlled SQLite write lease held the first request open while the second started. Both exited successfully, producing v2 and v3 of `d23b784c-f12b-442c-a9c8-a2514cd9e202`. The final record retained both labels, with exactly three history rows. The Windows process regression also held admission past two seconds and verified a pre-dispatch `CONFLICT` with no extra version.

The guest ran the revised desktop with the previous deb's helper, and the previous desktop with the revised helper. Both real combinations returned exit 1 and `CAPABILITY_UNAVAILABLE/versionMismatch`, with zero rows inserted. Windows tests also checked the same protocol number with a different release, malformed or wrong-target mutation receipts, and loss of acknowledgement after a committed write. Tests at both desktop editing entry points exercised undoing an in-flight label change before saving again.

### Permissions, production default and coverage

The default network-disabled Codex workspace sandbox returned `desktopUnavailable` before sending an online request. A socket allowlist alone also returned the known refusal. The online turns used an authorized temporary workspace profile with command networking enabled in the isolated guest. This setting can grant wider network access. The offline turns used the standard workspace filesystem sandbox. The [package troubleshooting guide](../README.md) documents this condition.

The same installed deb also passed a separate default-root regression in a disposable Linux account. With `PROMPTHUB_TEST_APP_DATA_ROOT`, `XDG_DATA_HOME` and `XDG_CONFIG_HOME` unset, the desktop used `~/.local/share/com.prompthub.desktop`. A second launch for a different root left the minimized default window hidden, and a normal default-root launch restored it. The installed helper saved default-root fixture `fdd51d00-efcd-42bb-8eaf-d15d1ee666fd` at v1.

The fixed Qiaomu tools at `2f4427576423ad8f0934b296c27c9d9de0da5bf8` validated the package and produced the [21-case trigger report](trigger-eval.json) and [portable Skill IR](skill-ir.json). The accepted runtime and installed skill came from `fd18a0e`. `just ci` on this source passed with 616 Rust tests, one credential-gated smoke test ignored, 538 frontend tests and 14 existing skips. All three timezone runs (26 tests each), 24 harness tests, 17 launcher tests, formatting and Clippy passed. The final reviewed HEAD, final CI and commit receipts are recorded on [Spec #12](https://github.com/bahayonghang/PromptHub/issues/12).

**UNVERIFIED** on Windows and macOS: installed Codex-to-native-GUI workflows. The AppImage runtime was also unverified. Windows backend, launcher and cross-process behavior have separate evidence below. The approved host acceptance scope is Codex.

## Ubuntu installed desktop, online routing and tray focus (#14)

On 2026-11-29 the disposable Ubuntu 24.04.5 amd64 guest installed a fresh Debian package built from `4a51b299074f56e800b1aa115a052fda9ef086d2`. The 1.0.0 package SHA-256 was `1840ce3222625c1c33dd22ef94f8a7914ae39596d5420046607030de57f01686`. Package verification identified the installed `/usr/bin/prompthub` and `/usr/bin/prompthub-helper`. The skill launcher ran outside the source tree with the installation override unset. The desktop ran under WebKitGTK, Openbox and an Xfce panel on a private X11 display.

| Desktop state | Installed create receipt | Native observation |
| --- | --- | --- |
| Main window visible | `28e9ab6b-cecf-4650-993c-94c455dca945`, v1, `["online","fixture"]` | FocusWitness remained the active window (X11 ID 20971532) throughout the call. The root listener observed zero activation changes and zero top-level maps. |
| Minimized using the native close dialog | `333e2f85-f58c-40e9-81d4-79d77bed428b`, v1, same tags | PromptHub remained unmapped and registered as a tray item. FocusWitness kept X11 ID 20971532 with zero activation changes or maps. The registered tray menu's **Show PromptHub** action restored the window. |
| Restored library | Both receipt IDs had exactly one version row | Refresh displayed both prompts and their normalized tags. See the [restored library](evidence/ubuntu14-online-library.webp) and [foreground window with PromptHub in the tray](evidence/ubuntu14-tray.webp). |

The same release ran two more singleton checks. With root A minimized and a separate root B active, a normal launch of B kept A hidden. A normal launch of A restored A. Repeating with the root override unset restored the default instance while B remained separate. The default user data directory under `$XDG_DATA_HOME/com.prompthub.desktop` held one first revision of fixture `4c99b126-7588-42b3-8c48-e6be0d545bd4`. The isolated counterpart was `d0c264a6-152a-4f54-ac46-0f28209084fe`.

On Windows the native helper processes and named pipe tests covered success, refusal before send, incompatible protocol, and lost write receipt. The AppState and real temporary SQLite fixtures exercised backup creation, restore, data-path recovery and return to the default path under ownership. A restart-pending write returned `CONFLICT`. The tests checked both old and selected libraries. The interactive window and tray observations above were made on Ubuntu.

## Ubuntu installed desktop and offline helper (#13)

**Passed on 2026-11-29.** An independent Ubuntu 24.04.5 LTS amd64 guest ran the installed GTK desktop and its bundled console helper. The release sources came from Git archive `ab07ff373a373ac705efe6d8203398ab8f0b3ca1`. Node 24.22.3, Rust 1.100.1 and the repository lockfiles built `PromptHub_1.0.0_amd64.deb` with `npm run tauri build -- --bundles deb`. Its SHA-256 was `20bf253ef04fb76b930abbffb14c8d42bab4d9b25827963ac024f56d7d1479a1`.

`dpkg -i` installed `prompt-hub 1.0.0 amd64`. Package verification passed for the installed files, including `/usr/bin/prompthub` and `/usr/bin/prompthub-helper`. A clean copy of the skill ran from outside the checkout with `PROMPTHUB_TEST_INSTALL_ROOT` unset. The desktop used WebKitGTK 2.52.6 on a private Xvfb display with Openbox and a session D-Bus inside WSL2.

| Check | Observation |
| --- | --- |
| Offline write | The desktop initialized root A and exited completely. The skill reported `offline` and returned ID `a944e930-6d19-407e-b89d-e7da344d3acb`, version 1 and tags `["写作","审校"]`. An X11 map-event listener observed zero newly mapped top-level windows across status and both creates. No desktop or tray process remained. |
| Native readback | The reopened library found **Offline acceptance** through the 写作 tag and keyword `Offline` after a nonmatching search returned no record. Detail showed both tags, the exact multilingual system and user text, and the literal placeholder. History showed **v1 · Created**. The outgoing reference resolved to **AnchorFixture**, ID `a2111470-c922-4f85-8458-5408ca04bad0`. A read-only check matched the receipt ID and first revision. |
| Invalid requests | Missing body, an unexpected database-path field and an unknown action returned `VALIDATION`. The root retained two prompts and two versions. While A was open the helper returned `CAPABILITY_UNAVAILABLE / desktopUnavailable` for a write. |
| Root isolation and focus | With only desktop B open, a helper write to A left B's active X11 window unchanged and B contained zero matching records. With both native windows open, two secondary launches restored B and A respectively. A second default-root launch also restored its window while an isolated window held focus. |
| Path selection | The stable pointer selected a separate, initialized database while the old default database remained present. Receipt `9b726a30-11e9-4c39-8b6e-a1916efbd896` occurred once in the selected database, zero times in the old database, and appeared after desktop restart. Making the selected database read-only returned `IO` with an unchanged file digest. The disposable user's platform-default directory also accepted a write with the data-root override unset. |
| Owner termination | The running desktop held a lock file owned by its UID with mode `0600` inside its mode-`0700` runtime directory. After SIGKILL of that identified fixture desktop, the installed helper acquired ownership, saved `d88155a2-4980-4edd-84b3-828c4a6b9dcb` and produced one initial version. |
| Committed WAL | An initialized fixture had a main file at version 9999, its current version 8 committed to a nonempty WAL, and no SHM. With an unavailable temporary directory, installed `status` succeeded, preserved both file digests and created no SHM. A subsequent create succeeded at version 1. |

The native window captures show the [filtered library](evidence/ubuntu13-library.webp), [prompt detail](evidence/ubuntu13-detail.webp), [initial version](evidence/ubuntu13-history.webp) and [outgoing reference](evidence/ubuntu13-references.webp).

### Repeat the fixture

1. In a disposable Ubuntu desktop account, build the named revision with `npm ci` and `npm run tauri build -- --bundles deb`. Install the resulting deb with `sudo dpkg -i`, copy `skills/prompthub` to an independent directory, then change to a temporary working directory. Leave `PROMPTHUB_TEST_INSTALL_ROOT` unset throughout.
2. Create two absolute temporary directories A and B. Launch `env PROMPTHUB_TEST_APP_DATA_ROOT="$A" /usr/bin/prompthub`, allow the library to initialize, and fully quit. Confirm that `pgrep -x prompthub` finds no process. Set `PROMPTHUB_TEST_APP_DATA_ROOT="$A"` only for calls that should target A.
3. Send one JSON object on stdin per invocation of `python3 "$SKILL/scripts/invoke.py"`. Create **AnchorFixture** first, then send the following request. Compare the returned ID, tags and current version with the native results.

   ```json
   {"protocolVersion":1,"action":"create","input":{"title":"Offline acceptance","systemPrompt":"合成系统","userPrompt":"中文 \"first line\"\n{{topic}}\n@@AnchorFixture","tags":[" 写作 ","审校","写作"]}}
   ```

4. Reopen A, select 写作, search for `Offline`, and open the record. Inspect its Content, Version history and References tabs. Close A, launch B and record `xdotool getactivewindow` before and after an offline write to A. Open both and launch each root a second time to verify focus restoration. Repeat default-root startup with the override unset in the disposable account.
5. To repeat the selected-path check, use SQLite backup to copy a fully closed synthetic library into a separate directory. Write its absolute directory as `dataPath` with an `updatedAt` string to A's `data/data-path.json`. Keep A's original database. Create another synthetic record through the skill, query both databases read-only by receipt ID, and reopen A.

The controlled transaction race, malformed libraries, crash behavior and strict preflight cases are also executable in [the Rust integration fixtures](../../../crates/helper/tests/helper_offline.rs) and [the cross-process ownership fixture](../../../crates/helper/tests/root_ownership.rs).

This receipt covers Debian installation and native Ubuntu desktop behavior on a virtual X11 display. Windows and macOS installers, AppImage execution and online tray requests were unverified in this run. The Codex host invocation is covered separately by #17.

## Windows offline search and readback (#15)

On 2026-11-29, a clean copy of the skill ran from an unrelated temporary directory on Windows 11 with the 1.0.0 debug helper in an isolated fixture installation. Both `PROMPTHUB_TEST_INSTALL_ROOT` and `PROMPTHUB_TEST_APP_DATA_ROOT` pointed into the disposable fixture. The launcher sent UTF-8 JSON on stdin. No desktop was open for that root.

Five synthetic prompts occupied alternating public and private positions. A page size of two returned two items and then one. Both pages reported a total of three, with `hasMore` true and then false. The two prompts titled **Duplicate** retained distinct IDs, `2da7c274-72c5-4475-9581-8194a5811611` and `e683649c-9701-452e-8697-7f717a9210a5`. Combining the keyword with both exact tags returned the first ID. A private-only tag returned zero matches. Reading the first ID preserved the multiline system and user text, leading and trailing spaces, placeholder and literal reference. Reading a known private ID and an absent ID returned identical `NOT_FOUND` envelopes. The database digest remained unchanged across reads and the launcher emitted no stderr.

The [offline helper fixture](../../../crates/helper/tests/helper_offline/reads.rs) also checks encrypted private rows, ordered messages, resolved references, exact tag boundaries and usage/history counters. The [shared read tests](../../../crates/core/src/helper/reads.rs) compare the helper with the locked and unlocked desktop card projection. This Windows CLI run used a simulated installation directory. Native desktop and Codex interaction are tracked in #17.

## Ubuntu installed search and tag editing (#15, #16)

The Ubuntu 24.04.5 guest installed two successive 1.0.0 deb packages and ran the skill launcher from outside the repository. Each installation passed `dpkg -V`. All records used a temporary root. Installation discovery ran with `PROMPTHUB_TEST_INSTALL_ROOT` unset.

| Installed source and artifact SHA-256 | Observations |
| --- | --- |
| `2457525dab04d89c3e7188aa2dc8e585a150afe3` · `f2b5f2d634cd9c1e0697322a06d7cdd1e04fac613c07fd3275c24a0d9200e31f` | On fixture `8f979844-3f18-446e-b202-7ed2ef36ea38`, repeating an offline append kept v2. A stale replacement returned `CONFLICT`. Replacing with Release and Exact produced v3. In the reopened native app the [Release filter](evidence/ubuntu16-filter.webp) returned just that prompt, its original multiline text was intact and [history](evidence/ubuntu16-history.webp) showed v1–v3. Two simultaneous installed helper processes appended Left and Right to `46f70f8e-6b6d-4e99-94d4-31728a4e0e4b` while the desktop was open. Both succeeded at successive versions, and both labels remained. |
| `df97ba544c227433140e5f825b049db2f267fe2b` · `03d8f0b33a6f26b94c987989f2c1a4595475577ab0a066080e8b2c975e79ce6b` | With the desktop exited, two pages of size 2 returned 2 then 1 summary, both with total 3. The private fixture was excluded before pagination. Equal titles retained IDs `79219b2d-0725-4790-83d3-4d0ee4ae186e` and `9530373b-45fb-46c5-a0e1-fc27acbc4830`. Exact tag intersection selected one item. A substring or a private-only tag selected none. Reading a private and an absent ID produced identical `NOT_FOUND` envelopes. ID-based readback preserved surrounding spaces, newline, Chinese text, a literal placeholder and a literal reference. Repeating the tag, GUI history and two-process checks on this combined package also passed. |

The Ubuntu private marker above used a synthetic visibility flag. The Rust tests also created encrypted private records through the service and exercised the locked and unlocked desktop states.

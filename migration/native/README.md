# Legacy desktop reference · #19

**No qualified comparator or rollback set is available.** The Windows session was interactive, but its active displays were 240 and 143 Hz. No disposable account or VM was verified. There is no 60 Hz run, trace, profile or release-maintainer sign-off. No timings, visible rows, build IDs or archive receipts can be inferred from the source. Keep Tauri the default until the installed replacement qualifies on that platform.

**Development acceptance (#18).** The user waived the development gate and owns final manual verification. This covers the disposable 60 Hz reference session, formal sampling, profiling and sign-off (#19), disposable Windows login registration, notification permissions, live facility loss and sign-off (#41), and equivalent environment-specific manual checks on later tickets. Record those results as outstanding, not passed. This does not waive missing functionality, known defects, runnable tests or safety checks. Closing a development ticket does not qualify a release, authorize a default switch or permit removing fallback pairs before actual three-platform rollback sign-off.

- [Inventory](inventory.json): replay contract at [dev 4223c27](https://github.com/bahayonghang/PromptHub/commit/4223c27d85e8c1bfb6db522704b8c10c7ef28c08), not a claim about the current branch.
- [Fixtures](fixtures/): versioned generator, synthetic inputs, actions and expected results. [Capture](capture/): recorder, scoring, invalid-page check and operator procedure. Use these from the migration checkout, **not** by copying them into the reference source.
- [Evidence index](evidence/index.json): [unavailable Windows reference](evidence/windows-x86_64-release.json) and installed targets. [Rollback index](rollback.json): target slots, not authorized installers. Null means unknown or absent, never zero latency or an empty but successful sample.

From the migration repository root run `python -B migration/native/test_inventory.py -v` to check the frozen contracts. This neither launches a window nor qualifies the product.

## Replaying a check

Find a stable `checks[].id` (for example `library.favorite`), follow `replay` and compare with `expect`. `source` is relative to the pinned repository root; line ranges are inclusive. `issue` is the child responsible for preserving or changing the behavior. `status` records lack of execution evidence, **not** absence of the feature. Use `jq '.checks[] | select(.issue == 25)' migration/native/inventory.json` to list a child's checks. Keep these check IDs when recording results. Before each default switch and retirement, compare the integrated dev tree with the pin, add new IDs for changed behavior and rerun affected dependencies. Preserve the original source, expectations and unavailable attempt separately from later results.

| Surface | How to interpret it |
| --- | --- |
| `reachable` | Follow the mounted app from Prompts, Dashboard or Settings, including automatic startup calls. `Mod` means Ctrl or macOS Command. A test of a store alone does not establish native reachability. |
| `registered-only` | Invoke the named operation through the existing Runtime Bridge in a separate controlled adapter test; some have an API wrapper but no mounted caller. Do not add a menu, general CLI or test backdoor to the reference. |
| `helper` | One action per request through the **matching installed launcher**, not the WebView or direct database writes. |
| `persistence`, `capability`, `integration` | Inspect state after reopening, denials, transport or real OS behavior as specified. Use copies of the fixtures and fault injection at controlled external boundaries. |
| `unprovisioned` | Updater UI and plugin commands exist, but the example endpoint and placeholder key are not a service. Do not contact them. |
| `qualification` | Measurement or installed-product gates from #18 and its children, not promises that the old app already passes them. |

The command inventory is a partition of `src-tauri/src/lib.rs:196-324`, using the command renames in `src-tauri/src/commands/` and the literal `app_status`: 90 reached through the shell, 35 without a mounted control, three updater operations without a provisioned service. The row that owns a wire name is not necessarily its only caller. For example, the editor and the palette also use library operations. Compare `src/components/layout/AppShell.tsx`, `src/features/settings/SettingsView.tsx` and `src/features/prompts/components/detail/PromptDetailModal.tsx` with the registrations, not just API declarations. There is no Rules destination, background sync workflow or general AI transport command. Sync has connection tests, scoped ZIP export and local backups. Media references in detail are not the binary image/video operations. The installed skill is not the retired Skill workspace.

### Safe inputs and tests

Use a disposable OS account or VM with supported input, GPU and display. Never open a personal root, log clipboard contents or include credentials, Prompt bodies, free-form errors, absolute user paths or raw screenshots in evidence. Use fresh working copies outside both checkouts, reset between independent scenarios **only after full exit**, and fence destructive or OS-changing checks to explicitly authorized disposable environments. Use mock evaluation profiles and isolated test transports, never live providers or production signing. If a prerequisite is missing, record unavailable rather than trying the user's settings.

- For source-level exercises, `PROMPTHUB_TEST_APP_DATA_ROOT` must be an existing, absolute, isolated directory for both processes; the database belongs under `data/prompthub.db`. The override changes instance identity. For installed discovery leave **both** `PROMPTHUB_TEST_APP_DATA_ROOT` and `PROMPTHUB_TEST_INSTALL_ROOT` unset and work outside the checkout in a fresh account. Do not use an override to claim installation evidence.
- Run the named frontend files via `npx vitest run <file>` in the pinned checkout after `npm ci`. A **Rust filter** means `cargo test --locked --manifest-path src-tauri/Cargo.toml --features helper-bin --lib <filter>`. For a named **integration target**, including `*_properties`, use `cargo test --locked --manifest-path src-tauri/Cargo.toml --features helper-bin --test <target>`. A zero-test match is not a pass. For registered-only behavior, pair service assertions with an adapter replay of `runtime.invoke(name, args)` from `src/runtime/index.ts`, using the row's wire name, camelCase arguments from the cited handler, and the real disposable state. Compare result data or `BridgeError.code`; a simulated bridge response alone is not backend evidence.
- Helper replay: select the archived `skills/prompthub` directory matching the desktop/helper. From an unrelated directory, feed `python <matching-skill>/scripts/invoke.py` one UTF-8 object on stdin per invocation: `{"protocolVersion":1,"action":"status","input":{}}`. Use the other five inputs in `skills/prompthub/references/protocol-v1.json` with current synthetic IDs and versions. Pipe inputs and consume replies privately, not via command arguments or a transcript. Replay all six foreground, hidden and fully offline. A lost write receipt requires inspection, not resend.

### Cross-shell helper replay (#22, migration checkout only)

Build the matching pair with `just native-build`. To obtain the two test executable paths, run `cargo +1.90.0 test --locked -p prompthub --lib --no-run` at the root and `cargo test --locked --test startup --no-run` in `native/`. Use the paths Cargo reports, resolving each from its own working directory. From the root run:

```sh
python -B -X utf8 native/tests/desktop_pair.py --desktop <native-executable> --helper <helper-executable> --legacy-test <prompthub_lib-test> --native-test <startup-test>
```

The script stages the pair and skill outside the checkout and drives the two host test executables through their startup adapters. It resolves the default root without opening it. All library operations, including simulated crashes and concurrent launches, use disposable roots. This checks the launcher and local transport without a GUI. It cannot establish visible focus, tray behavior, or installed discovery. Verify those separately on the running product.

The paired replay also checks private visibility (#29). Before lock, while
locked, after unlock and after a locked restart, the desktop sees the private
card without a keyword. Only the unlocked desktop can read its protected
fields. Both searches exclude private keyword hits. The online helper sees
only the public ID and count, and hidden IDs behave like missing IDs for
reads and tag writes. Release of the owner repeats the helper checks offline.
 The probe prints only synthetic IDs and a lock flag for this comparison.
The paired replay also opens a native editor draft before a helper tag append
and releases its body-only save after that append commits (#31). It repeats
the writes concurrently, checks both receipts and the merged definition, then
replaces tags with a stale and a current version. Neither a no-op nor a
rejected body save may change the helper's view or advance the revision.

### History and restore (#30)

Open a saved Prompt, edit its body, save and reopen. Open History and select
the first version with Home, the next with Right, and the current one with
End. Read the Added and Removed sections, including long mixed-script lines
with Page Up and Page Down. Compare ordered Chat roles, defaults, references,
media, tags, source, notes, privacy and custom type snapshots. A dirty draft
must survive changing tabs and cannot be overwritten by Restore.

Try a 1,001-character snapshot name and check that the revision count did not
change. Create a named snapshot with at most 1,000 characters. Names are
metadata: do not put private information in them. Select an older version,
cancel Restore with Escape and check the original rows. Confirm once, then
quit and reopen. Compare all earlier rows byte for byte and check the new
head, its parent, source, resolved type and list metadata. This is a new
revision of one Prompt, **not** application or data rollback.

Use `just native-check` to exercise a deleted Prompt, missing history, failed
read and retry, a delayed result after switching Prompts, stale authorization,
an intervening write and a failed restore. Verify a private revision of a
public Prompt is also inaccessible after lock.

### Private Prompts in the Release window (#29)

On a new disposable root, create a public control with the matching helper.
In Settings → Security set a throwaway master password. Save a new private
Prompt with distinct markers in its title and body. Check the public and
private searches above in the library and helper after each lock transition.
Inspect the protected fields of the current record and its revisions for
encrypted values. Test the FTS index with `MATCH`, not an unfiltered read of
the external-content table.

Request Lock with an unsaved private edit. Keep editing must preserve it;
Discard must lock without saving it. Repeat with Save and check the saved
revision after unlocking. While locked, inspect the accessibility tree and
check copy and edit denial. Try an incorrect password, retry, change the
password and quit fully. On restart verify the library starts locked, the old
password fails and the new one opens the same record. Do not record secrets,
body text, clipboard contents or unredacted window trees in evidence.

### Native search and paging (#24)

Generate each [v1 fixture](fixtures/README.md) outside Git. Verify the marker and closed database digest before launching the matching Release pair on a fresh copy. Use the English catalog. Run the manifest's startup, search, folder, tag and favorite cases in order. Return to the initial unfiltered first page between cases. Enter the exact keyword; record committed Unicode input separately from testing composition in a real IME.

For each final action, read the visible range and the ordered `prompt-row-PH…` IDs from Windows UI Automation. Starting at offset zero, move down through overlapping viewports until the last row of the page appears. Keep the exact order, including overlap. A transient loading state is not an empty result. Do not export input text, titles, bodies, paths or raw trees.

Run `python -B -X utf8 migration/native/window/search_pages.py <record.json>` on the sanitized development record. It checks both input hashes, each terminal action, the full first page and the exact total against the pinned manifests. This checks results, not input-to-presentation latency. Separately change scope on page two, remove each filter, clear a query before dispatch, and retry a failed read. The editable search and correct page must survive a missing sidebar count.

### Library layout and favorites (#25)

Replay `list-grid` and `grid-list` separately on fresh copies of both v1 samples.
At each step check the presented `prompt-list` or `prompt-grid`, its first
visible ID and the range before walking the rest of that page. Collect row or
card IDs in reading order from overlapping viewports. Return to the original
anchor before the next action. Validate the recorded layout, anchor, order
and counts with `python -B -X utf8 migration/native/window/search_pages.py --layout <record.json>`.
These walks establish correctness only. They are not timing samples.

For the native Grid, record expected and observed IDs in each complete
horizontal band. Use the ordered fixture page and an independently specified
column count. With the default rail, density and text size, expect three
columns at 1200×800 and two at 800×600. Exercise one column with enlarged
text and four in a wide window. Check title and preview bounds, count, and
all three footer actions inside each card. A short final band must match
the remaining page IDs. Verify a missing neighbor or clipped Copy fails
the observation. Keep these checks separate from sealed timing runs.

Repeat away from the first page with filters and a selection. Toggle a favorite
by pointer and from the keyboard without opening an editor or Info. Check the sidebar
count, membership and surviving selection, including removal of the only item
on the last Favorites page. Never change the sealed reference database.

### Native workbench checks (#23, #26, #27, #32, #33, #39, #40, #41)

Use the opt-in Release pair from `just native-check`, not the pinned comparator.
Start with an isolated v1 sample of 25. In the library, Tab to a row, press
End, move back to a locked title and Tab to its Info action. Check the
reader's spoken text separately from UIA selection and the visible focus
ring. In both List and Grid, a single body click or accessibility selection
must focus and select immediately. Enter, Edit or a same-body double-click
opens Content once. A locked Prompt opens only read-only Info with public
metadata and unlock guidance. Escape returns to the invoker or a surviving
neighbor. Check Home, Down and Enter
after recycling. Count only whole rows at offset zero, excluding
window chrome and clipped cells. Check that opening and leaving Settings
keeps the folder scope until explicitly cleared.

On Windows, copy a disposable row with the Copy button, then with Ctrl+Enter
on the row. Compare the actual clipboard with the expected text without
logging either value. Check the live count and the exact usage in the
editor's Metadata tab. Verify the update timestamp and revision stay
unchanged. Repeat with the clipboard
held open by another process and with a locked row. Neither attempt should
change the clipboard or usage. Use a public Prompt containing `{{topic}}` to
check empty input, cancellation and a confirmed substitution. After exit,
check usage events, revision count and update time in the same test library.

In batch mode, capture the selected synthetic IDs immediately after a click,
a same-body double-click, quick clicks on two IDs and non-repeating Enter.
The second click of a double-click on the same body must leave membership
unchanged. Keep Edit and Info visible and disabled. Check that Favorite
and Copy preserve membership and that blocked actions never write. Record
the selected IDs, open target, copy outcome and usage before and after each
case separately for List and Grid. Check the same gestures on a recycled
cell and after a drag. Do not include titles, clipboard data or raw trees.

In the editor, move between tabs with the arrow keys, Home and End.
Scroll the draft and navigation separately. Change a Chat message, open
another tab and return to check the draft, selection and caret. During
composition, neither Save nor Copy should commit the unfinished input.
Check History and Playground comparisons side by side in a wide window
and stacked in a narrow window.

Use Ctrl+N to create a text Prompt and Ctrl+S to save. Reopen it, edit the
title, press Escape twice and verify that the draft still has the edit.
Exercise Keep editing, Discard and Save separately, including a rejected
save and a window close request. Duplicate the saved Prompt, cancel one
deletion, then confirm another. Check the original, the nearest surviving
row and keyboard focus after each dismissal. Check undo, redo, long text
and Enter during real IME composition separately from ordinary text entry.

### Windows development replay (#68)

Use the current Windows desktop for this attended **development** check.
Start with a clean committed build from `just ci`. Stage the matching Release
`prompthub-native.exe` and `prompthub-helper.exe` side by side outside Git.
Confirm no other PromptHub or tray owner is running. Use only the synthetic
libraries below. Keep system settings unchanged. Copy affects the actual
clipboard. Keep clipboard values, prompt text, paths, raw trees and captures
out of the report.

**Interactive inputs.** From the checkout root, run this Python 3.12+ snippet
with `python -B -X utf8 -` for each size (0, 25, 10000). Use a fresh temporary
directory for each run, including a new theme or edge position. This reuses
the schema and initial inserts from [gpui.py](fixtures/gpui.py) on a new
database. It never opens a recorder fixture or creates its marker.

```python
from contextlib import closing
from pathlib import Path
import hashlib, json, sqlite3, tempfile
from migration.native.fixtures import gpui

size, theme = 25, "light"  # Repeat with 0 and 10000 and with dark.
ask, later_page, variables, edge = True, False, False, 0
temp = Path(tempfile.gettempdir()).resolve()
if any((p / ".git").exists() for p in (temp, *temp.parents)):
    raise SystemExit("Use an external temporary directory")
root = Path(tempfile.mkdtemp(prefix="ph-interactive-", dir=temp))
path = root / "data/prompthub.db"
path.parent.mkdir()
with closing(sqlite3.connect(path)) as db:
    gpui.populate(db, size)
    with db:
        prefs = dict(theme=theme, language="en", autoSave=False,
                     themeFamily="airy-glass", closeAction="ask" if ask else "exit")
        db.execute("INSERT INTO settings VALUES ('app', ?)", (json.dumps(prefs),))
        if size:
            db.execute("INSERT INTO prompt_type_definitions VALUES "
                       "('t1','Analysis','analysis','text',?)", (gpui.SEED,))
            db.executemany("INSERT INTO folders(id,name,created_at,sort_order) VALUES (?,?,?,?)",
                           ((str(i), f"Workflow 長い研究用フォルダ and long folder {i}", gpui.SEED, i)
                            for i in range(1, 15)))
            db.execute("""UPDATE prompts SET title=id||' · Library 任务 歴史 and reference steps',
                description=CASE WHEN rowid%4=0 THEN NULL ELSE
                'Compare this entry across sessions and check the result. A second sentence completes the example.' END,
                tags='["guide","Test"]', folder_id='1'""")
            db.execute("UPDATE prompts SET title='Matching prompt' WHERE id IN ('PH00002','PH00003')")
            db.execute("UPDATE prompts SET type_definition_id='t1' WHERE id='PH00001'")
            db.execute("""UPDATE prompts SET is_private=1, description='NEVER_SHOW_SENTINEL',
                user_prompt='HIDDEN_SENTINEL' WHERE id='PH00004' OR (id='PH00061' AND ?)""",
                (later_page,))
            if variables:
                db.execute("UPDATE prompts SET user_prompt='Hello {{name}}' WHERE id='PH00002'")
            if edge:
                db.execute("UPDATE prompts SET title=?,description=? WHERE is_private=0",
                           ("█" * edge + " " * 13, "█" * edge + " " * 14))
            db.execute("""UPDATE prompt_versions AS v SET title=p.title, description=p.description,
                user_prompt=p.user_prompt, is_private=p.is_private, type_definition_id=p.type_definition_id,
                type_definition_name=CASE WHEN p.type_definition_id='t1' THEN 'Analysis' END,
                type_definition_base_kind=CASE WHEN p.type_definition_id='t1' THEN 'text' END,
                tags=p.tags, folder_id=p.folder_id FROM prompts AS p WHERE p.id=v.prompt_id""")
    assert db.execute("PRAGMA integrity_check").fetchall() == [("ok",)]
    assert db.execute("PRAGMA foreign_key_check").fetchone() is None
    for table in ("prompts", "prompt_versions"):
        assert db.execute(f"SELECT count(*) FROM {table}").fetchone() == (size,)
print(root, hashlib.sha256(path.read_bytes()).hexdigest())  # Keep this local.
```

Record the closed database digest. Privately retain the exact new root.
Launch the staged desktop directly with no arguments. Remove inherited
`PROMPTHUB_*` and `WEBVIEW2_*` variables from its child environment and set
only `PROMPTHUB_TEST_APP_DATA_ROOT` to that absolute root. For the restart
check, Quit completely and launch the same pair and root again. Never use
`just dev-live`. These synthetic lock markers exercise disclosure only.
For an actual lock/unlock race use a separate library with a throwaway
password and an encrypted private prompt as in [#29](#private-prompts-in-the-release-window-29).

**Foreground sequence.**

1. At size 0 check first use. At 25 check a missing search term, then clear
   the search. Reset the divider to 232 and start at offset zero with
   default text and density. Expect PH00001 through PH00025 in order by
   Updated descending. PH00002 and PH00003 deliberately share a title.
   Compare ordered IDs, including the last one-card band at three columns.
   Require every complete cell's reading block, count and three distinct
   actions to fit as in [#43](#reading-and-focus-replay-43).
2. Record the actual window DPI and client, navigation, content and results
   bounds from the window and accessibility tree. Convert physical to
   logical coordinates with the observed DPI. Resize 1200×800 → 800×600 →
   761 → 760 → 759 → 720 at 600 high and back. Check at least 10 and 6
   whole List rows at the first two sizes. Expect Grid to fit 3, 2, 1, 2,
   2 and 2 columns respectively, then 4 at 1500×800. Focus PH00006 in
   Grid at 1200×800 and shrink to 800×600. Keep its Copy target and the
   whole card visible. Repeat after scrolling past the selection and verify
   the viewport stays with the new reading position.
3. Drag through Grid column changes to the 184 minimum and the maximum
   leaving 480 usable units after the divider. Try Escape and interrupted
   capture. Use Left, Right, Home and double-click. Save a wide choice,
   shrink through the 56-unit icon rail and restore. Visit Dashboard and
   Settings, go Back and restart. Only Settings keeps its own 232/56 rule.
4. At size 10000 set `later_page=True`. Filter by folder 1, sort by Created
   descending and move to page two (PH00051–PH00100). Select PH00051,
   scroll beyond it, resize, switch List and Grid, and select again.
   Use PH00058–PH00061 for the [batch and direct editing trials](#native-workbench-checks-23-26-27-32-33-39-40-41).
   Require exactly one result per eligible activation in both views.
   Check read-only Info and the disabled Copy slot on PH00061, including
   accessible names, shortcuts and unchanged usage. After save or delete
   verify the surviving ID, focus and viewport or a valid empty destination.
5. At size 25 with `ask=True` and `variables=True`, cancel variable entry on
   PH00002. Follow [#67](#blocking-panels-67) through a dirty draft, palette
   and close decision. For the [#64 optical comparison](#editor-material-64)
   use separate light and dark roots with two recorded nonzero `edge` lengths
   that place the edge inside the same clear strip. Compare sharp, frosted,
   offline tint-only and solid controls. Check single and stacked panels,
   sharp wells and exterior, and the first click after dismissal.

**Keep evidence separate.** In `native/` run
`cargo test --locked --bin prompthub-native library::grid_tests::mounted::`
for NSH geometry at 100%, 125% and 150% device scale, seven locales, 200%
text, IME events, stale authorization, empty states and read retry. The DPI
tests round client sizes to integer device pixels before layout. Report
mounted observations separately from actual foreground scales and input.
Use [the recorder checks](capture/README.md#safe-checks-no-desktop-app-or-database)
and [fixed click diagnostic](capture/README.md#local-windows-core-diagnostic-not-a-timing-run)
on fresh standard inputs only. Run the Release recorder self-test and the
[GPUI fixture and scorer checks](capture/README.md#gpui-foreground-replay-v3-50--60).
Record wheel response and foreground idle separately. Local readbacks
cannot establish presented frames, #50 timing budgets or installed
qualification.

Keep a fresh private `gpui-61/68/<run-id>/` outside Git and data roots for
each attempt. Record the commit, binary hashes, Windows build, effective
DPI, theme, effects, input options and digest, steps, expected and actual
outcomes, failures and gaps. Link child run IDs in the redacted summary.
Leave missing core checks blocked. For guidance changes export committed
HEAD with `just native-standalone OUTPUT` to a fresh external directory and
record that commit.

### Editor material (#64)

Use a disposable Windows Release window. Record the commit, binary hash,
OS build, effects settings, active state, scale, client bounds, theme and
synthetic fixture. Use the same clear panel strip in Create and Edit, in
both light and dark. Move a synthetic high-contrast edge between two known
positions. At each position measure repeated unobstructed references,
active frost and an opaque control. Apply a uniform tint to the sharp
reference offline. Record sharp repeatability before comparing normalized
10% to 90% luminance widths. The active edge must move with the source and
broaden beyond repeatability against both controls that still show it.
The offline tint must fail the same broadening test. The opaque panel must
hide the edge. Inspect the exterior, wells, text and caret for softness.
Check composite contrast at 4.5:1 for text and 3:1 for large text and indicators.

Exercise first click, typing, selection, composition, cancellation, rapid
reopen, lock and idle. Record failures separately from unsupported systems.
Keep the [fixed foreground diagnostic](capture/README.md#local-windows-core-diagnostic-not-a-timing-run)
separate. Do not add a Release override or store source pixels. See the
[renderer source and license](../../native/vendor/README.md).

### Blocking panels (#67)

Use a fresh synthetic profile with **When closing the window** set to **Ask**.
Open a dirty editor and select part of a field. Outside composition press
Ctrl+K, type a query and request window close. Tab and Shift+Tab must wrap
inside the close decision. Cancel back through the same palette input to
the same draft, caret and selection. Repeat with the unsaved decision
instead of the palette. Test a queued release on a covered action, then
verify the first eligible click after dismissal takes effect exactly once.
Exercise IME composition, rapid reopen, activation, scale and theme changes.
Lock and immediately unlock with a private draft and pending suggestions.
Check that late results cannot restore protected pixels or accessible text.

Repeat the [editor measurements](#editor-material-64) in both themes.
At 720×600 open the blocking filter chooser. Compare the right side of
the close decision above it with the decision alone over the same uncovered
workbench edge. Use identical bounds, scale, two source positions, repeated
sharp controls, offline tint and an opaque control. Both active transitions
must follow the moving edge and match a single blur within measurement
error. Cancel and measure the newly exposed chooser against its own
single-panel control. Check text, warnings, controls and the sharp exterior.
Inspect locked Info outside batch mode, variable entry and cancellation,
organization and batch dialogs, Settings confirmations and maintenance
previews. Verify that a tooltip and copy feedback alone never initiate a
filter. Keep raw observations outside Git and record only redacted run IDs.

### Portable library (#35)

Use two empty disposable roots. In a fresh external directory, build the
reference service probe from the pinned source, **not** the current Tauri
adapter (which now shares core). In Git Bash set `scratch` to an absolute,
empty, non-personal directory and run from the repository root:

```sh
git archive --output="$scratch/reference.tar" 4223c27d85e8c1bfb6db522704b8c10c7ef28c08 src-tauri
tar -xf "$scratch/reference.tar" -C "$scratch"
mkdir "$scratch/src-tauri/examples"
cp migration/native/window/legacy_bundle.rs "$scratch/src-tauri/examples/"
cargo +1.90.0 build --locked --manifest-path "$scratch/src-tauri/Cargo.toml" --example legacy_bundle --target-dir "$scratch/build"
probe="$scratch/build/debug/examples/legacy_bundle"
"$probe" export "$scratch/reference.prompthub"
"$probe" verify "$scratch/reference.prompthub"
```

In the isolated native Release window, open Settings → Storage. Export the
empty library. Cancel the native file picker, then choose the reference bundle.
Expect one addition, one revision, two folders and one image. Check that the
library and backup count do not change on preview or dismissal. Import once,
inspect the nested Prompt and export again. Run `"$probe" verify` with the
absolute path to **that second export**. The old importer must recover the
folder edge, Unicode title and body, revision and exact PNG in a fresh database.

Preview the same source again, check the conflict count, and try Skip,
Replace and Duplicate. Check history before duplicating. Discard a stale
preview after an intervening edit or lock; reselect the file before retrying.
The shared service tests cover v1, private envelopes, type remapping, unsafe
entries and injected install, commit and cleanup errors. The import uses a
safety backup, destination-local staging and a database transaction; cleanup
after an ordinary failure is not a process-crash atomicity guarantee.

### Single-run Playground (#36)

Use only a synthetic library. In a saved Prompt's editor open Playground.
Leave a local change unsaved and verify Preview messages uses the selected
**saved** version. Include system, user and assistant messages, one default
and a required value without a default. A missing value must stop before a
run is admitted. Check the ordered preview before and after changing versions.

In Profiles select Local echo, name a profile and save a revision. Set
`{"delayMs":2500}` and save a second revision. Choose it in Run setup,
start a long mixed-script input and move between output pages before the last
chunk. Cancel. Check Run history for a single cancelled result without the
partial output. Run again to completion. Quit, reopen, load the successful
run's settings and check the input, saved version, profile revision, messages,
duration and usage. The original profile revision must still be selectable.
Profiles are append-only. In Run history, filter the latest 500 summaries for
this prompt by outcome, profile revision, prompt version and the recorded
ISO date prefix. Check that paging follows filtering, changing criteria clears
old details, and Clear filters restores the first page.

Use only controlled transports for provider tests. A profile pointing at
`http://127.0.0.1/chat` with no key must be blocked before connecting.
Check the returned message and that the profile can be corrected. Never
enter or record a real key. Run `just check-shared` for redirects (including
return to the original origin), split events, cancellation ID reuse, private
commit during lock and key rotation. `just native-check` also drives the
mounted controls. A saved key is shown as presence only and is not silently
carried over to a different endpoint.

### Matrix authoring and replay (#37)

In a synthetic library, open a saved Prompt with two revisions and a required
variable. Use two local echo profiles with no credential. In Playground, save
an ordered set with a missing variable in the first case and valid inputs,
annotations and an expected answer in the second. Try invalid JSON and an
invalid evaluator pattern before saving. Check that the drafts survive and
no partial set or evaluator appears. Visit another Playground tab and return:
case edits and malformed imports must survive. Verify replacement requires a
choice when the current set has unsaved changes. Export the set, repair a failed import
and import as a new set. Confirm distinct IDs and exact expected whitespace.

Select both revisions and profiles, the original set and an exact evaluator.
Check the eight cell labels in revision, profile, case order. A render error
must have no child run. Use Down, End and Home to inspect the evidence, and
open a successful child. Compare generated checks in a second language;
recorded values and free-form notes must not change. Retry and check the new parent, original evidence
and reuse flags. Change a case before retrying; confirm which inputs changed.
For cancellation select one uncached, valid case and a delayed local profile.
Stop while its child runs. Reopen the saved matrix after restart and compare
status, processed and failed counts; there must be no live progress or lease.

### Reviewing recorded evidence (#38)

Use a synthetic Prompt with two saved versions and two local echo profiles.
Save two ordered cases and a manual evaluator, then run all eight cells.
Keep the library for a second launch. Never substitute the draft or the
latest test-set values for recorded run inputs.

1. From the library press Ctrl+K, find the Prompt and press Enter. Tab to
   Playground, then Matrix. Open the saved run. Navigate with arrows, Home
   and End. Pick three distinct cells, retain only the last two, then switch
   among outputs, inputs and evaluator evidence. Check that order and the
   matching revision and profile survive each switch.
2. Cancel a pending judgment. Neither evidence nor pending count may change.
   Confirm a decision, reopen, and check the saved outcome. A cache hit on
   a new matrix reuses execution, not a previous human judgment. Compare
   the child to Run history. A protected revision of a now-public Prompt
   must not expose inputs or offer to load redacted settings while locked.
3. In Labels move baseline between the two evaluated versions; set candidate
   independently. Roll back baseline from history. Check both targets and
   the appended movement after restarting. Compare the revision, run and
   matrix rows before and after the moves: only label data should change.
   Repeat with an uncommitted writer holding the disposable database. The
   UI must keep the last committed target, and retry only after release.

### Definition and clipboard parity (#28)

Use one disposable definition containing a required value with no default
and a second variable with a default. Check the create draft before saving,
then use the saved record from the list, the grid and its editor. Use the
platform modifier plus Enter in the editor. Do not paste into another app.

For **each** entry point, submit missing input, cancel, provide the required
value and confirm, then repeat with another process holding the clipboard
open only for the transfer. Check the default substitution as part of the
filled output. Compare the entire expected Unicode value in memory. On
Windows, check the clipboard sequence and confirm that the clipboard owner
belongs to the exact test process before reading `CF_UNICODETEXT`. Stop if a
different application intervenes. Never read the prior clipboard contents.

Compare the stored counter and the number of `prompt_usage_events` for the
same ID before and after each action. A successful saved copy increments
both by one without changing the revision or update time. A draft copy
transfers text but does not create a record or usage. Missing input,
cancellation and denial leave both the clipboard sequence and usage
unchanged. Save only the comparison result and count deltas.

### Command palette (#34)

Use the rail or Ctrl+K (Command+K on macOS) from the library, Dashboard and
Settings. Start with Favorites active. Find an item outside that filter and
close the editor: the scoped library or original destination must return.
Search for a missing title; New, Favorites, Toggle view and Toggle theme remain
available. Invoke Toggle view while suggestions load and again after they
appear. Both must change the layout, never open a similarly positioned result.

With five hits, repeat eight Down and eight Up movements five times. Check the
selected accessible option after each movement, then compose and commit a CJK
query without refocusing the input. Escape dismisses just the palette. Repeat
from a dirty editor with an off-page result; exercise Keep editing, Discard,
Save and an isolated write failure. A failed save must preserve the draft and
must not replay a pending destination when the editor is closed later.

In a fresh empty library, test New with Ctrl+N before focusing anything, then
close and press Ctrl+F. Type into search and use Ctrl+N again. Neither path
requires a selected row. On macOS substitute Command for Ctrl.

### Reading and focus replay (#43)

Use the [paired recorder](capture/) for Windows timings. A layout screenshot,
a successful UI Automation run or an unscored profile is not a timing result.
Run the following separately against **each** fixture on a disposable account,
using the verified Release pair and a fresh copy of the same logical dataset.
Do not enable the screen reader during timing runs.

1. Note monitor scale, OS text scale, in-window zoom, theme, density, reduced
   motion, IME, reader and automation versions. Start at offset zero, with
   no selection, default density and expanded rail. At 1200×800 and 800×600
   logical client sizes count only rows entirely between toolbar and footer
   (minimum 10 and 6). Record the ordered IDs of every complete row. Use
   the full `prompt-cell-<id>` bounds inside `prompt-list` and require its
   `prompt-reading-<id>`, `prompt-count-<id>`, Favorite, Edit or locked
   Info, and Copy bounds to be nonempty, contained and pairwise disjoint.
   The selectable `prompt-row-<id>` alone excludes the action strip. Reject
   a clipped Copy target even when the title fits. Exclude mounted overscan.
   Check title baselines, then repeat at 100/125/150/200%, both light and
   dark, increased and OS contrast, with and without reduced motion. Distinguish
   window zoom from OS scaling. Verify the last page, rail and batch actions
   remain reachable and the full long CJK title is available in the editor or locked Info.
2. Pair Windows UIA with Narrator, macOS Accessibility Inspector with VoiceOver,
   or Linux AT-SPI (Accerciser) with Orca. Verify actual speech and focus,
   not just node existence. Tab through the current location and search.
   Use Ctrl+F (Command+F on macOS), compose 中国 with an installed IME, cancel,
   then compose and commit. Check unchanged results during preedit, one final
   result set, clear, filter by Favorites and page forward/back on the large
   set. Compare ordered IDs against the fixture, not the number of mounted nodes.
3. Choose each sort key, then repeat the active one. Check the direction,
   active filters and result range. Verify that reversing the sort, entering
   Batch and switching layouts keep toolbar targets under the pointer.
   Select a mixed-script row. Change to Grid, navigate to an adjacent item,
   open Content, cancel, and verify spoken focus, selection and scroll offset.
   Switch back, edit and cancel; then copy with the shortcut and the adjacent
   row's button. Only the intended public owner should gain an event and use;
   check clipboard contents in the disposable account. Repeat with a locked
   item and a denied clipboard. Check for leaked text and recover without
   restarting. A stale result, wrong owner or missing accessible operation
   blocks acceptance on that platform.
4. Retain sanitized per-step operator observations separately from automation
   (IDs, roles, states and outcome only). Never export a raw tree, screenshots,
   speech recordings, prompt text or clipboard. If a reader, provider, scale
   or platform is unavailable, leave that observation unverified.

### Dashboard and preferences

Open Dashboard before and after a successful copy. Check the lifetime
total, the seven daily counts for the Prompt and the local date in Daily
usage. A pre-existing total without events must not populate the chart.
Verify Distribution and Recent edits at minimum width. Delete a synthetic
Prompt and reopen Dashboard to check that its events have disappeared.
Run `just test-timezones` and `just test-rust` for local midnight, daylight
saving transitions and concurrent copies. Use `just frontend-test-timezones`
for the React comparator in the full checkout.

In Settings, press Ctrl+F and search for **Dark variant** with Native Glass
active. Select the result. It should explain the Catppuccin requirement
without switching themes. Search for **Auto-save** and press Enter. Check
that focus moves to the switch without toggling it. Change the value once,
navigate to another setting and verify the saved value after a full restart.
A failed write should identify the setting and offer an explicit retry.

In Appearance, window zoom and increased contrast do not change Windows or
the saved font size. Change the language, theme and font order, quit and
reopen the same disposable library with the Tauri desktop to compare saved
choices. Launch preference storage is not OS registration. In Storage and
export, use controlled test transports only. Inspect a scoped ZIP separately
from a backup. In Backups and Data directory, cancel a preview before
confirming a fresh one. After restoration, check read-only status in both
sections, quit, and check the replacement on restart. Never use these data
operations for software rollback.

In Settings → System, test the window buttons and OS close separately.
Maximize, restore and leave full screen; check the original window bounds.
Reopen with each close policy. Under Ask, cancel once and then hide an
unsaved draft. Run the six helper actions while hidden, check that focus
stays put, then restore through the tray and a second launch. Tray Exit
must offer to save the draft. Check a failed save and a pending write
before confirming exit. Verify the owner releases the library before
testing the offline helper. When no tray is available, restore from the
taskbar instead.

Shortcuts last for the session. Try a local Dashboard shortcut while
focused and hidden, then a global Show shortcut and a conflicting binding
in a second isolated library. General → Start minimized and Launch at
startup are saved preferences. Only test System → PromptHub sign-in
registration on a disposable Windows login. Record actual registration,
notification delivery and permission denial separately from UI messages.

The per-ticket [development records](evidence/index.json) are current-session
observations, not installed checks or 60 Hz results. Keep raw frames, reader
output and paths out of Git.

### Signed updates (#42)

Settings → Updates shows the installed version and whether this installation
can check a trusted source. Ordinary unmanaged builds cannot check or install.
Use the [disposable signed-pair replay](update/README.md) for the Windows
supervisor, rejection vectors, same-root reads and recovery. Its local-only
fixture is not an installer. Repeat the replay with each actual package adapter
before qualifying a target. Never ship a fixture build.

## Rebuilding the source reference

These instructions identify inputs for a **new** reference build, not proof of an archived original binary. On each target OS start from a clean, separate repository with the pinned object available. Keep the migration tree and its branch out of this build. From that repository:

```sh
git worktree add --detach ../prompthub-legacy-4223c27 4223c27d85e8c1bfb6db522704b8c10c7ef28c08
cd ../prompthub-legacy-4223c27
git rev-parse HEAD
git ls-tree HEAD package-lock.json src-tauri/Cargo.lock src-tauri/tauri.conf.json scripts/stage-helper.mjs skills/prompthub
node --version
npm --version
rustc -vV
cargo --version
npm ci
```

Use Node 24 and Rust 1.90.0 selected for this build only (for example, `RUSTUP_TOOLCHAIN=1.90.0` in the build process environment). Require the full commit above and the following Git object IDs. Stop on a mismatch; do not update either lockfile. The source identities are **not** artifact SHA-256 digests.

| Input | Git object |
| --- | --- |
| `package-lock.json` | `37fff35e7ab8babc4d1034483122a524e7a45175` |
| `src-tauri/Cargo.lock` | `4651598440c1c07c64b2b2395244b54db561164b` |
| `src-tauri/tauri.conf.json` | `8dd4e2942689ad6cc1c5170b11d7dee0ae55c406` |
| `scripts/stage-helper.mjs` | `4db66b8178d40e33bd3dcdaf511964ad136a35d8` |
| `skills/prompthub` tree | `7aacdec922e4709ebca5cca241a357ddbeb511b2` |

Use the matching Tauri 2 build prerequisites. Capture the exact OS, SDK, compiler, WebView, bundler and package-tool versions before collecting evidence. With signing and publishing disabled, run the appropriate Release command from that detached checkout:

| Target | Prerequisites and command |
| --- | --- |
| Windows x86_64 | MSVC C++ tools, Windows SDK, WebView2, NSIS and WiX. `npm run tauri -- build --target x86_64-pc-windows-msvc --bundles nsis,msi -- --locked` |
| macOS universal | Xcode command line tools including `lipo`; `rustup target add --toolchain 1.90.0 x86_64-apple-darwin aarch64-apple-darwin` then `npm run tauri -- build --target universal-apple-darwin --bundles app,dmg -- --locked` |
| Linux x86_64 | GCC/build tools, WebKitGTK 4.1, GTK, Ayatana AppIndicator, librsvg, OpenSSL development packages, deb and AppImage tooling. `npm run tauri -- build --target x86_64-unknown-linux-gnu --bundles deb,appimage -- --locked` |

For a non-installed Windows comparator only, use `npm run tauri -- build --no-bundle --target x86_64-pc-windows-msvc -- --locked`, then `node scripts/stage-helper.mjs` with `TAURI_ENV_TARGET_TRIPLE=x86_64-pc-windows-msvc` and no debug override. This does not build, install or qualify either installer.

The Tauri hook builds the frontend and stages `prompthub-helper` using locked Cargo and `helper-bin`, including both macOS slices. Look under `src-tauri/target/<target>/release/` and its `bundle/` directory with the default Cargo target directory. Check the actual bundled helper, not merely the staging file. For Windows reference capture identify the exact Release `prompthub.exe`; distinguish this from an installed NSIS/MSI result. Record tool versions, commands, package metadata, binary SHA-256s and matching skill identity. Validate version 1.0.0, protocol 1 and `com.prompthub.desktop` against the artifacts before using them. The Windows evidence file records a local no-bundle build under `localBuildOnly`. It is neither an installed result nor an archived, measured or operator-approved comparator.

## Measurement and attribution

For the **unscored** Windows profile only, run `python -B migration/native/profile/prepare.py`.
Use an isolated temporary directory with no ancestor `node_modules` (set `TMP`
and `TEMP` for this command if necessary). Ambient Node typings can otherwise
change the pinned TypeScript tests. The script exports the fixed revision into
a new temporary directory outside Git
and adds only the [diagnostic probes](profile/). Keep `unscored.json` and its
SHA-256 with the diagnostics. From that export run `npm ci`, `npm run build`
and `cargo +1.90.0 build --release --locked --manifest-path src-tauri/Cargo.toml`.
Never install, stage or score this executable. Use a separate fresh generated
fixture in the disposable account. Set `PROMPTHUB_TEST_APP_DATA_ROOT` **only
for that child**. The probe build refuses a missing override, a non-generator
temporary location or an existing trace. Never use the normal profile.

Collect WebView User Timing entries beginning `ph:` in the operator's renderer
timeline; names are fixed, not user input. Pair each `send` with its `settle`
by operation and ordinal. `join:settled` marks the current five-way join,
`page:publish` precedes store publication, and `react:commit` is a layout
effect, not display. Capture actual compositor/display events separately.
After orderly full exit, copy `host-timing.csv` from the disposable fixture
root to the offline archive. Require a positive `frequency` header, a final
`complete` line and the expected spans for every interaction. Rows are
`kind,startQpc,endQpc` in completion order; pair nested intervals by time.
The fixed-size buffer rejects more than 8,192 spans. Missing, overlapping
ambiguous, or incomplete records invalidate attribution. No probe ran on
the scored executable. These sources are not a measured profile.

For scored runs use the untouched Release executable and the [capture procedure](capture/). Pair on the same hardware, 60 Hz, 1200×800 logical window, default settings and identical logical dataset digest. Capture offset, selection, visible IDs and controls at default and 800×600 minimum. Keep startup separately; for each case and size warm up 10 times, then pool three runs of 100 valid actions, nearest-rank p95 at rank 285. For motion pool frame intervals from three 10-second moving traces, reversing before boundaries. A wrong, stale, missing or unmatched result invalidates the run, not just the sample. Record list→grid and grid→list separately. Compare the first correct displayed page or view, not IPC resolution. Keep an idle foreground trace separate for #43.

### Source observations, not measurements

All paths below refer to the pin. `store` = `src/features/prompts/promptStore.ts`, `view` = `src/features/prompts/PromptsView.tsx`, `sql` = `src-tauri/src/services/prompt.rs`. The probes exist only in the diagnostic export, never in the scored build.

| Span in the unavailable report | Start → end or child boundaries |
| --- | --- |
| `initialJoin` | `view:78-80` requests load. `store:301-365` launches `folder.list`, `tag.list`, `promptType.list`, `prompt.search`, `prompt.counts` and waits for the join before normal publication. Measure each send/response as well as the join. Counts can fail softly. |
| `keywordDelay` | `components/LibraryToolbar.tsx:44` under `src/features/prompts/` → `store:108-116,421-428` sets/cancels a 200 ms timer → callback dispatches `refreshPrompts` at `367-397`. Configured delay is not actual elapsed time. |
| `tagList`, `tagCounts` | `sql:1362-1397` reads ID/tag rows, decodes, deduplicates and sorts. Independently `sql:756-824` counts rows, favorites and folders and groups `json_each(prompts.tags)`. Separate the tag grouping from the rest of counts. |
| `searchCount`, `searchPage` | `sql:1060-1166` builds predicates once, executes COUNT at `1116-1129`, then prepares and steps the ordered limited projection at `1131` onward. Include iteration, not only preparation. Time authorization and row presentation at `740-753` separately. |
| `projection`, `layoutAndPresent` | Store publication → `view:108-111`, `libraryItem.ts:52-79` → `components/PromptList.tsx:111` or `PromptGrid.tsx:83` under the same feature → React commit, style/layout, paint, compositor and first verified displayed frame. `view:113-115` resets scroll on mode change. |
| `favoriteRefresh` | `view:214,226` → `store:542-560`: update, page query (possibly last-page correction), best-effort `tag.list`, then `refreshCounts` at `475-494`. Mark first correct star/page and final count settlement separately. |

**Hypotheses to test:** a late aggregate may delay the first usable page even when search is ready; a timer may dominate quiet typing but not filters; repeated tag enumeration, count and page work may scale differently; projection or presentation may dominate a switch. None is a measured cause. A favorite **filter** is not a favorite **mutation**.

### Diagnostic replay, separate from scoring

1. Use the same machine and clean fixture copies as the qualified run. Assign a scenario ID, input ordinal and dataset digest. Record a process-start marker, the first visible page, a quiet committed narrow search, a quick second edit before the timer expires, a folder change, both switches and one star mutation. Repeat per size. Use an external OS input/display trace as in [capture](capture/); timestamp input, not the UIA readback. Do not tune the reference.
2. Use the **separate unscored diagnostic build** above. The Release profile strips symbols and uses LTO; a host CPU sample alone cannot identify JavaScript waits. Derive ordinals from the ordered User Timing marks, including send and settle at `src/runtime/index.ts:120-146`. Invalidate ambiguous joins. Collect task scheduling, React commit, layout, paint and compositing events with screenshots, network payload capture and heap snapshots disabled. A paint event is not proof of display.
3. On Windows record `QueryPerformanceCounter` ticks and frequency in the host around command entry, `read_conn` acquisition, each SQL interval, result mapping and return (`src-tauri/src/commands/prompt.rs:22-34,130-133`). Keep fixed event names, ordinals, counts and durations only. Never enable SQL text, argument dumps, bodies, keystrokes or bind-value tracing. Buffer in memory and export sanitized data after the run. Record the probe diff digest and diagnostic executable digest separately. If a compliant trace cannot be collected, leave the spans unavailable.
4. Match command name and ordinal in a single controlled interaction at a time. Calibrate the renderer monotonic clock against host QPC before and after the sequence using paired send/receive marks around `app_status`, bounding offset by the two endpoints and recording uncertainty. Join to input and displayed frame IDs on the same QPC timeline. Reject ambiguous overlaps, excessive clock uncertainty, missing endpoints or wrong pages. For each interval use `1000 × (endTick − startTick) / frequency` in ms. Report the slowest joined branch and residual scheduling gaps, not the sum of overlapping requests. Report per-size counts, timings, missing spans and hypotheses alongside the trace manifest. Never substitute this instrumented run for the unmodified comparator.

## Windows native candidates · #44

Tauri stays the default. These are unsigned qualification builds, not a release. No installer is executed by the build. The [two-format receipt](evidence/windows-x86_64-native-44.json) distinguishes bytes extracted from installers from an installed desktop. Run `python -B migration/native/reconcile.py --check-dev` before qualification; it rejects unreviewed dev changes. The [coverage overlay](reconciliation.json) reconciles all pinned rows without changing the comparator.

### Build and verify on x64 Windows

Use the MSVC x64 environment, Python 3.11+, 7-Zip 26.06, NSIS 3.13 and WiX 3.14.1.8722. The builder checks exact tool hashes under `%LOCALAPPDATA%\tauri\{NSIS-3.13,WixTools-3.14.1}` or `--tools`. Do not set RUSTUP_TOOLCHAIN. Use new absolute output directories outside the checkout. Keep the two stable input binaries from the same build. Do not reuse a patch build directory for the ordinary desktop.

1. On a separate, clean 4223c27 checkout follow the non-installed reference build above. With Node 24.24.0 and the locked Tauri CLI 2.12.6, stage that exact executable and helper in a disposable source copy. Set `build.beforeBundleCommand` to null via an external JSON override, not by editing the checkout. Run `npm run tauri -- bundle --ci --no-sign --no-binary-patching -t x86_64-pc-windows-msvc --bundles nsis,msi -c <override.json>`. Retain the corresponding skill. In the migration checkout run `python -B migration/native/package/windows/build.py <reference> --reference <release/bundle>`. This specifically checks the frozen #19 file digests. A different build must be reconciled separately; do not substitute it.
2. Run `just native-check` and `just native-windows <current>` with default target directories. For a shared target directory pass explicit `--desktop` and `--helper` paths to [build.py](package/windows/build.py) instead. That tool reads compiled Unicode NSIS registry operations and the MSI Property, File, Upgrade and CustomAction tables, then checks extracted files against the staged hashes. Reproducibility here means repeatable tools, options and verified payloads; PE timestamps and MSI ProductCode/PackageCode can vary. Use each run's own manifest. NSIS requires a local NTFS volume supporting transactions. The MSI keeps the original family, machine scope, same-version replacement, reinstall mode and per-user shortcut key path (WiX ICE61/40/57 warnings). Check shortcut cleanup from a second account separately.
3. Run `python -B migration/native/package/patch_pair.py <source>` with the locked offline cache, then `python -B migration/native/package/windows/build.py <next> --source <source> --desktop <source>/prompthub-native.exe --helper <source>/prompthub-helper.exe`. The patch increments only the external copy. Run `python -B migration/native/package/windows/roundtrip.py <reference> <current> <next> <frozen-invoke.py> <generated-25-root>`. The two fixtures use isolated overrides; this is not an installed discovery check.
4. From `native/` build `cargo build --locked --release --example package_replay`. On the trusted build machine run `target/release/examples/package_replay prepare <current> <next>`. It checks the paired receipts and signs both installers' exact digest, size, before/after triples, identity, target, channel and release in separate envelopes. The private key is ephemeral. Compile the example again with just its printed public hex as `PROMPTHUB_INSTALL_TEST_KEY`; clear the variable. Transfer the pinned verifier separately from the feed. Never include the example, key or test trust in the product. The normal desktop has no update authority. Run `package_replay check <nsis|msi> <next>/<format>.phs <installer>`. Repeat with the other target and with one byte changed in a copy. Both must refuse without execution. Keep the #42 [desktop update replay](update/README.md) separate from this full-installer gate.

### Windows icon checks (#52)

Use the pinned GPUI baseline from [#49](https://github.com/bahayonghang/PromptHub/issues/49),
not the Tauri comparator. Record each source commit, desktop and helper SHA-256,
installer digest where applicable, and monitor scale. Inspect the development
binary and repeat from a fresh `just native-standalone` export after checking
the reported archive commit and running `just native-ci` there:

```powershell
python -B -X utf8 -c "import sys; sys.path.insert(0, 'migration/native/package/windows'); import build; build.inspect_icons(build.Path('native/target/release/prompthub-native.exe'))"
```

The candidate package builder compares all six embedded images in the desktop
and both extracted payloads with the native artwork. It also checks both MSI
shortcut targets, their AppUserModelID and the cached shortcut icon. The NSIS
links use the target executable's default icon. These checks do not run a window.

For each real launch use a fresh disposable Windows profile at 100% and 150%.
Build `migration/native/window` with the .NET 10 Desktop SDK and external
`--artifacts-path`. On the lab image use the matching runtime and the resulting
`WindowSmoke.dll`. Start the approved desktop, then run
`dotnet $probe --disposable-icons $absoluteExe $approvedSha256` and bring its
main window to the foreground within 15 seconds. The probe reads that process's
visible window, not the hidden host or tray. It reports DPI and image dimensions
and hashes for `WM_GETICON` (small, large and small2) and class icons. A missing
per-window override can mean the class supplies the image. Probe success records
observations only: compare the effective images and inspect the actual Shell.

1. Check Explorer in small and large views. Launch directly and via `just dev`
   with synthetic data. Verify the title bar, Alt+Tab and a single branded
   taskbar group at startup, with empty, populated and invalid synthetic roots,
   after minimize/restore, tray Show and a full Quit/relaunch. Test tray actions
   independently. Do not clear icon caches or change existing pins.
2. Repeat for clean NSIS and MSI installations after the installed audit below.
   Check Start and desktop links individually. Inspect target and icon location
   in link properties and `System.AppUserModel.ID` via the Shell property store.
   Expect the audited `prompthub.exe`, the PromptHub artwork, and
   `com.prompthub.desktop`. Launch each link and verify the same running group
   without a duplicate. Do not use test overrides for installed discovery.
3. Keep paths local. Retain only sanitized identifiers, observed outcomes and
   cropped synthetic evidence. Record each unobserved surface as unverified.

### Installed rehearsal, once per format

Use fresh disposable accounts with no developer tools, no overrides and no valuable data. For each state below run the trusted [audit](package/windows/audit.py) from an unrelated directory using an external Python 3.11+ x64 test runner, not an app dependency. Keep the matching skill in its checkout-relative layout alongside the auditor. Use `python -I -S -B <audit.py> --disposable-account --format <format> --state <clean|reference|native|uninstalled> --install-dir <absolute>`. For installed states pin `--version`, `--exe-sha256` and `--helper-sha256` from the receipt, plus `--product-code` for MSI and `--launcher-sha256` for native. Reject conflicts; never delete another registration to get a pass.

* Audit clean, install reference, audit again. Launch the desktop, select a custom library, keep the tray owner alive and attempt the same-format upgrade. Require refusal with the original registration, hashes, PID, drafts and IPC intact. Fully quit and repeat the upgrade. Verify the same install location and data, and that a second launch activates rather than forks. Repeat separately with the default root and clean native install. Run all six skill operations outside the checkout online, hidden and offline. Use each release's own launcher; reject mismatches before writing.
* Complete the full inventory, user-input, reader and performance protocol on each installed candidate. Save revision, usage, settings, tags, attachment and encrypted-content checks. After full exit, run `package_replay apply-disposable <format> <phs> <installer> <absolute-install-dir>` from the disposable user's session. It refuses overrides and a busy owner, holds ownership during installation, checks all three files and starts the verified new desktop. Approve MSI elevation only in the test VM. Check same-root reads and helper identity; abort on reboot-required or uncertain outcomes. Never use a network-supplied verifier or key.
* Audit, fully exit, uninstall only application files, audit absence, and follow the archived **same-format** restoration below. Verify native writes after unlocking, edit with the old owner, fully exit and return to native. Do not select data deletion, change the pointer or restore a database. A missing archive, inaccessible file, duplicate product, stale registration or failed hash stops the handoff. Retain the last compatible pair. No platform switch without installed evidence and independent sign-off.

## macOS native candidates · #45

The default remains Tauri. Use macOS 15.5 (24F74), Xcode 16.4 (16F6), SDK 15.5, Python 3.14.7 and both Darwin targets for Rust 1.100.1 and 1.90.0 with the locked offline caches. Clear RUSTUP_TOOLCHAIN. The deployment target is 12.0. The local signature is ad hoc; no production signing, notarization or publication.

1. From the clean checkout run `just native-check` and `just native-macos <current>`. The [builder](package/macos/build.py) builds Intel and Apple Silicon separately, combines each executable, checks every Mach-O slice and release marker, then expands the zip and mounts the DMG read-only. Compare both receipts. Repeat with `python3 -B migration/native/package/macos/build.py <reference> --reference /absolute/PromptHub.app --reference-dmg /absolute/PromptHub.dmg` for the original universal pair built at 4223c27. Retain its own launcher. All output directories must be new, absolute and outside Git.
2. Use `python3 -B migration/native/package/patch_pair.py <source>`, then repeat the native build with `python3 -B migration/native/package/macos/build.py <next> --source <source>`. Follow the isolated verifier steps under Windows for **each architecture** using app and dmg instead of nsis and msi. The verifier and signature bind the executing architecture, not just the universal file. Keep outside the product. Prove wrong-target and changed bytes are refused without changing the working installation.
3. For each format on **real Intel and Apple Silicon** use a fresh disposable account without development tools or PromptHub overrides. Install exactly one PromptHub.app under Applications or the user's Applications. Preserve the entire bundle with ditto. With an external Python 3.11+ runner from outside the checkout use `python3 -ISB /absolute/build.py --installed <output>/manifest.json --package app --disposable-account` (repeat with dmg). Keep the trusted audit source, original config, icon and skill in their repository layout. Verify the read-only discovery result against the matching archived launcher, then actually run status, all six operations, hidden and offline, and mismatch-before-write checks. A payload match is not an execution test.
4. Repeat installed rehearsal above with a custom root, attachments, private prompts and post-switch edits. Use `package_replay apply-disposable <app|dmg> <phs> <package> /absolute/PromptHub.app` only after full exit. The verifier checks the installed triple and bundle identity, stages on the same volume, verifies signatures, exchanges whole bundles atomically, retains the old bundle under a hidden .prompthub-test-* directory and restarts. Require same-root owner readiness and re-audit. After full exit restore only the archived application, edit and return to native. Leave data in place.
5. Record Command shortcuts, IME, focus, status menu, Dock reopen, second launch, login and denied permissions, scaling, dark and contrast changes. Save separate Accessibility Inspector, VoiceOver and presented-frame results against a same-machine comparator for each installed row. Keep all rows unavailable until actual verification and sign-off.
## Linux native candidates · #46

Keep Tauri as the default. Use Debian 12 amd64 with Python 3.11+, dpkg-deb and dpkg-shlibdeps 1.21.22, squashfs-tools 4.5.1 and the locked Rust toolchains. Supply the [Type 2 x86_64 runtime](https://github.com/AppImage/type2-runtime/commit/fedfad51acc2860b2916a1eef32ba4a500ff31ef) offline (SHA-256 `617aa77314d57c8b8e4fae9c3f0b35af7b30d5529cb69e98f64f92510ed98a46`). The [builder](package/linux/build.py) uses the same binary pair for both formats. On the target install the dependencies in runtime-dependencies.txt, a working hardware Vulkan driver, wl-clipboard for Wayland, xclip for X11 and FUSE 3 for AppImage. Do not ship compiler or test tooling. The desktop checks the display and Vulkan before taking ownership. If unavailable, open the prior qualified program without changing its library.

1. Run `just native-check` and `just native-linux <current> <runtime>`. Use `python3 -B migration/native/package/patch_pair.py <source>` then `python3 -B migration/native/package/linux/build.py <next> --source <source> --runtime <runtime>`. Supply new absolute external paths. Prepare the isolated signed verifier as for Windows, using deb and appimage. Retain separate matched builds from 4223c27 and their archived launchers.
2. Use a fresh unprivileged disposable desktop account per test, no PromptHub overrides. Upgrade the actual prompt-hub deb, verify the dpkg owner and files in /usr/bin, then repeat separately with the executable AppImage on a local filesystem supporting user xattrs and atomic rename exchange. Open the real image, not an extracted tree. Require the user-only prompthub-appimage registration under XDG data home, including matching image-path, helper and launcher after full exit and FUSE unmount. Do not run from a temporary mount or modify an existing user's registration.
3. From an unrelated directory run `python3 -ISB /absolute/linux/audit.py --disposable-account --format deb --state native --mode online --manifest <current>/manifest.json --launcher <external>/invoke.py --wrong-launcher <other>/invoke.py --wrong-manifest <next>/manifest.json`. Keep build.py next to audit.py. Repeat while hidden and offline, with appimage plus `--image /absolute/PromptHub.AppImage`; add `--require-deb` to prove precedence, then move just the exited image aside and require `--stale` offline rejection. Restore the image and relaunch. For reference replace the current manifest with `--exe-sha256 <hash> --helper-sha256 <hash>` and use the archived launcher. For AppImage hash the entire image. Repeat all six operations separately, ensuring helper calls never activate the window and second launches do.
4. Verify wrong-target, corrupt update and busy-owner rejection before `package_replay apply-disposable <format> <phs> <package> <install>`. Use /usr/bin for deb (isolated operator authorizes pkexec dpkg) or the full installed image path for AppImage. The latter exchanges the exact image, retains its predecessor in a private sibling and refreshes registration on verified restart. Re-audit with the new launcher and swap the mismatch inputs. Rehearse archived same-format rollback and native return with new tags, attachments, history, settings and private writes under the selected custom root. Never restore a database.
5. Repeat per display protocol and package. Exercise local bindings, X11 global grabs (global unavailable on Wayland), IME, scale and portal preferences, tray loss, denied facilities and login. Record AT-SPI and separate Orca observations, complete the matched inventory, density and presented-frame protocol. No installed evidence is inferred from Windows or cross-compilation.
## Reversible retirement (#48)

**Development only.** No default changed. An issue closure, a source export or an
extracted package does not qualify an installation. Keep both desktops and
both sets of gates until the [archive and rollback](#archive-and-rollback)
procedure succeeds on every target. With the current index,
`python -ISB migration/native/rollback.py --archive <external> --all` must
refuse retirement. Do not replace the software while either host or helper
owns the library. Never roll data back to an older snapshot for a downgrade.

### Build without the fallback

From a clean integration checkout, use Git, just, Python 3.11+, Rust 1.90.0
with rustfmt and Clippy, and the toolchain in [native/rust-toolchain.toml](../../native/rust-toolchain.toml).
Remove global toolchain and target directory overrides. Use the platform SDK
and package tools listed above. A Rust registry or a verified offline mirror is
needed to fetch the locked sources. No Node, WebView, Tauri CLI, old build
tree or installed PromptHub is required for the native build.

1. Run `just native-standalone ../isolated-source`. The destination must not
   exist. The export uses **committed HEAD**, never ignored output, untracked
   files or the working copy. Only the exported workspace loses its Tauri
   member; the exporter rejects new, changed or legacy packages in the
   projected lock. Discard a failed export, not the checkout.
2. In that directory run `just native-ci`. This checks surviving guidance,
   launcher compatibility, core and helper, three Dashboard zones, graphs,
   lint, Rust and Python tests, and builds the locked Release pair. The
   [coverage map](reconciliation.json) also lists comparator gates that still
   run via `just legacy-ci` in the full checkout. Node 24 is only required there and
   for the optional skill tooling (`just test-skills-install`, `just skills-install`).
   The standalone snapshot is not a new Git checkout: the archived-launcher
   test needs local reference history; always run the actual external archive
   verifier separately.
3. `just native-debug` builds the debugger pair. Set
   `PROMPTHUB_TEST_APP_DATA_ROOT` to the same **new empty absolute directory**
   in both debug processes. `just native-run` starts a Release window on a fresh
   isolated library and prints its retained path. Use a disposable account:
   clipboard, notifications, shortcuts and login settings remain real OS effects.
4. Build with `just native-windows OUTPUT`, `just native-macos OUTPUT` or
   `just native-linux OUTPUT RUNTIME` on that OS. Use a new external output
   path. The Windows builder accepts `--tools` for an independent directory
   containing the pinned NSIS and WiX tools. No command installs or publishes
   automatically. Follow the platform installation and audit procedures above
   for each format in a disposable account. For **installed** discovery remove
   all test overrides and run the matching external skill from outside the
   checkout, including while hidden and after full exit. The Python launcher
   is optional for using the desktop; developers' build tools are not runtime
   requirements.

Before any future removal, validate installed update and recovery receipts,
retrieve the exact reference packages, helpers, launchers and instructions
from controlled external storage, and verify the entire archive again. Retain
that archive, this evidence index and the independent checker after retirement.
Do not infer an operator's signature from automated results.
## Archive and rollback

The release maintainer controls an access-restricted, offline, immutable archive outside Git. Retain references and compatible fallback sets through retirement and for the entire rollback support period. The [independent index](rollback.json) covers six distribution forms and eight OS/architecture slots. Only the two Windows sets have local staging receipts. They are **not** verified releases. See the [candidate rehearsal](evidence/rollback-native-47.json). Do not install, change defaults or retire the fallback based on development checks.

From a clean directory on the target machine, use a trusted copy of this migration directory and Python 3.11+ from outside the archive. Fetch by target ID through the custodian, not via a rebuild or CI job. Run `python -ISB /trusted/migration/native/rollback.py --archive /offline/candidate-id --target windows-x86_64-msi`. Substitute one exact slot from the index. For retirement require `--all` **instead** of `--target` and check the candidate SHA against the build being qualified. It is expected to refuse today. Only a development rehearsal of staged bytes may append `--development`. The verifier never runs the payload or changes data. Keep the retrieved volume read-only between verification and use.

Each target directory holds manifest.json, the package (NSIS is package/PromptHub.exe to avoid a name collision), original executable and helper, the compatible skills/prompthub tree, restore.txt and evidence/<id>.json. Use the [verifier's schema](rollback.py) and exact paths. The independent index pins the manifest and each artifact. Each evidence record identifies the candidate, reference commit, build, package and extracted component digests. Promotion requires a real installed record, clean retrieval by the operator and approval, a matching installed build ID and a separate installed summary with its own manifest pin and the same retrieval record. Never fill these fields from extracted-only tests. After any payload change bind a new candidate and requalify affected targets; do not reuse a predecessor's approval.

1. For each OS/architecture/format independently, archive the original package, desktop, helper, matching skill tree with launcher, restore instructions, sanitized traces and operator record. Capture both macOS architectures even when sharing one universal package. Keep X11 and Wayland results distinct. Add targets for any additional shipped architecture. Do not store libraries, personal data, production keys or credentials in these records.
2. Create a versioned manifest with a non-personal immutable retrieval ID, source commit, toolchain, OS/build, architecture, package, build IDs, app/helper versions, protocol, compatibility and capability requirements, individual artifact IDs, byte lengths and SHA-256s, evidence IDs and exact restore steps. Hash the manifest bytes separately. Record the archive locator, manifest ID and SHA-256 in the matching index entries; link the verified launcher and retrieval result to the same set. An expiring CI URL or reproducible rebuild is not retrieval.
3. In a clean environment retrieve by that ID via the release custodian. Check the manifest digest against the independently tracked index, then check **each** file's length and SHA-256 before opening or installing it (`Get-FileHash -Algorithm SHA256`, `shasum -a 256` or `sha256sum`). Reject unavailable, modified, wrong-target or mismatched pairs. Record the actual platform, build, artifact and evidence IDs, operator role, retrieval result and sign-off. No fabricated locator or approval may fill missing fields.
4. For a qualified run append a sanitized summary under `evidence/<exeSha256>/<os>-<architecture>-<package>.json` and link it from the index without rewriting the failed attempt. Bind each check ID and outcome to the exact binary, environment (including graphics, display, scale, IME and tools), fixture seed, generator command and logical digest. Include method, units, case, size, validity, sample count, p95, immutable raw-set ID and digest. Keep reader observations and human approval distinct from automation. A missing measurement, archive or approval blocks the gate.
5. Rehearse on synthetic default and custom roots. Write records, revisions, tags through the helper, usage, media, private content and settings with the candidate. Fully exit including tray; stop helper activity and verify the owner and IPC endpoint have released the root. Restore **only** the verified program/helper pair for the same format. Explicitly select its compatible launcher without replacing a user-installed skill. Reopen the same root, verify schema and writes (unlock first for private data), exercise all six actions, edit with the old build, exit fully, and verify the return to native. Never restore a library snapshot to undo software changes.
6. Busy owner: stop switching and request orderly exit. Bad pointer or uncertain compatibility: preserve data and diagnostics; do not initialize another root. Missing archive, digest mismatch or launcher mismatch: stop before mutation and request the verified matching set. Unknown write outcome: inspect current state before authorizing any further write. Keep the last qualified product available on failure.

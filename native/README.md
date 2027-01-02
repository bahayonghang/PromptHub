# Desktop verification and packaging

Run commands from the repository root. [Build and startup](../README.en.md) describe the everyday workflow. Use fresh, synthetic data for verification. Never point tests at a personal profile. A build, an isolated test and an installed result are different kinds of evidence. The [archived records](../docs/history/evidence/index.json) describe specific past revisions, not current platform acceptance.

## Isolated checks

Run `just ci` for the workspace and regression checks. To exercise ownership and helper routing separately, run `python -B -X utf8 native/tests/desktop_pair.py`. It uses disposable roots, the Rust startup probes and the actual helper. It checks activation, online and offline operations and interrupted ownership; it does not verify window focus or installed discovery.

Use the [Windows development replay](#windows-development-replay-68) below for interactive checks. For synthetic test launches, set `PROMPTHUB_TEST_APP_DATA_ROOT` to a fresh absolute directory for both processes. Never use `just dev` for these checks. Keep the installed application identity and the real data directory out of fixtures.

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

Use `just test` to exercise a deleted Prompt, missing history, failed
read and retry, a delayed result after switching Prompts, stale authorization,
an intervening write and a failed restore. Verify a private revision of a
public Prompt is also inaccessible after lock.

### Private Prompts in the Release window (#29)

On a new disposable root, create a public control with the matching helper.
In Settings → Security set a throwaway master password. Save a new private
Prompt with distinct markers in its title and body. Check the public and
private searches in the library and helper after each lock transition.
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

### Search and paging

Use fresh [GPUI fixtures](fixtures/README.md). Compare the first page and totals for all prompts, Favorites and each search term to the generated marker.

For each final action, read the visible range and the ordered `prompt-row-PH…` IDs from Windows UI Automation. Starting at offset zero, move down through overlapping viewports until the last row of the page appears. Keep the exact order, including overlap. While a filter, sort, page, keyword or Refresh read is pending, the previous rows (or empty or failure notice), toolbar, pager and rail counts stay mounted and inert until the replacement commits in one step; treat `busy` on `search-refresh` or `search-results` (and the loading text shown after 200 ms) as a transient loading state, never as an empty result or a finished page. Do not export input text, titles, bodies, paths or raw trees.

Change scope on page two, remove each filter from the fixed scope line above the sort toolbar, clear a query before dispatch and retry a failed read. Verify that no Filters block appears in the expanded rail or compact filter panel, that folder and tag bounds stay fixed while adding, combining and removing filters (scrolled and unscrolled), that long scope items truncate with tooltips and scroll sideways while keeping the total and `Clear filters` fixed at the end, and that moving keyboard focus scrolls an offscreen item into view. While a read is pending, the scope changes immediately and the total is omitted; IME preedit never appears as a keyword. When filters or a keyword match nothing or a read fails, the scope line, sort choices, Multi-select and List/Grid stay mounted. Verify exactly one `search-reset` is mounted at a time (in the scope line when results exist and something can be cleared, otherwise in the empty message, never in the pager), and that a scope-change clearing notice appears inside reserved space in the Multi-select bar without shifting the toolbar or list. The editable search and correct page must survive a missing sidebar count. When all results fit on one page, both `page-previous` and `page-next` are hidden while `search-results` stays visible; with multiple pages both buttons appear with the inapplicable direction disabled.

In both normal light/dark and monochrome contrast modes, check the unified Library selected style (fill plus 3-unit leading bar in vertical lists or 2-unit bottom bar in horizontal groups, normal ink and weight, no underline on folders or tags, sort arrow retained), neutral hover fill distinct from selection/rail/sheet (or 1-unit `edge()` hover border in monochrome), Multi-select without a resting fill, and dashed outlines on disabled icon buttons only in high contrast or monochrome reading mode.

### Multi-page selection (#71)

On a fresh interactive 10,000-item library, use Created descending and check
PH00001 and PH00002. Go to page two and choose Select this page twice.
Expect 52 checked, 2 off-page. Uncheck PH00051: expect 51 and 2. Open Move,
Add tags and Delete separately, compare both counts and cancel. Reverse the
sort and switch List/Grid. At the oldest end all 51 are off-page.
Refresh: neither the set nor its original versions may change. Use a fresh
run for each mutation. With no private markers among the selected IDs, apply
one tag and verify only PH00001, PH00002 and PH00052–PH00100 gained it. For
a locked marker at PH00061 or a concurrently revised member, require an
actionable rejection and no partial changes. Compare revisions before and
after, not just the count.

Start each scope trial with checks. Retain them on a no-op (including
clicking Prompt library in the Library with no rail filter active), IME
preedit or cancel, a sort change and a page change. Commit a different query,
change folder, tag or Favorites (plain click or Ctrl/Cmd-click), remove a
filter, or click Prompt library in the Library while a rail filter is active:
clear checks with a visible announcement before a new batch can use stale
results. Keep the mode on. Try selecting during loading and
after an empty result. Invoke Favorites from outside Library twice, checking
an item in between: only the first change of scope clears the selection.
Clear all and re-enter the mode. After lock and immediate unlock, no old
confirmation, checked ID or delayed result may regain authority.

With a nonempty search and off-page checks, select part of the keyword.
Begin replacing it with a CJK IME, change the preedit twice and cancel.
Verify the same committed scope, checks and versions. Repeat and commit
a different predicate. Require one clearing notice and no action against
the old results while the new page loads.

### Library layout and favorites (#25)

Replay `list-grid` and `grid-list` separately on fresh copies of both populated samples.
At each step check the presented `prompt-list` or `prompt-grid`, its first
visible ID and the range before walking the rest of that page. Collect row or
card IDs in reading order from overlapping viewports. Return to the original
anchor before the next action. Validate the recorded layout, anchor, order
and counts against the ordered IDs in the fixture.
These walks establish correctness only. They are not timing samples.

For the native Grid, record expected and observed IDs in each complete
horizontal band. Use the ordered fixture page and an independently specified
column count. With the default rail, density and text size, expect three
columns at 1200×800 and two at 800×600. Exercise one column with enlarged
text and four in a wide window. Check title and preview bounds, count, and
both footer actions inside each card. A short final band must match
the remaining page IDs. Verify a missing neighbor or clipped Copy fails
the observation. Keep these checks separate from sealed timing runs.

Repeat away from the first page with filters and a selection. Toggle a favorite
by pointer and from the keyboard without opening an editor or Info. Check the sidebar
count, membership and surviving selection, including removal of the only item
on the last Favorites page. Never change a sealed timing fixture.

### Native workbench checks (#23, #26, #27, #32, #33, #39, #40, #41)

Use the Release pair from `just build`.
Start with an isolated interactive sample of 25. In the library, Tab to a row, press
End, then move back to a locked title. Check spoken text separately from UIA
selection and visible focus. In List and Grid, test assistive focus and
selection, Tab, arrows, Space and Shift+Enter: no editor and no batch.
Invoke the accessible default action separately, not a zero-click press.
Click a title or summary once, double-click and press Enter in separate
trials. Each opens Content exactly once, or public read-only Info and unlock
guidance when locked. Check the matching ID, title-first accessible name,
lock, disabled Copy and absence of a pencil or Info button. Escape returns
to the invoker or a surviving neighbor. Exercise Home, Down and Enter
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

Check Multi-select beside List/Grid, separate from Select this page. Start
empty. Check the leading List and upper-right Grid marks do not cover text,
pin or lock. Capture checked synthetic IDs after a body click, check click,
same-body double-click, quick clicks on two IDs and single or held Enter
and Space. Toggle once per gesture, never opening a prompt. Exit and
re-enter with no checks. Check that Favorite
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
from native.fixtures import gpui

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
            db.executemany("INSERT INTO folders(id,name,parent_id,created_at,sort_order) VALUES (?,?,?,?,?)",
                           [(str(i), f"Workflow 長い研究用フォルダ and long folder {i}", None, gpui.SEED, i)
                            for i in range(1, 15)]
                           + [("15", "Nested 長いサブフォルダ and child folder", "1", gpui.SEED, 15)])
            db.execute("""UPDATE prompts SET title=id||' · Library 任务 歴史 and reference steps',
                description=CASE WHEN rowid%4=0 THEN NULL ELSE
                'Compare this entry across sessions and check the result. A second sentence completes the example.' END,
                folder_id='1'""")
            db.executemany(
                "UPDATE prompts SET tags=? WHERE id=?",
                [
                    (json.dumps(["guide", "Test"] + [
                        name for name, keep in (
                            ("alpha", i % 2 == 0), ("beta", i % 3 == 0),
                            ("draft", i % 4 == 0), ("review", i % 5 == 0),
                            ("ops", i % 7 == 0), ("notes", i % 8 == 0),
                            ("solo-a", i == 1), ("solo-b", i == 2),
                        ) if keep
                    ]), f"PH{i:05}")
                    for i in range(1, size + 1)
                ],
            )
            db.execute("""UPDATE prompts SET title='Matching prompt', user_prompt='Synthetic '||id
                          WHERE id IN ('PH00002','PH00003')""")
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

The interactive fixture assigns ten tags (`guide`, `Test`, `alpha`, `beta`,
`draft`, `review`, `ops`, `notes`, `solo-a`, `solo-b`), keeping `solo-a`
(`PH00001`) and `solo-b` (`PH00002`) disjoint behind `More (+2)`. It also
places folder `15` (`Nested 長いサブフォルダ and child folder`, count `0`)
under folder `1` without changing folder `1`'s prompt count. Expected
totals without a keyword:

- `size = 25`: `All prompts` / folder `1` / `guide` / `Test` = 25,
  `Favorites` / `review` = 5, `alpha` = 12, `beta` = 8, `draft` = 6,
  `ops` = 3, `notes` = 3, `solo-a` = 1, `solo-b` = 1; combined `alpha` +
  `beta` = 4, `Favorites` + `alpha` = 2, `solo-a` + `solo-b` = 0.
- `size = 10000`: `All prompts` / folder `1` / `guide` / `Test` = 10000,
  `Favorites` / `review` = 2000, `alpha` = 5000, `beta` = 3333,
  `draft` = 2500, `ops` = 1428, `notes` = 1250, `solo-a` = 1, `solo-b` = 1;
  combined `alpha` + `beta` = 1666, `Favorites` + `alpha` = 1000,
  `Favorites` + `alpha` + `beta` = 333, `solo-a` + `solo-b` = 0.

Record the closed database digest. Privately retain the exact new root.
Launch the staged desktop directly with no arguments. Remove inherited
`PROMPTHUB_*` variables from its child environment and set
only `PROMPTHUB_TEST_APP_DATA_ROOT` to that absolute root. For the restart
check, Quit completely and launch the same pair and root again. Never use
`just dev`. These synthetic lock markers exercise disclosure only.
For an actual lock/unlock race use a separate library with a throwaway
password and an encrypted private prompt as in [#29](#private-prompts-in-the-release-window-29).

**Foreground sequence.**

1. At size 0 check first use. At 25 check a missing search term, then clear
   the search. Reset the divider to 232 and start at offset zero with
   default text and density. Expect PH00001 through PH00025 in order by
   Updated descending. PH00002 and PH00003 deliberately share a title.
   Compare ordered IDs, including the last one-card band at three columns.
   Require every complete cell's reading block, count and two distinct
   actions to fit as in [#43](#reading-and-focus-replay-43). Click PH00002
   and PH00003 separately in each layout. Their titles match: compare the
   opened body privately with the fixture, and verify a disposable save
   changes exactly the intended ID and revision. Record only IDs and deltas.
2. Record the actual window DPI and client, navigation, content and results
   bounds from the window and accessibility tree. Convert physical to
   logical coordinates with the observed DPI. Resize 1200×800 → 800×600 →
   761 → 760 → 759 → 720 at 600 high and back. Check at least 10 and 6
   whole List rows at the first two sizes. Expect Grid to fit 3, 2, 1, 2,
   2 and 2 columns respectively, then 4 at 1500×800. Focus PH00006 in
   Grid at 1200×800 and shrink to 800×600. Keep its Copy target and the
   whole card visible. Repeat after scrolling past the selection and verify
   the viewport stays with the new reading position.
3. In Library, Dashboard and Settings, press the 12-unit divider band, drag
   to 184 and to client width minus 481, then release. Verify 480 usable
   units beyond the one-unit rule at maximum. Check resize cursor, grip,
   hover, keyboard focus and adjacent clicks. Try Escape, interrupted capture
   and a scale change mid-drag: no saved change. Left/Right step by 8;
   Home and double-click reset to 232. Save a wide choice, visit all three
   areas, cross 761/760/759 both ways and restart. Expect the same saved
   choice after temporary clamps and the 56-unit icon rail. Keep the visible
   prompt, focused action, active field, draft and independent scroll anchors.
   Check mixed CJK/Latin labels and short numeric units, long names, grouping,
   keyboard tooltips and pinned actions at default and 200% text. Compare
   resolved faces (including Segoe UI and Microsoft YaHei UI where available)
   with installed faces, the requested stack and an explicit personal order.
   Report actual glyph alignment separately from font availability.
4. At size 10000 set `later_page=True`. Filter by folder 1, sort by Created
   descending and move to page two (PH00051–PH00100). Focus PH00051 by
   keyboard, scroll beyond it, resize, switch List and Grid and navigate back.
   Use PH00058–PH00061 for the [batch and direct editing trials](#native-workbench-checks-23-26-27-32-33-39-40-41).
   Require exactly one result per eligible activation in both views.
   Check read-only Info and the disabled Copy slot on PH00061, including
   accessible names, shortcuts and unchanged usage. After save or delete
   verify the surviving ID, focus and viewport or a valid empty destination.
5. At size 25 with `ask=True` and `variables=True`, cancel variable entry on
   PH00002. Follow [#67](#blocking-panels-67) through a dirty draft, unsaved
   decision and native Close. For the [#64 optical comparison](#editor-material-64)
   use separate light and dark roots with two recorded nonzero `edge` lengths
   that place the edge inside the same clear strip. Compare sharp, frosted,
   offline tint-only and solid controls. Check single and stacked panels,
   sharp wells and exterior, and the first click after dismissal.

6. Follow [Commands](#commands-34-77) on a separate interactive library.
   Compare the Library and Dashboard links with Ctrl+K and the Settings tab.
   Check return from a result, Escape, explicit Back and a shortcut conflict.
   Run the fixed single and burst trips only on the standard diagnostic roots.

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
Leave missing core checks unverified.

### Back, Refresh and explicit exit (#78, #79)

Inspect startup, Library, Dashboard and Settings. No header offers Quit.
During startup or a failed library claim, verify the status announcement,
usable OS Close and no focus on an absent action. Check the native caption,
system menu, minimize, maximize, drag, Snap and resize independently.

On a later filtered page, scroll, focus a prompt and select across pages.
Use Refresh beside search twice and change the query during a pending read.
Only the current query may win. Compare loading with a failed read, retry
and an empty result. With unchanged scope verify order, page, off-page
count and original checked revisions. Leave for Dashboard and Settings.
Use Back before the title, not a fixed screen position. Compare the filter,
viewport and focused ID after returning. Check both controls in all seven
languages at wide and constrained widths, including enlarged text, tooltip,
resting border, hover, press, busy state, Tab order and keyboard focus.

Search Settings for Quit PromptHub. It must focus the last action in Window
behavior without exiting. With minimize-on-close and no tray, compare OS
Close (minimize) with explicit Quit (exit). Repeat with pending maintenance,
a failed save and a dirty editor before tray Exit. Check that work drains
and cancel restores the draft. Do not change the close preference to quit.

### Windows workbench material (#74, #79)

Use preconfigured, isolated Windows 11 22621+ sessions with effects on and
off. Do not change personal OS settings. Note build, composition, DPI, theme,
activation, restrictions and Appearance's reported material separately from
what is visible. Keep the active client stationary. Test light and dark
Native Glass in List, Grid and each Settings destination, including empty and
loading states. Repeat with opaque output and check other palettes unchanged.

Place a synthetic window behind the client with broad dark and bright blocks
and fine alternating stripes. Move only its edge between two known positions
inside each unobstructed sample strip. Fix strip coordinates relative to the
client, away from text, controls, shadows and pane edges. Sample the rail,
reading area and clear card interior separately. Use the known synthetic
pattern for the sharp reference and composite the same tint over it offline.
Take repeated client-only observations at each position, including an opaque
control. Do not capture the desktop or retain pixels. Record repeat variation,
mean color change, edge midpoint and 10–90% luminance transition width. The
transition must follow the shift and broaden beyond repeat noise against
both sharp and tint-only references. The solid control must not follow it.
An edge visible only around the pane, or a successful API call, is not a pass.

Measure actual foreground/background contrast on both sides and over stripes:
4.5:1 for normal and muted text, 3:1 for large text and meaningful marks.
Check hover, press, selected text, checks, keyboard focus, sharp icons, opaque
inputs and menus, and the separate topmost dialog filter. Record these apart
from software palette calculations. Deactivate, then reactivate with and
without a remaining restriction. Require immediate opaque output while blocked
and restoration only when eligible. Verify caption drag, Snap, resize, taskbar
and close behavior. Mark unavailable scenes unverified.

Raised Acrylic tints (#87) use 65% on the rail and 85% on the reading surface
in both light and dark (previously 36% / 58% light and 38% / 60% dark).
Foreground synthetic-backdrop measurement against the old tints as reference
remains pending in #88.

### Functional icons and offline notices (#72)

Use the staged development pair offline, without a checkout or sidecar
notices beside the executables. In General & System, open version information
and reach the Kubai licenses with the keyboard. Read through the end,
compare with the pinned MIT license and applicable third-party notices,
then return by keyboard. Repeat after changing language. Do not launch an
update check or a browser. Verify independently of OS or tray branding.

At expanded and icon-only rail widths inspect navigation, toolbar, List,
Grid, Dashboard, editor, Playground, Settings and dialogs. Compare light,
dark and solid high contrast, long translations and enlarged text. Check
Line alignment, unclipped status marks, 36-unit action hit areas including
their edges, localized names, tooltips, Tab stops and focus return. Check
sort direction, lock and pin, selected and unselected checks, Favorite and
Copy success/failure. Hover, hold, release and idle with normal and reduced
motion: control feedback may change, but the glyph must not animate.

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
[renderer source and license](vendor/README.md).

### Blocking panels (#67)

Use a fresh synthetic profile with **When closing the window** set to **Ask**.
Open a dirty editor and select part of a field. Outside composition press
Ctrl+K. Leave the unsaved decision open and request native Close. Tab and
Shift+Tab must wrap inside that close decision. Cancel to reveal the same
unsaved decision, then keep editing. Check the original draft, caret,
selection and focus. Commands must not open. Test a queued release on a
covered action, then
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

Create a public prompt with a Unicode title and body in two nested folders,
attach a PNG and export a portable bundle. In a second empty disposable
library, open Settings → Data & Backups. Cancel the file picker, then choose
the bundle. Expect one addition, one revision, two folders and one image.
Verify that preview and dismissal leave the library and backups unchanged.
Import once and export again. Open that second export in another fresh
library and compare folder edges, text, revision and the exact PNG.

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
enter or record a real key. Run `just test` for redirects (including
return to the original origin), split events, cancellation ID reuse, private
commit during lock and key rotation. `just test` also drives the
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

### Commands (#34, #77)

From Library and Dashboard use the rail link. In Settings use the Commands
tab. Repeat with Ctrl+K (Command+K on macOS) from all three areas. Confirm
one selected destination, a focused prompt lookup and an interactive divider,
not a dialog. Repeat Ctrl+K: keep the query and refocus without adding a
return step. Ctrl+F must enter the separate settings search. Find a shortcut
setting and check that focus moves to its binding control, not prompt lookup.

Start with Favorites active. Find a prompt outside that filter and open it.
Close the editor to the same query, focused result or surviving neighbor and
scroll position. A locked hit shows public Info only. Lock and immediately
unlock while suggestions are pending. Old results must not reappear. Try
empty, short, failed and unmatched queries. New opens creation in Library;
Favorites sets that scope even when invoked twice. Choose Toggle view while
suggestions load and after they appear. Both change the Library layout, never
open a result in the old position. Toggle theme keeps the page and query;
check visible feedback for an isolated write failure.

Rename a result so it no longer matches. Save, return and try Enter and
pointer activation before the refreshed results arrive. Neither may reopen
the old prompt or activate another command in its place. Check focus on the
surviving neighbor after the read. Repeat with a failed read.

With five hits, repeat eight Down and eight Up movements five times. Check the
selected accessible option after each movement. Compose CJK text and cancel,
then commit without triggering a shortcut. Try the same during binding edits.
Escape during a divider drag cancels that drag only. Unwind active input,
then return to the previous page and focus. Back always returns to Library.

From a dirty editor, try Ctrl+K, Keep editing, Discard, successful Save,
edits during a save and an isolated write failure. Only explicit discard or
a completed save of the current draft may continue once. A canceled or failed
jump must leave the draft visible and must not replay on later close. Check
the [stacked decision](#blocking-panels-67) separately.

In a fresh empty library, test New with Ctrl+N before focusing anything, then
close and press Ctrl+F. Type into search and use Ctrl+N again. Neither path
requires a selected row. On macOS substitute Command for Ctrl.

### Prompt context menus, Trash, Undo toast, and Duplicate (#91–#95)

In Active Library List and Grid views, right-click, Shift+F10, and the Menu/Apps
key on a prompt row or card open the opaque, viewport-clamped context menu.
Verify keyboard navigation skips disabled items, Escape and outside clicks
restore focus, and scroll, layout change, pane resize, deactivation, or
lock/unlock dismiss the menu. Verify locked private prompts keep only
`View info` enabled. Test `Duplicate…` with whitespace rejection, an in-view
duplicate (auto-selected and focused), and an out-of-view duplicate hidden by
paging or a keyword (notice offers `Open` while keeping query, page, and focus
intact). Test single `Move to Trash` from the context menu and editor: confirm
immediate soft-delete, polite Undo toast restoration, and suppression of any
stale toast after lock/unlock.

In Active Multi-select, check one on-page and one off-page prompt. Verify a
context menu on an **unchecked** prompt runs independent single-target
`Move to folder…` or `Add tags…` without altering the reviewed count across
confirm, success, or cancel (and keeps only `View info` enabled when locked).
Verify a context menu on a **checked** prompt (including a checked locked
private prompt) opens the count-labeled batch menu (`Move {count} prompts to
folder…`, `Add tags to {count} prompts…`, `Move {count} prompts to Trash`);
if any checked on-page or off-page member is locked private, submission must
fail atomically with unlock guidance and drop no checked ID.

Open **Trash** from the sidebar in both List and Grid. Verify non-FTS
substring search matches titles, unlocked descriptions, and tags without
probing locked descriptions. Verify `Empty Trash` tracks the global Trash
count and refuses atomically while any private prompt is trashed and locked.
Verify single Trash context menus (`View details`, `Restore`,
`Permanent Delete`) keep only `View details` enabled when locked, and that
`Permanent Delete` opens an `AlertDialog` defaulting focus to Cancel. In Trash
Multi-select, check items across pages (including a locked private member):
verify **checked** prompts open `Restore {count} prompts` and
`Permanently delete {count} prompts` with atomic `UNAUTHORIZED` unlock
guidance when locked, while **unchecked** prompts open the single Trash menu
without altering checked IDs.

### Classification badges, Library Filter Bar, and redesigned Prompt Editor (#96–#104)

**Evidence boundary.** Automated mounted tests (`filter_bar`, `browsing::badges`,
`classification`, `authoring::redesign`, `authoring::classification_e2e`) and
`just ci` exercise Schema v10 persistence, FTS, contrast math, accessibility
roles/states, focus restoration, IME guards, and cross-surface updates on
disposable roots only. Live Windows 11 system backdrop (`Acrylic` / `Mica` /
`Mica Alt`), panel-local D3D11 blur, and presented-frame visual checks for
Classification Badges, Library Filter Bar popovers, and the redesigned Prompt
Editor remain explicitly **`unverified`** until manually replayed in the
foreground on Windows and recorded in a private replay log outside Git.

Stage a clean Release pair from `just ci` on a fresh disposable synthetic root
(`PROMPTHUB_TEST_APP_DATA_ROOT`, never `just dev`) containing prompts with
mixed Target Agents, Target Models, unassigned items, case-distinct tags
(for example `Review` and `review`), and one encrypted locked private prompt
with public Agents/Models:

1. **Classification Badges across themes and surfaces.** Inspect List and Grid
   views at `1200×800` and `800×600` (100% and 150% DPI) across Native Glass
   (`Acrylic`, `Mica`, `Mica Alt`, `Solid`), non-Native-Glass families
   (`PromptHub`, `Claude`, `Catppuccin`), light/dark, and high-contrast /
   monochrome reading mode. Confirm Target Agent and Target Model badges remain
   visibly distinct (dual tints + static Kubai `Agent`/`Model` icons in normal
   modes; 1-unit `edge()` borders + icons with no fills in high contrast and
   monochrome), `+N` overflow exposes the full summary tooltip, List reflows
   badges cleanly at narrow widths while preserving `>= 10` complete rows at
   `1200×800` and `>= 6` at `800×600`, and Grid cards never clip descriptions
   or footer actions. Open a locked private prompt (`View info`) and a trashed
   prompt (`Trash` → `View details`) and verify full public Classification
   Badges render cleanly with private text redacted.
2. **Library Filter Bar popovers and single/batch assignment.** Open the
   compact opaque `Agent` and `Model` triggers in `library-scope` (verify both
   hide in Trash). Confirm popovers stay viewport-clamped, list only
   library-used values with right-aligned tabular counts plus a top mutually
   exclusive `Unassigned` option, and respect IME composition in the instant
   search box. Toggle multiple values within one dimension (OR) and combine
   with the other dimension, Favorites, folder, or tag clicks (plain and
   Ctrl/Cmd-click) to verify orthogonal retention, individual removable scope
   chips, and `Prompt library` combined clear vs no-op. Apply
   `Set Agents / Models…` from a single Prompt Context Menu (normal mode and on
   an unchecked Multi-select item) and from the checked Multi-select context
   menu and batch toolbar (`Set Agents / Models for {count} prompts…`),
   confirming List/Grid badges and Filter Bar counts update visibly and focus
   recovers safely without focusing a recycled row.
3. **Redesigned Prompt Editor foreground replay.** Open an unlocked prompt in
   normal mode at `1200×800` and `720×600` (plus `1440×1000` to observe the
   `1120×860` cap). Verify panel-local D3D11 blur over the workbench (or solid
   fallback where ineligible) with sharp opaque input/reading wells and zero
   dead empty space beneath `editor-body`. Check the uncluttered header
   (`editor-title`, tabular `vN` · uses, disabled Private switch tooltip/hint
   when locked, Lock button when unlocked) and left-aligned Native Glass rail
   (`Authoring` / `Organization` groups, 3-unit leading marker, static Kubai
   icons, pinned `Duplicate` and `Move to Trash` footer, zero active
   underlines). Exercise inline `+ Agent`, `+ Model`, and `+ Tag` pickers on
   Content and verify live two-way sync with `Metadata` (case-insensitive
   Agent/Model deduplication vs exact case-sensitive `Review`/`review` tags,
   no-op save leaving revision count unchanged, and `Escape` closing an open
   inline picker before dismissing the editor). Verify collapsible empty System
   Prompt, `Tab`/`Shift+Tab` out of flex `editor-body`, segmented `Text | Chat`
   and Chat message cards, auxiliary tab parity across all seven remaining
   tabs, and `History` set-aware added/removed Agent/Model diffs and rollback.
   Record any unexecuted visual, backdrop, or D3D11 blur step explicitly as
   `unverified`.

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
   `prompt-reading-<id>`, `prompt-count-<id>`, Favorite and Copy bounds
   to be nonempty, contained and pairwise disjoint. The `prompt-row-<id>`
   body includes the reading block and excludes both actions. Reject
   a clipped Copy target even when the title fits. Exclude mounted overscan.
   Check title baselines, empty visible text on zero usage with non-empty
   `prompt-count-<id>` (`Uses: 0`), hidden default `Text` on blank
   descriptions with `prompt-reading-<id>` keeping the type, reactive custom
   type resolution in both layouts (including fallback before the catalog is
   ready or on failure), and aligned List edges (`253` left, `1180` right at
   default 1200×800), then repeat at 100/125/150/200%, both light and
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
   Multi-select and switching layouts keep toolbar targets under the pointer.
   Leave Multi-select. Focus a mixed-script row by keyboard. Change to Grid,
   navigate to an adjacent item,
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
Run `just ci` for local midnight, daylight saving transitions and concurrent copies.

### Settings grouping and search (#75, #79)

Start at 1600×900 logical units, default scale and a 232-unit rail.
Open Settings. Check the rail in keyboard order: General & System,
Appearance, Security, Data & Backups, Commands. Visit each and compare
the selected tab with its title. Return to General & System and check two
columns of complete groups. Tab through language and Auto-save, startup and window
behavior, system tools and file locations, version information and updates.
Confirm that merely opening Settings does not register at login, send a
notification, clear a cache or check for an update. Read the offline notices.

At fixed client width, drag the divider past the stacking point and back
with a field focused. Repeat with an uncommitted IME draft, a pending save
and a visible receipt. Record the same field, caret, text, scroll position,
single write and feedback. Compare 800×600, 200% text, a long translation and
both themes; no clipped controls, horizontal page scroll or second page fill.
Open a cache confirmation without applying it. Attempt to drag behind it,
resize the window, check the target and focus, then cancel.

Check all seven catalogs. Search by label, description and nested option.
Change theme, window mode and access, then repeat; no stale hits, stored
values, passwords or status text. Leave a system result before its report
arrives and check focus stays put. In Security check setup, unlock, lock
and password change on a separate disposable library.

In Settings, press Ctrl+F and search for **Dark variant** with Native Glass
active. Select the result. It should explain the Catppuccin requirement
without switching themes. Search for **Auto-save** and press Enter. Check
that focus moves to the switch without toggling it. Save both off and on.
For each state check its own **Saved** receipt, navigate to another setting
and verify the saved value after a full restart.
A failed write should identify the setting and offer an explicit retry.

In Appearance, window zoom and increased contrast do not change Windows or
the saved font size. Change the language, theme and font order, quit and
reopen the same disposable library to compare saved
choices. Launch preference storage is not OS registration.

### Data & Backups (#76, #79)

Use a new disposable library and controlled test transports only. Check the
portable bundle, ZIP, connection, backup and directory groups at 1600×900
and 800×600. Try long synthetic paths and a denied destination. Drag between
layouts and switch theme: keep drafts, scroll, errors and in-flight feedback
inside their own groups, with the reading tint visible.

Search for an inactive provider field, restore and directory preview. Check
the real focus target or the missing prerequisite. No picker, provider
switch, unlock, connection or write may start. Compare WebDAV and S3 fields;
locked credentials stay masked and unavailable. Inspect a scoped ZIP apart
from a backup. Use the portable import replay above for conflict handling.

While backup details are loading, move focus to the WebDAV endpoint.
A late search result must not reclaim focus. Start composing text in a
provider field and press Ctrl+K and Ctrl+F. Neither should navigate.
End composition. Open Commands and escape back to the same field, without
testing a connection or saving a credential.

Create a disposable backup and refresh its list. Inspect restore and delete
separately; cancel each. Distinguish scan and recovery from migration,
switch and overwrite. Cancel the directory preview. With delayed preview
results, check both completion orders against the mounted race cases: one
target and focus owner only. Escape, leave or lock and unlock before a late
completion. Verify no stale prompt, changed target or write. Compare the
original library and backup inventory. Record any ordering that could not
be exercised. For a separate, explicitly confirmed disposable handoff,
check read-only status across groups until restart and verify the new
library then. Never use data operations for software rollback.

### Window and login behavior

In General & System, test the window buttons and OS close separately.
Maximize, restore and leave full screen; check the original window bounds.
Reopen with each close policy. Under Ask, cancel once and then hide an
unsaved draft. Run the six helper actions while hidden, check that focus
stays put, then restore through the tray and a second launch. Tray Exit
must offer to save the draft. Check a failed save and a pending write
before confirming exit. Verify the owner releases the library before
testing the offline helper. When no tray is available, restore from the
taskbar instead.

In Commands, bindings last for the session. Try a local Dashboard shortcut while
focused and hidden, then a global Show shortcut and a conflicting binding
in a second isolated library. In General & System, Start minimized and Launch
at startup are saved preferences. Only test actual PromptHub sign-in
registration on a disposable Windows login. Record actual registration,
notification delivery and permission denial separately from UI messages.

### Signed updates (#42)

General & System shows the installed version and whether this installation
can check a trusted source. Ordinary unmanaged builds cannot check or install.
Use the [disposable signed-pair replay](update/README.md) for the Windows
supervisor, rejection vectors, same-root reads and recovery. Its local-only
fixture is not an installer. Repeat the replay with each actual package adapter
before qualifying a target. Never ship a fixture build.

## Platform packages

Use new absolute output directories outside the repository. Preserve the matching desktop, helper and Skill launcher for each version. Build and inspect packages before any installation. Test upgrades only in disposable accounts with synthetic data. Never include test signing material, update fixtures or the verifier in a distribution.

For an isolated upgrade rehearsal, run `python -B native/package/patch_pair.py SOURCE` with a populated offline cache. Run the platform's `build.py NEXT --source SOURCE` (add `--runtime RUNTIME` on Linux). Neither directory may already exist. On Windows, `python -B native/package/windows/roundtrip.py CURRENT NEXT` exercises package continuity against fresh fixtures, not installed discovery.

### Build and verify on x64 Windows

Use the MSVC x64 environment, Python 3.11+, 7-Zip 26.06, NSIS 3.13 and WiX 3.14.1.8722. The builder checks exact tool hashes under `PROMPTHUB_WINDOWS_TOOLS` (containing `NSIS-3.13` and `WixTools-3.14.1`) or `--tools`. Do not set RUSTUP_TOOLCHAIN. Use new absolute output directories outside the checkout. Keep the two stable input binaries from the same build. Do not reuse a patch build directory for the ordinary desktop.

Run `just package-windows OUTPUT`. The [builder](package/windows/build.py) reads compiled Unicode NSIS registry operations and the MSI Property, File, Upgrade and CustomAction tables, then checks extracted files against the staged hashes. PE timestamps and MSI ProductCode/PackageCode can vary. Use each run's own manifest. NSIS requires a local NTFS volume supporting transactions. The MSI keeps the original family, machine scope, same-version replacement, reinstall mode and per-user shortcut key path (WiX ICE61/40/57 warnings). Check shortcut cleanup from a second account separately.

Use `cargo build --locked --release --example package_replay` for the disposable verifier. With two independently built releases, run `target/release/examples/package_replay prepare <current> <next>` on a trusted build machine. It checks the paired receipts and signs both installers' exact digest, size, before/after triples, identity, target, channel and release in separate envelopes. The private key is ephemeral. Compile the example again with just its printed public hex as `PROMPTHUB_INSTALL_TEST_KEY`; clear the variable. Transfer the pinned verifier separately from the feed. Never include the example, key or test trust in the product. The normal desktop has no update authority. Run `package_replay check <nsis|msi> <next>/<format>.phs <installer>`. Repeat with the other target and with one byte changed in a copy. Both must refuse without execution. Keep the #42 [desktop update replay](update/README.md) separate from this full-installer gate.

### Windows icon checks (#52)

Record the source commit, desktop and helper SHA-256, installer digest where applicable and monitor scale. Inspect the Release binary:

```powershell
python -B -X utf8 -c "import sys; sys.path.insert(0, 'native/package/windows'); import build; build.inspect_icons(build.Path('target/release/prompthub-native.exe'))"
```

The package builder compares all six embedded images in the desktop
and both extracted payloads with the native artwork. It also checks both MSI
shortcut targets, their AppUserModelID and the cached shortcut icon. The NSIS
links use the target executable's default icon. These checks do not run a window.

For each real launch use a fresh disposable Windows profile at 100% and 150%.
Build the [recorder](capture/README.md#safe-checks-no-desktop-app-or-database) separately. Start the approved desktop, then run
`dotnet $recorder --disposable-icons $absoluteExe $approvedSha256` and bring its
main window to the foreground within 15 seconds. The probe reads that process's
visible window, not the hidden host or tray. It reports DPI and image dimensions
and hashes for `WM_GETICON` (small, large and small2) and class icons. A missing
per-window override can mean the class supplies the image. Probe success records
observations only: compare the effective images and inspect the actual Shell.

1. Check Explorer in small and large views. Launch directly with synthetic data. Verify the title bar, Alt+Tab and a single branded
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

Use a fresh disposable account with no overrides. Check registration with [audit.py](package/windows/audit.py) from outside the checkout before installation, after installation and after uninstall. Pin the release version and file hashes from the receipt, including the MSI product code for MSI. Reject duplicate products or stale registrations. Verify refusal to replace a live owner and correct startup after a full quit. Repeat for default and redirected libraries. Exercise the six Skill operations online, hidden and offline, and reject mismatches before writing. Leave library data intact.

## macOS

Use macOS 15.5 (24F74), Xcode 16.4 (16F6), SDK 15.5, Python 3.14.7 and both Darwin targets for Rust 1.100.1 with the locked offline caches. Clear RUSTUP_TOOLCHAIN. The deployment target is 12.0. The local signature is ad hoc; no production signing, notarization or publication.

Run `just package-macos OUTPUT`. The [builder](package/macos/build.py) builds Intel and Apple Silicon separately, combines each executable, checks every Mach-O slice and release marker, then expands the zip and mounts the DMG read-only. Compare both receipts.

For each format on **real Intel and Apple Silicon** use a fresh disposable account without development tools or PromptHub overrides. Install exactly one PromptHub.app under Applications or the user's Applications. Preserve the entire bundle with ditto. With an external Python 3.11+ runner from outside the checkout use `python3 -ISB /absolute/build.py --installed <output>/manifest.json --package app --disposable-account` (repeat with dmg). Keep the trusted audit source, original config, icon and skill in their repository layout. Verify the read-only discovery result against the matching archived launcher, then actually run status, all six operations, hidden and offline, and mismatch-before-write checks. A payload match is not an execution test.
Record Command shortcuts, IME, focus, status menu, Dock reopen, second launch, login and denied permissions, scaling, dark and contrast changes. Save separate Accessibility Inspector, VoiceOver and presented-frame results against a same-machine comparator for each installed row. Keep all rows unavailable until actual verification and sign-off.

## Linux

Use Debian 12 amd64 with Python 3.11+, dpkg-deb and dpkg-shlibdeps 1.21.22, squashfs-tools 4.5.1 and the locked Rust toolchain. Supply the [Type 2 x86_64 runtime](https://github.com/AppImage/type2-runtime/commit/fedfad51acc2860b2916a1eef32ba4a500ff31ef) offline (SHA-256 `617aa77314d57c8b8e4fae9c3f0b35af7b30d5529cb69e98f64f92510ed98a46`). The [builder](package/linux/build.py) uses the same binary pair for both formats. On the target install the dependencies in runtime-dependencies.txt, a working hardware Vulkan driver, wl-clipboard for Wayland, xclip for X11 and FUSE 3 for AppImage. Do not ship compiler or test tooling. The desktop checks the display and Vulkan before taking ownership.

Run `just package-linux OUTPUT RUNTIME`.
Use a fresh unprivileged disposable desktop account per test, no PromptHub overrides. Upgrade the actual prompt-hub deb, verify the dpkg owner and files in /usr/bin, then repeat separately with the executable AppImage on a local filesystem supporting user xattrs and atomic rename exchange. Open the real image, not an extracted tree. Require the user-only prompthub-appimage registration under XDG data home, including matching image-path, helper and launcher after full exit and FUSE unmount. Do not run from a temporary mount or modify an existing user's registration.
Verify the [installed files and helper](package/linux/audit.py) from outside the checkout. Test discovery with the deb and registered AppImage separately. Require stale AppImage rejection, then re-register by opening the verified image. Test Wayland and X11 separately.

For each platform, check signed upgrade rejection with the wrong target, a corrupt package and a busy owner. Compare settings, attachments, private records, revisions, tags and helper access after a verified upgrade. Rehearse interruption and same-format application restoration separately; never restore a database as part of software rollback.

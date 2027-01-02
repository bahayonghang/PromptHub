# PromptHub desktop design

**Design Atlas `style:native-glass`, Fluent Blue** ([window #53](https://github.com/bahayonghang/PromptHub/issues/53),
[library and modal panels #61](https://github.com/bahayonghang/PromptHub/issues/61)).
The GPUI default and `airy-glass` select Native Glass. Do not migrate the key
or overwrite an inactive accent, variant, font stack, size, density or mode.
PromptHub, Catppuccin and Claude keep their palettes. Use explicit light/dark
or follow the system. Window zoom and monochrome are local to this window;
system high contrast takes priority.

## Workbench acceptance

The feature issues under [spec #69](https://github.com/bahayonghang/PromptHub/issues/69)
own their automated checks and replay instructions. The
[attended Windows replay](https://github.com/bahayonghang/PromptHub/issues/79)
owns foreground acceptance. Keep it and the parent spec open until the
required interaction and visual evidence is complete.

## Current desktop

Keep the system title bar, sizing frame and caption controls. On Windows 11
build 22621 or later with composition, transparency and advanced effects
enabled, request one [system backdrop](https://github.com/bahayonghang/PromptHub/issues/74)
on the active **visible** Native Glass window outside high contrast. Offer
`Acrylic` (default, `DWMSBT_TRANSIENTWINDOW`), `Mica` (`DWMSBT_MAINWINDOW`),
`Mica Alt` (`DWMSBT_TABBEDWINDOW`) and `Solid` in Appearance on eligible
Windows 11 hosts, and hide the backdrop picker on unsupported systems while
retaining the saved `windowBackdrop` preference across themes and
restrictions. Keep the root clear while a glass backdrop is active. Use a
calibrated neutral rail tint and protective reading tint: `Acrylic` uses
65% on the rail and 85% on the reading surface in both light and dark
(raised computed targets awaiting Windows 11 foreground synthetic-backdrop
measurement in #88);
`Mica` and `Mica Alt` use 12% / 12% on the rail and 52% / 48% on the
reading surface; opaque fallback, `Solid` and overrides use 100%
(`alpha == 1.0`). The header, List, Grid, empty states and all Settings
destinations share that reading surface without a second page fill. Keep
the native caption and dialog-local filter separate. Detect Windows high
contrast via Win32 `SystemParametersInfoW(SPI_GETHIGHCONTRAST)` rather than
`CoreWindow`-dependent WinRT `AccessibilitySettings::HighContrastChanged`,
and restore `DWMWA_WINDOW_CORNER_PREFERENCE = DWMWCP_DEFAULT` when leaving
Acrylic. No gradient, nested blur, floating sheets, outer gutters or card
shadows. The reading surface meets the full-height rail at a one-unit
divider. Use a 4-unit spacing rhythm, small control corners and at most 8
units on overlays. Menus and text wells stay opaque. Use immediate press,
selection and keyboard focus feedback without idle animation or subtree
opacity.

In the Library, use one selected style across navigation, filters, sort keys,
List/Grid and active Multi-select: the selection fill (`colors.rail`) plus a
marker in the focus color (`colors.focus()`), drawn as a 3-unit leading bar in
vertical lists and a 2-unit bottom bar in horizontal groups. Selected text
keeps the normal ink and weight; folders and tags have no underline, and the
active sort key uses normal ink while keeping its direction arrow. Hover uses
a neutral fill (`Palette::hover()`, distinct from `rail`, `window()` and
`sheet` across every palette and variant), while hovering a selected item keeps
its selection fill. In high contrast and monochrome reading mode, hover uses a
1-unit `edge()` border (with a transparent 1-unit border reserved at rest to
avoid layout shift), distinct from the press inset outline (1 unit, offset -1,
`focus()`), the 2-unit keyboard focus outline (`focus()`) and the selected
marker. Multi-select shows a checkbox and its label without a resting fill,
uses the horizontal selected style when enabled and keeps its `Checkbox` role
and checked state. Disabled icon buttons (`rail::disabled_mark`) draw a dashed
`edge()` outline only in high contrast and monochrome reading mode where fills
disappear; elsewhere they use a quieter `well()` fill with no outline while
preserving their 36×36 size, accessible disabled state and exclusion from
focus order. Hide both pager buttons (`page-previous` and `page-next`) when
results fit on one page while keeping the range status; with more than one
page show both and disable whichever does not apply, returning focus to search
if a focused pager button disappears.

Between the search header and the sort toolbar, show one fixed-height scope
line (`library-scope`, `((20 * scale / 4).ceil() * 4).max(36)`: 36 units at
100–150%, 40 at 200%) in both List and Grid. Hide this line and the toolbar
only before the first result arrives and on first use (empty published result,
no filter or keyword, Multi-select off), decided from the published result
rather than library counts; keep them mounted when filters or a keyword match
nothing, while a retained reset is pending, when Multi-select remains on with
reviewed checks, or after a read fails. Without active filters or a committed
keyword, show all prompts and the total (for example `All prompts · 25`);
otherwise show each active filter (Favorites, folder, tags, Target Agents,
Target Models, and Unassigned classification filters) with its own remove
button (`remove-favorites`, `remove-folder`, `remove-tag-…`, `remove-agent-…`,
`remove-unassigned-agent`, `remove-model-…`, `remove-unassigned-model`), then
the committed keyword in quotes, never IME preedit. Keep all items mounted
inside a horizontally scrolling area with long names truncated (full name in
tooltip and accessible label) and focus revealing the target into view; in the
Active Library (hidden in Trash), pin compact `Agent` and `Model` **Library
Filter Bar** triggers (`filter-agent-trigger`, `filter-model-trigger`) beside
the total, each opening an opaque, viewport-clamped filter popover with an
instant search box (respecting IME composition), a mutually exclusive
`Unassigned` option with its live count, and library-used values only (sorted
by count descending then name ascending with right-aligned tabular figures;
built-in presets never appear as zero-count items). Toggling values inside one
popover applies within-dimension OR immediately while cross-dimension filters
combine as AND and reset to page one. Omit the total
while a read is pending or failed, and keep the total and `Clear filters`
(`search-reset`) fixed at the end. Mount exactly one `search-reset` at a time:
in the scope line when results exist and there is something to clear, otherwise
in the empty message, and never in the pager. `search-results` stays the only
live region that announces a result; removing a scope item focuses the next
remaining item (or previous when removing the last) or search when none remain.
Remove the Filters block from the expanded rail and compact filter panel so
folder and tag positions never shift. Reserve a fixed-height notice row inside
the Multi-select bar while Multi-select is on for scope-change clearing
announcements; authorization-change notices end Multi-select and may change the
layout.

For Favorites, folders and tags in the rail, a plain click (or Enter/Space)
makes that row the only active rail filter, or clears all three rail filter
kinds if it was already the only active rail filter. Ctrl-click (Command on
macOS) or Ctrl+Enter (Command+Enter on macOS) adds or removes that rail filter
while keeping the others, and Ctrl-clicking a second folder replaces the single
active folder. Both plain click and Ctrl/Cmd-click on sidebar rail filters
preserve active **Library Filter Bar** (`Agent`/`Model`/`Unassigned`)
selections alongside the keyword and sort, and return to page one. Clicking
Prompt library inside the Active Library clears both rail filters (Favorites,
folder, tags) and **Library Filter Bar** filters (`Agent`/`Model`/`Unassigned`)
while keeping the keyword and sort, and acts as a no-op (no read, remount or
Multi-select clearing notice) **only** when both rail filters and **Library
Filter Bar** filters are empty; from another destination it returns to the
Library with its filters, position and focus. Mark only the current place:
Prompt library is selected in the Library only while both rail filters and
**Library Filter Bar** filters are empty (and not in Trash), each combined
filter row is marked, and in the compact rail `nav-context` is marked while a
folder or tag is active. Remove Recent from the expanded and compact rail (a
real recently used view is separate future work). State the combine gesture in
each filter row's tooltip and accessible hint without custom accessibility
actions; ignore repeats and IME composition on filter rows and do not bind
Ctrl+Space. In the expanded rail focus stays on the used row; in the compact
filter panel a plain click applies, closes and returns focus to its opener,
while Ctrl-click and Ctrl+Enter apply and leave the panel open with focus and
scroll position unchanged.

Use [static Kubai Line](https://github.com/bahayonghang/PromptHub/issues/72)
for functional marks, assigning distinct semantic marks across Appearance
rows. Keep app and tray branding, OS controls and platform shortcut
notation. Use a 20-unit standard mark with a 1.5-unit stroke, smaller
status marks and 36-unit action targets. Localize names and tooltips on the
control; the drawing adds no focus stop or hover animation. Use a named
text action for a missing glyph. Keep the MIT license and applicable
third-party notices embedded and keyboard-readable offline in version
information.

For the [top blocking panel](https://github.com/bahayonghang/PromptHub/issues/67)
on active Windows 11 build 22621+
with transparency and advanced effects enabled, use the
[panel-local D3D11 filter](native/vendor/README.md). Blur the application
under the rounded panel before drawing its contents. Apply the current sheet
tint at 86% in light mode and 89% in dark mode. Dim the exterior without
softening it. Blend secondary text on the sheet toward the primary ink
by 60% to maintain contrast even over very dark or bright content.
The editor keeps solid opaque input and reading wells, focus restoration and
IME composition guards inside its redesigned Native Glass shell. Revoke the
sample on access changes or disposal.
Use a solid panel on other hosts, in high contrast, when inactive or when
effects are disabled. Report rendering failures on the active panel.
In the editor, keep draft and save messages first and show any rendering
failure in a separate, accessible status on the same panel.

The **Prompt Editor** ([spec #96](https://github.com/bahayonghang/PromptHub/issues/96))
follows `style:native-glass`, the 4-unit Gestalt spacing hierarchy, the Windows
GPUI two-weight rule (`NORMAL` 400 and `SEMIBOLD` 600 only, never `MEDIUM`
500), and static Kubai Line marks. Size the modal adaptively up to `1120×860`
logical units, scaling cleanly down to `720×600` client bounds without
clipping controls (while leaving locked Info, Trash read-only details, and
Multi-select body toggling untouched). Replace cramped title prefixes with a
clean primary title input (`editor-title`, localized placeholder and accessible
label) paired on the right with compact tabular metadata (`vN` · usage count on
saved prompts), the Public/Private switch (carrying concise unlock guidance
inline as its tooltip and accessible hint when locked rather than a sidebar
paragraph), and the Lock button when unlocked. Use a left-aligned Native Glass
navigation rail (`editor-navigation`, 3-unit leading focus bar, static Kubai
Line icons, at least 36-unit target height, zero active underlines) grouped
under calm sentence-case body-face headings (`Authoring`: Content, Preview,
Variables, Playground; `Organization`: Metadata, References, Media, History)
with `Duplicate` and visually differentiated `Move to Trash` pinned at the
bottom beneath a hairline rule. On the Content tab, switch between `Text` and
`Chat` via a recessed segmented control (no active underline), mount a compact
inline **Classification** strip (`editor-classification-strip`) directly above
the prompt definition displaying live removable **Target Agent**, **Target
Model**, and neutral tag chips with inline `+` pickers (curated presets, live
library-used counts, and free-form entry with trim + case-insensitive dedup
strictly scoped to Agents/Models while keeping `tags` trim-only and exact
case-sensitive), collapse an empty System Prompt to a single `+ Add system
prompt` disclosure row (auto-expanded when non-empty), and let `editor-body`
flex-fill all remaining modal height inside an opaque scrollable well
(decoupling multiline behavior and `Tab`/`Shift+Tab` focus traversal from fixed
pixel height to eliminate dead empty bands). Apply the same non-underlined
segmented/chip controls, calm section headers, opaque reading/input wells, and
narrow `720×600` @150% reflow across Chat cards and all seven auxiliary tabs:
synchronize `Metadata` (`editor-metadata-classification` and
`editor-metadata-tags`) live with Content's shared draft signals, and surface
set-aware added and removed **Target Agents** and **Target Models** cleanly in
`History` (`history-diff-well`). Live Windows 11 system backdrop, panel-local
D3D11 blur, and presented-frame visual verification for the redesigned editor,
Classification Badges, and Library Filter Bar popovers remain explicitly
`unverified` until manually replayed in the foreground on Windows (see
[Classification and Prompt Editor replay](native/README.md#classification-badges-library-filter-bar-and-redesigned-prompt-editor-96104)).

Input ownership determines the material. Create and Edit, locked Info,
copy variable entry, organization and batch dialogs, blocking filter choosers,
editor decisions, Settings and maintenance confirmations
and window close or quit decisions use one foreground effect. Keep covered
panels mounted and solid without a dimming layer. Only the top panel traps Tab
and Shift+Tab. Escape respects composition and pending work. Restore focus
and the material of the newly exposed panel on dismissal.
Leave ordinary menus, tooltips, notifications, inline notices and system file
pickers unchanged. Never capture the desktop or retain revoked content.
Verify blur against a matched foreground control.

The [Rust roles](native/src/design.rs) use the following light / dark pairs.
Use these opaque composites for solid states and opaque text wells:

| Role | Light | Dark |
|---|---|---|
| Solid window | `#F3F3F3` | `#202020` |
| Content | `#F9F9F9` | `#292929` |
| Ink / muted | `#1A1A1A` / `#464646` | `#F3F3F3` / `#C8C8C8` |
| Selection | `#DBE7F1` | `#334750` |
| Hover | `#E6E6E6` | `#383838` |
| Accent text | `#004584` | `#76D4FF` |
| Output | `#155224` | `#8DDB99` |
| Focus / primary | `#005FB8` | `#60CDFF` |
| Divider / control edge | `#E4E4E4` / `#606060` | `#303030` / `#A5A5A5` |

Switch to solid for accessibility, disabled effects, inactive windows, an
explicit Solid preference or unsupported hosts. In Appearance distinguish
unavailable support from a failed request. Recheck every restriction before
restoring the selected system backdrop.
Check text at 4.5:1 (large text 3:1) and meaningful indicators at 3:1 on
both the system backdrop composite envelope and the opaque fallback,
including hover, press, selection and focus. Decorative dividers do not
serve as control edges. A successful API call or token check does not
verify the foreground material.

Start at 1200×800 with a minimum **client** size of 720×600 logical units.
Measure both navigation layouts against the whole client, never the space
left after the rail. Use the Navigation and content Region bounds for
observation, not a nominal rail width.

The library rail pins identity, primary navigation and bottom utilities around
independently scrolling folders and tags. Settings replaces these with its
categories. Use quiet one-unit separators between groups. Keep icon centers,
label starts and trailing counts aligned. At the default 232-unit rail, section
captions start on the icon column (20 units), destination, Favorites, folder
and tag names start at 48 units (nested folders indent 8 units per level up to
4 levels), and Library, Favorites, folder and tag counts use tabular figures
sharing one right edge (212 units). At rest folder and tag rows show their name
and count; while hovered or while keyboard focus is on the row or its manage
button, paint-only opacity swaps the manage button (36-unit target, localized
name, always in focus order and the accessibility tree) over the count slot
without moving other elements or changing row height, and the count stays in
the accessible name. Right-click, Shift+F10 and the Menu key on a folder or tag
row open the same dialog as the manage button once without changing the filter
(keeping open-dialog, composition, pending-write and authorization guards);
Cancel, Escape and Close return focus to the opener, while save and delete keep
closing the compact panel and moving focus to search. Replace the New folder
block with a 36-unit `folder-create` plus button at the end of the Folders
caption on the count column (localized name and tooltip); when there are no
folders, show only the caption and this button. The Folders caption row also
accepts folder drops back to the top level with the existing outline.
Distinguish New from the marked current location. At a client width of 760 or
less, use a 56-unit icon rail with accessible names.

[Library, Dashboard and Settings](https://github.com/bahayonghang/PromptHub/issues/73)
share a preferred width of 232 logical units by default. Above 760, drag
continuously from 184 to the width that leaves 480 usable units for content.
The one-unit divider is the left border of the content Region. Its 12-unit
hit area overlays the boundary. Show hover, horizontal resize and keyboard
focus feedback. Left and Right adjust by 8 units. Home or a double-click
resets to 232. Escape, a scale change or interrupted capture cancels the
gesture. Save committed widths locally for the next session and report save
failure. Temporary limits and automatic collapse leave the preference intact.

At default scale target 14 units for body and navigation, 16 for emphasized
titles, 12–14 for secondary text and 18 for headings. Keep Latin, CJK and
tabular counts on a common baseline. Measure with the same faces used to
paint. Preserve personal font order, size, zoom and density; truncate with
the full label available rather than shrinking type to fit.

Put [Back to library](https://github.com/bahayonghang/PromptHub/issues/78)
before the destination title and Refresh beside Library search. Use quiet
bordered secondary buttons with static marks, distinct hover, press, busy
and focus feedback. Keep the full accessible name and tooltip when compact.
Refresh preserves the current scope, order and page. Never put application
Quit in a header. Place Quit PromptHub last in Window behavior; it bypasses
the close policy but not the editor guard or write drain.

Back restores an authorized library visit once. An explicit Favorites or View
command takes precedence. Dismissing an overlay returns focus to its opener
or a valid successor, not a recycled row. A late read must not undo a newer
scroll or focus change.

Keep the current results (or empty or failure notice), toolbar, pager, and
published rail folders, tags and counts mounted while a filter, sort, page,
keyword or Refresh read is pending, replacing them in one `batch` commit with
no fade, slide, skeleton or subtree opacity. Keep the retained favorite count
until new counts publish or authorization clears. After 200 ms, replace the
`search-results` status text with the loading message and show Refresh as
visually disabled; before then, Refresh reports `busy` to assistive technology
while keeping its resting appearance and ignoring duplicate presses. Make
retained rows, Previous/Next, Select this page and batch actions inert where
admitted (not by styling) while keeping filters, sort, search and Refresh
available; a changed scope still clears a nonempty batch immediately. Startup,
the first read, lock, unlock and authorization changes clear immediately.
Returning from Dashboard or Settings to the same query keeps its rows usable
during the refresh; returning after an unfinished query change keeps the old
rows inert and pending. A page change focuses the first row on success (or
search on failure) without interrupting IME composition or a newer focus.

Keep the five Settings destinations in reading and keyboard order:
General & System, Appearance, Security, Data & Backups, Commands.

[General & System](https://github.com/bahayonghang/PromptHub/issues/75)
opens first. Group language and Auto-save, startup and window behavior,
system tools and locations, and version information with updates and offline
notices. Keep Appearance and Security separate. Keep saved launch preferences
distinct from actual OS login registration.

Use the measured width inside the detail pane, after navigation, padding and
gaps. Arrange whole groups in two columns only when both fit at the current
text scale. Otherwise stack them in reading order. Align controls within
each group and move them below the label and description before clipping.
Bound short and sensitive forms. Preserve focus, composition, scroll, drafts,
pending requests and feedback through reflow. Do not cover the reading tint.

[Data & Backups](https://github.com/bahayonghang/PromptHub/issues/76)
groups portable import and export, ZIP contents, provider-specific connection
settings, backup management and data directory operations. Leave space for
long paths, errors and previews. A search hit is not consent to open a picker,
change provider, test a connection or write. Bind each confirmation to its
own preview and target. A competing, dismissed or revoked result cannot take
focus, replace the target or authorize a write. Handing off the directory
keeps the current session read-only until restart.

Search localized names, options and descriptions across all destinations,
including collapsed sections. Never index saved values, secrets or status
messages. A result reveals and focuses its exact control once or explains
its prerequisite without changing anything. A delayed report must not steal
focus after the user moves on.

[Commands](https://github.com/bahayonghang/PromptHub/issues/77) is a
Settings destination, never a modal. The Library and Dashboard links and
Ctrl/Cmd+K focus the same lookup. Offer up to five authorized matches across
filters, plus New, Favorites, Toggle view and Toggle theme. Keep session
shortcut bindings on this page. Ctrl/Cmd+F searches settings separately.

Leave an editor only after its save or discard decision. Never keep a hidden
draft or replay a canceled jump. Restore the authorized query, result focus
and scroll after closing a match. Respect composition and capture first:
Escape cancels an active drag before it can leave Commands. After nested
input unwinds, Escape returns to the prior authorized destination. Explicit
Back always returns to Library.

Apply the same visual hierarchy to the library, Dashboard, editor, Playground
and overlays. [Windows acceptance #60](https://github.com/bahayonghang/PromptHub/issues/60)
requires foreground evidence, not just token checks.

Follow the [Windows development replay](native/README.md#windows-development-replay-68)
in both directions through 720, 759, 760, 761 and 800 at 600 high and back
to 1200×800. At 100%, 125% and 150% DPI use the observed client size after
physical pixel rounding. Record mounted and foreground results separately.
Check active light/dark and solid modes, caption drag, Snap Layouts, restore,
minimize, close-to-tray and keyboard operation in the foreground on Windows.

Keep the focused row or card and its actions visible across layout changes.
When focus is on an action, restore that action on the same prompt.
If the action has become disabled, focus that prompt's body instead.
If the viewport shrinks, scroll just enough to reveal the previously visible
keyboard target. If the user already scrolled past a selection, keep their
reading position. At narrow widths or larger text sizes, move actions below
the title without shrinking the text. Measure List rows and Grid bands
independently. Wait for IME composition to finish before searching. Keep
protected text out of accessible labels.

[Library actions #70](https://github.com/bahayonghang/PromptHub/issues/70)
share compact localized usage counts and two independent actions: Favorite
and Copy. In List and Grid, zero usage hides visible text while keeping the
`prompt-count-<id>` cell mounted with its reserved width, scaled minimum
height (20 units) and accessible zero label (for example `Uses: 0`) so the
first use never shifts the title or actions. Details, the editor and the
Dashboard keep showing the type and count, including zero. A first body
click, Enter or accessible default invocation opens
Content once. Do not wait for a second click. Arrow movement, Tab, assistive
focus or selection, Space and Shift+Enter never open it. Lead accessible
names with the public title, then the localized action and state. Do not
expose internal IDs. Keep the full title and description,
types, tags, status, precise update time, usage and revision in the editor.
For locked prompts, show only public metadata and unlock guidance in
read-only Info. Keep Copy visible and disabled. Preserve draft protection
and return focus to the invoker or a surviving neighbor. Show copy success
or failure on the matching button and in its accessible name. A failed
usage update does not undo a successful clipboard write.

Only the labeled Multi-select checkbox beside List/Grid at the upper right
enables batch gestures. Clear checks when entering or leaving. Show the
membership check at the start of a row or top right of a card, clear of the
title, lock and pin. The check, body, Enter and Space toggle once, never
opening Content or Info. Ignore the second click on the same body, not a
quick click on another ID. Favorite and Copy never toggle membership.

[Select this page](https://github.com/bahayonghang/PromptHub/issues/71)
adds the current authorized page without replacing captured versions. Show
the total and off-page count in the toolbar and in Move, Add tags and Delete
confirmations. Confirm only the reviewed IDs and versions. Do not collect
IDs from an old, loading or missing page. Keep checks across sorting, paging,
layout, resize and same-scope refresh. Compare the committed keyword, folder,
tag set, Favorites, and **Library Filter Bar** classification filters (`Agent`,
`Model`, `Unassigned`), including the final scope after clearing filters or a
command.
Clear a nonempty set with notice when that scope changes, never on preedit.
Invalidate reviewed work on scope or authorization change.

Right-click, Shift+F10, and the Menu/Apps key on a prompt row or card open the
opaque, viewport-clamped **Prompt Context Menu** in both List and Grid, with
Up/Down/Home/End skipping disabled items, Enter/Space activating, and dismissal
on activation, Escape, outside press/context click, scroll, layout or width
change, viewport resize, window deactivation, or authorization revocation.
Dismissal restores focus to the invoking row or card (or a surviving neighbor).
In Active Library normal mode or on an **unchecked** prompt during Active
Multi-select, show `Open` (`View info` when locked), `Copy prompt`,
`Favorite`/`Unfavorite`, `Duplicate…`, `Move to folder…`, `Add tags…`,
`Set Agents / Models…`, and `Move to Trash`. On locked private prompts, keep
only `View info` enabled.
`Move to folder…`, `Add tags…`, and `Set Agents / Models…` target only that
prompt via an independent single-target dialog without changing or clearing
Multi-select checks (including off-page checks) across confirmation, success,
or cancellation; post-confirmation focus returns to the invoking prompt ID if
still visible, otherwise to the nearest surviving neighbor or the search field
when empty (never a recycled row).
When Active Multi-select is active, opening the menu on any **checked** prompt
(including a checked locked private prompt) opens the count-labeled batch menu
(`Move {count} prompts to folder…`, `Add tags to {count} prompts…`,
`Set Agents / Models for {count} prompts…`, `Move {count} prompts to Trash`)
matching the Multi-select batch toolbar (`batch-classify`) and wired to the
version-checked atomic batch dialogs (supporting per-dimension `Add` and
`Replace` modes with curated presets, live library-used values, and free-form
custom entry); any on-page or off-page locked private member rejects atomically
with `UNAUTHORIZED` unlock guidance and keeps every checked ID.

`Duplicate…` opens a confirmation dialog pre-filled with a localized copy
title, rejects blank or whitespace-only input inline, and clones with outgoing
references preserved. If the duplicate lands on the current view, select and
focus it with a polite status notice; if filters or paging hide it, keep the
current query, page, and focus intact and offer a one-click `Open` action on
the notice. Moving a single prompt to Trash from the editor or context menu
executes immediately without a confirmation dialog and raises an 8-second
`TrashReceipt`-bound Undo toast (revoked on authorization change) that
restores the prompt and counts without leaving the current view.

**Trash** lives in the sidebar with its live count and switches List/Grid to
soft-deleted prompts searched by non-FTS case-insensitive substring matching
over title, unlocked description, tags, and public Target Agents and Target
Models (locked descriptions redacted before matching). Clicking a Trash
row/card or choosing `View details` opens a read-only detail dialog with
deletion date, surviving folder name, full public **Classification Badges**
(`trash-detail-badges`), and redacted unlock guidance when locked. `Empty Trash` binds to the global Trash
count (hidden when zero) and refuses atomically with unlock guidance if any
trashed prompt is private while locked. Single-item Trash menus (normal mode
or **unchecked** prompts in Trash Multi-select) offer `View details`,
`Restore`, and `Permanent Delete` (keeping only `View details` enabled when
locked) without altering checked selections. Checking a prompt in Trash
Multi-select (including a locked private prompt) switches its context menu to
`Restore {count} prompts` and `Permanently delete {count} prompts` wired to
the same version-checked atomic batch flows and `UNAUTHORIZED` unlock
guidance. `Permanent Delete` always opens a high-friction `AlertDialog`
defaulting focus to Cancel and warning that revision history is removed
irreversibly.

[List and toolbar #65](https://github.com/bahayonghang/PromptHub/issues/65)
keep the reading surface flat. Align a semibold title over a regular muted
summary. Start List titles and summaries on the same left edge as the search
field, sort labels and footer (253 logical units at the default 1200 client),
and end Copy, `layout-grid`, Refresh and the last pager button on one right
edge (1180 at the default 1200 client). When a description is absent, omit
the built-in `Text` label from the visible summary (showing tags or the
update date so the second line is never blank), keep `Image` and `Video`
visible, and resolve custom type names reactively from the type catalog
(falling back to the built-in rules until ready or on failure). Keep the
type, including `Text`, in the accessible name of `prompt-reading-<id>`.
Cap the reading column at 640 logical units and reserve 80 for right-aligned
usage, both scaled with text. Reserve space for lock and pin marks outside
the truncated title. Separate rows with a single quiet rule. Keep the hover
edge, press edge, focus outline, selection mark and batch check distinct.

Keep the four sort keys together and reserve room for the direction arrow.
Repeat the active key to reverse the order. Keep Select this page separate
from Multi-select. Reflow whole groups first, then wrap sort choices
as needed. At larger text sizes, keep batch commands in view with named
icons and localized tooltips.

[Grid #66](https://github.com/bahayonghang/PromptHub/issues/66) compares
authorized previews on neutral, shadowless cards. Keep the reading tint
visible in Acrylic, with a fine divider and six-unit corners.
Reserve 256 units at the current text scale plus a 16-unit gutter per
column. Fit one to four columns to the measured pane. At default settings
expect three at 1200 and two at 800 logical client width. A single column
retains Grid navigation and semantics.

Allow two semibold title lines and three regular description lines above
an aligned usage count and action footer. If an enlarged toolbar leaves
less than one band, reduce the line limits before clipping the actions.
Show available custom type names, update date and tags for missing or blank
descriptions, omitting the built-in `Text` label from the visible preview
while keeping `Image`, `Video` and the accessible type in
`prompt-reading-<id>`. Use only the search projection and existing type
catalog (falling back to the built-in rules until ready or on failure). Keep
private text out of locked cards and their accessible names. Preserve the
visible prompt and scroll fraction across column, text scale and layout
changes.

Render public **Classification Badges** (Schema v10 `agents` and `models`) with
low-saturation dual-semantic fills, `FontWeight::NORMAL`, static Kubai Line
`Agent` and `Model` icons, and `>= 4.5:1` foreground contrast across light,
dark, Acrylic/Mica/Mica Alt reading-surface composite envelopes, and opaque
fallbacks. Target Agent badges use a subtle accent-tinted wash; Target Model
badges use a distinct secondary/output-tinted wash, deriving an explicit
distinct secondary or neutral-well + fine-border Model wash on non-Native-Glass
theme families (`PromptHub`, `Claude`, `Catppuccin`) where `output` aliases
`accent` so Agent and Model badges stay visibly differentiated on every theme
family, variant, and accent. In high contrast and monochrome reading modes,
drop fills in favor of 1-unit `edge()` borders, distinct icons, and semantic
accessible labels so meaning never relies on color alone. In List view, place
up to `1` Agent + `1` Model + a `+N` overflow badge beside the truncated title
(reflowing cleanly to the start of the summary line at narrow widths) with a
full tooltip and accessible summary while keeping at least 10 complete rows at
`1200×800` and 6 at `800×600`. In Grid view, reserve a dedicated compact badge
row beneath the title (up to 2 balanced badges + `+N` overflow + full tooltip)
within card band sizing so descriptions and footer actions never clip. Render
full wrapping public badge groups in locked private Info dialogs
(`prompt-info-badges-<id>`) and Trash read-only detail dialogs
(`trash-detail-badges`) without leaking private content.

At default density, check for at least 10 complete list rows at 1200×800
and 6 at 800×600 logical client size. For each ID verify the whole row,
two-line reading block, count and two distinct action targets. Exclude
clipped rows and overscan.
These are [reading and focus checks](native/README.md#reading-and-focus-replay-43),
not measured results. Verify speech and presented frames separately on each
installed target before release.

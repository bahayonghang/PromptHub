# Design Tokens

PromptHub paints through CSS custom properties. The 43 core Tailwind color tokens use
channel-only HSL triplets (`H S% L%`) so Tailwind alpha utilities such as
`bg-primary/20` resolve to `hsl(var(--primary) / 0.2)`. Do not write a hex
string or an `hsl()` wrapper into a core color token.

Theme switching is a `.dark` class on `document.documentElement`. Do not add a
`data-theme` attribute as the paint switch.

## Ownership

For PromptHub, Catppuccin, and Claude, the appearance controller in
`src/appearance/preferences.ts` sets **21** inline colors on the root.
Entering Airy Glass clears these overrides so the paired Sky rules in
`src/styles/globals.css` can paint every role. Switching back reapplies the
saved accent and legacy flavor.

| Source | Tokens | Count |
| ------ | ------ | ----- |
| `FLAVOR_OVERRIDES[variant]` | `--background`, `--foreground`, `--card`, `--card-foreground`, `--popover`, `--popover-foreground`, `--muted`, `--muted-foreground`, `--secondary`, `--secondary-foreground`, `--border`, `--input`, `--sidebar`, `--sidebar-foreground`, `--sidebar-accent`, `--sidebar-border` | 16 |
| `ACCENT_PALETTE[base][accent]` | `--primary`, `--primary-foreground`, `--ring`, `--accent`, `--accent-foreground` | 5 |

`src/styles/globals.css` owns every other token. Both the `:root` (light) and
`.dark` scopes must declare the identical set.

The controller also writes `--font-interface`, `--font-scale`,
`--density-padding`, `--density-gap`, `color-scheme`, and `data-*` attributes.
Those are not part of the 21 color overrides.

## Tokens owned by `globals.css`

| Token | Role | Tailwind utility |
| ----- | ---- | ---------------- |
| `--surface-inset` | Inset panel / textarea (`--surf2`) | `bg-surface-inset` |
| `--muted-foreground-subtle` | Counts, timestamps, column headers (`--faint`) | `text-muted-foreground-subtle` |
| `--border-strong` | Strong divider (`--line2`) | `border-border-strong` |
| `--success` | Positive / ok (`--ok`) | `text-success`, `bg-success/15` |
| `--warning` | Warning (`--wn`) | `text-warning` |
| `--accent-alt` | Secondary accent (`--pk`) | `text-accent-alt` |
| `--diff-added` | Diff add fill; apply with alpha | `bg-diff-added/12` |
| `--diff-removed` | Diff delete fill; apply with alpha | `bg-diff-removed/12` |
| `--destructive` | Destructive / error (`--rd`) | `text-destructive` |
| `--shadow-lg` | Overlay elevation | `shadow-lg` |
| `--font-mono` | IBM Plex Mono stack | `font-mono` |
| `--radius` | Corner radius | `rounded-lg` |
| `--state-hover` | Hover surface for rows/controls | `bg-state-hover` |
| `--state-selected` | Selected row/card fill | `bg-state-selected` |
| `--state-pressed` | Pressed surface | `bg-state-pressed` |
| `--favorite` | Favourite star (never a second accent) | `text-favorite` |
| `--tag-1` … `--tag-8` | Global tag palette | `text-tag-3`, `bg-tag-3/15` |
| `--control-xs\|sm\|md\|lg` | Control heights (24/28/32/36px) | `h-control-md` |
| `--hairline` | Edge highlight (dark) / bottom inset (light) | `shadow-hairline` |
| `--shadow-overlay` | Dialog / popover elevation | `shadow-overlay` |
| `--shadow-panel` | Docked side panel | `shadow-panel` |
| `--dur-fast` / `--dur-base` | 120ms / 180ms | `duration-fast` |
| `--ease-out` / `--ease-spring` | Standard easings | `ease-out`, `ease-spring` |

## Type scale

Six steps, each carrying its own line-height and letter-spacing. Use these
instead of pairing `text-xs`/`text-sm` with a hand-picked `leading-*`, and never
write an arbitrary value such as `text-[11px]`.

| Utility | Size / line-height | Role |
| ------- | ------------------ | ---- |
| `text-micro` | 10 / 14 | Counters, corner badges |
| `text-meta` | 11 / 16 | Timestamps, column headers, versions |
| `text-label` | 12 / 16 | Field labels, chips, secondary buttons |
| `text-body` | 13 / 20 | **Primary interface size** |
| `text-title` | 15 / 22 | Panel and card headings |
| `text-display` | 19 / 26 | View titles |
| `text-hero` | 24 / 32 | Page headers |

## Alpha modifiers

Tailwind's default opacity scale is `0, 5, 10, … 100`. An off-scale modifier
such as `bg-tag-1/14` is **silently dropped at build time**, leaving the element
with no fill. Always snap to a multiple of 5.

## Tag colours

Tags are user-authored free text, so hues are derived, not authored:
`src/components/ui/tagColor.ts` hashes the tag name (FNV-1a) onto one of the
eight `--tag-*` slots. The mapping is pure and deterministic, so a tag keeps the
same hue in the sidebar, filter bar, list, cards, and detail panel. Slot classes
are written as complete literals so Tailwind's scanner retains them.

`--font-display` and `--font-body` default to `var(--font-interface)` so the
legacy utilities follow the live interface stack.

## Default appearance

An install with no saved family uses `airy-glass`, system mode, and Blue as its
stored accent default. An explicit family takes precedence over the legacy
`flavor` migration. In Airy Glass the Sky colourway supplies input and output.
The controller preserves the stored accent for use in the other three families.
Appearance settings show the Sky palette explanation in place of the accent
picker. The family swatches display both Sky modes simultaneously, while the
material specimen inherits the active mode and uses the live sheet, well,
input and output colors.

The interface first tries local Figtree and Noto Sans SC, then the locale and
platform fallbacks. Custom stacks keep their order. Titles use weight 600.
Prompt source, code, and diffs use bundled IBM Plex Mono (Latin 400 and 500).

## Airy Glass materials

`data-theme-family="airy-glass"` activates these classes and full CSS paint values.
The Sky triplets for `--primary` and `--accent-alt` supply input blue and output
green. Use `--airy-input` and `--airy-output` where a complete CSS color is needed.
The Tailwind `--input` token still identifies a control border.

| Layer | Class | Composition |
| --- | --- | --- |
| Field | `.airy-field` | One 160° gradient and three radial washes at 0.70 opacity. Expose at least 16px between and around sheets. |
| Sheet | `.airy-sheet` | Floating 20px paper, a light edge, top inner highlight and one negative-spread shadow. Place sheets directly on the field. |
| Well | `.airy-well` | Flat, borderless 16px inset. Add `.airy-well--input` or `.airy-well--output` for the semantic wash. |
| Overlay | `.airy-overlay` | Menus use 16px corners and dialogs use 20px. Menus, dialogs and toasts share a viewport budget of six blurs. `useOverlayMaterials` enables blur only where a surface overlaps an overflowing scrollport behind it. A nested menu can blur the scrolling pane in its own dialog. |

The application shell places the navigation and workspace sheets side by side.
The app name uses the full foreground color on the transparent 36px drag region.
The horizontal gutter, side insets and bottom inset are 16px at both desktop and minimum width.
The sidebar measures 236px expanded and 64px collapsed. Both states use the same
input-wash pill for current destinations. The three legacy families keep their
edge-to-edge layout.

The core views share the sheet provided by the shell. In the library, the
toolbar and compact list respond to the workspace width, including when the
sidebar is expanded. All sort actions and the full update date stay available.
Dashboard totals use tabular figures. Settings groups use wells within a
bounded reading column. Inside prompt detail, source text, variables and
revision differences use the local mono stack. Evaluation input and model
output use separate named regions and their corresponding semantic washes.
View-specific rules live in `src/styles/airy-views.css`.

Use `--airy-control-edge` for field, unchecked box, and off-switch boundaries.
Keep their interiors transparent. Placeholders use the full-opacity muted ink.
`--airy-control-fill` supplies the quieter fill for secondary controls. The
`--airy-radius-*` scale covers checks, controls, wells, sheets, and pills.
Shared controls use `src/styles/airy-controls.css`. An unselected tag uses a
colored dot and foreground ink for its label and count. A selected library tag
uses Sky input blue for all three. The active command-palette option uses an
inset Sky marker while the search field retains keyboard focus. Pointer
presses animate only the transform for 120ms with normal motion preferences.
Opening a library card presses its surface. Copy and favorite press independently.
The app clears pointer modality before handling keyboard input.
Sheets and overlays switch to the same 0.96 fill and disable blur on reduced
transparency, increased contrast, forced colors, or missing backdrop-filter support.
In forced colors the browser supplies the system focus outline color. Over a
stationary view, the palette keeps an opaque backing directly below the
search field and results so underlying labels cannot show through. The
generated Sky colourway and its measured contrast tables live in [DESIGN.md](../../../DESIGN.md).

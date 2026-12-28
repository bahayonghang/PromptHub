# Windows capture · migration v2 and GPUI foreground replay v3

**Not a measurement.** No operator session or qualified sample set is bundled. An executable that compiles, synthetic tests, or a successful score alone does not qualify a reference. See the [reference build, profile, archive and retrieval procedure](../README.md) and [fixture contract](../fixtures/README.md). This tool does not change the product, invoke a debug hook, attach DevTools, set Windows preferences, or install anything.

## Safe checks (no desktop, app or database)

Run from the migration checkout root. Python 3.12+ uses only the standard library. Building the separate x64 recorder requires an existing Windows .NET 10 SDK and Windows Desktop reference pack. Use a temporary directory **outside Git**. PowerShell:

```powershell
python -B -m unittest discover -s migration/native/capture -v
$tools = Join-Path $env:TEMP ('ph-capture-' + [guid]::NewGuid().ToString('N'))
dotnet build migration/native/capture/Recorder.csproj -c Release --artifacts-path $tools
if ($LASTEXITCODE) { throw 'Recorder build failed' }
$recorder = Join-Path $tools 'bin/Recorder/release/Recorder.dll'
dotnet $recorder self-test
if ($LASTEXITCODE) { throw 'Image classification failed' }
```

The Python tests use synthetic recordings in a private temporary directory. They check both switches and datasets, cold startup, unscored warmups, pooled nearest rank, offscreen controls and the reference pin. They reject a wrong ID with the **right count and validity flag**, missing verification, lost or stale frames, invalid warmups, substituted or out-of-order actions, mismatched environments, unrelated fields, boundary idling and wrong-direction traces. The recorder self-test uses only in-memory images and page data. It checks that a stale desktop, a wrong last frame or conflicting readbacks cannot certify a page. Neither test is evidence of actual input, graphics, timings or accessibility.

## GPUI foreground replay v3 (#50 → #60)

This is separate from migration v1 data, the v2 adapters, `compare.py`, and
the idle and continuous-scroll gates below. `just dev`, other launch recipes,
and installer smoke checks are **not** timing inputs. Nothing here certifies a
working build, installation, first click or latency. This checkout bundles no paired timing evidence.
Follow the separate [Windows development replay](../README.md#windows-development-replay-68)
for resize, wheel, editing, restart and panel material checks. Never send
those inputs to the recorder or reuse one of its fixtures.

Run the safe build and `self-test` above from the checkout root. The additional
checks do not launch the product or record input. The fixture test uses only
fresh temporary SQLite databases (Python 3.12+ with FTS5).

```powershell
python -B -X utf8 migration/native/fixtures/test_gpui.py
python -B -X utf8 migration/native/capture/test_gpui_score.py
```

### Before a paired run

Use a release-maintainer-approved disposable, offline Windows x64 account or
VM on real graphics hardware. Follow the isolation, display and archive rules
below, except use default English GPUI, English keyboard input with Caps Lock
off, no IME, 1200×800 client, 96 DPI, 60 Hz and no other foreground input.
Keep hardware, OS image, graphics driver, physical display, power settings,
machine ID, .NET, recorder DLL, fixture and plan fixed. Keep the operator's
lab manifest privately; the recorder reads the active power scheme, **not**
every effective power override. Do not change the user's OS settings. No
`PROMPTHUB_*` or `WEBVIEW2_*` environment variables may be inherited.

Freeze [gpui-v3.json](gpui-v3.json) before either build. The recorder and
scorer verify its LF-normalized SHA-256. Use fresh shards; older v3 drafts
with a different plan digest or `effects` arrays are not comparable. Case
tuples are `[target, source, expected effect, metric]`; shared deadlines,
hold, quotas and exclusions apply to every case. Sequences select mode,
ordered actions, burst intervals and applicability. Both modes turn Auto-save
off and on, leave each time and check the value on reopening. Compare commit
`0e8acee428b132e7e9a87793e4656676342c1ec2`
to a different candidate SHA within **one** delivery and size at a time.
Use independently approved, private JSON pins for each side:

- `adapter`: `gpui`; `profile`: `release`; `delivery`: `development`, `nsis`
  or `msi`; `source`: full lowercase 40-hex source SHA.
- `exeSha256`, `helperSha256`, `recorderSha256`: approved lowercase 64-hex
  digests. `installationSha256`: null for development, otherwise the digest
  of the exact discovery JSON from #60. Never derive trust from the trace.
  Stage the development pair outside Git as `prompthub-native.exe` and
  `prompthub-helper.exe`. Both routes pin the image files, role markers and
  matching versions. An executable basename never selects the Web adapter.

### Local Windows core diagnostic (not a timing run)

For an attended check on the current Windows desktop, use the **development**
pins, a new synthetic fixture and a new file as below, replacing `--gpui-v3`
with `--gpui-core`. Keep other product instances closed. Bring only the
pinned test window to the foreground and leave the pointer and keyboard
alone. The recorder checks the primary display and a fully visible 1200×800
logical client at the window DPI. It allows other displays and refresh rates
besides 60 Hz. Do not use an installed binary or a personal library.

The local diagnostic checks that its replay thread actually uses Per-Monitor
V2 awareness. If Windows has already fixed the process DPI mode, the recorder
can request Per-Monitor V2 on that thread for this run. An unverified context
fails preflight. The timing protocol still requires process-wide setup.

Both GPUI modes check the candidate against the ordered first-page IDs.
The default 1200-unit client requires a three-column Grid. For each complete
row or card, check the reading block, usage count and three action bounds.
Ignore overscan and clipped items. Round the four physical edges for both
cached and live UIA bounds. Derive the Grid gutter from 16 logical units
at the verified window DPI. A scroll offset never changes the band stride.
The fixed fixtures contain only editable prompts. Only the exact baseline
source pinned in `gpui-v3.json` uses the earlier title bounds because that
build predates these measurement nodes.
The offline self-test also checks one through four columns, one result,
short final bands and clipped trailing controls. It does not alter the plan.

This mode waits for quiet foreground ownership, exercises mouse clicks
(including held presses and bursts) and skips typing and wheel sequences.
`gpui-core-readback-v1` records QPC input and client readbacks, **not** DXGI
presentation times. `heldChanged` describes a difference from hover, not
proof of a correct press. `startup` includes early and later client samples:
`at` is the readback tick, `tiles` are SHA-256 hashes of a 4×4 row-major
grid of equal floor-sized BGR0 rectangles, excluding any remainder. Compare
with an independently identified client image, not the title bar. No pixel
data is written. A timeout records the last semantic state and read count
when available. When UI Automation retires a descendant during a page
change, discard the whole observation and read again within the original
deadline. Never repeat the input. Keep partial failures with their numeric
HRESULT and recorder method/line, not provider strings or file paths.
Never count an unmatched, stale or late read as success.
A screenshot can itself trigger a redraw; inspect it only after the run.

Keep partial files, quit normally and use a new fixture for another run.
Neither a completed diagnostic nor a matching screenshot qualifies for
the v3 scorer, the v1 comparison, an installed run or any latency gate.

### One launch, one new JSONL shard

Use separate, initially empty private shard directories outside Git and
outside the app, install and data directories. `$machine` is a random lab ID
shared by the pair, never a hostname. `$pins`, `$app`, `$shards` are absolute
paths; `$recorder` is the DLL built above. Fully exit all product and tray
owners between launches, without killing writes. For development only:

```powershell
$machine = [guid]::NewGuid().ToString('N') # once per lab pair
$size = 25 # repeat for 0 and 10000
$root = python -B -X utf8 migration/native/fixtures/gpui.py --size $size
if ($LASTEXITCODE) { throw 'Synthetic fixture failed' }
$dest = Join-Path $shards ([guid]::NewGuid().ToString('N') + '.jsonl')
dotnet $recorder --gpui-v3 $pins $app $root $machine $dest
if ($LASTEXITCODE) { throw 'Keep failed shard and stop' }
```

The generator accepts no data path. It uses core's fresh v8 schema, FTS
setup and sync triggers in an empty temporary directory, creates one revision
per prompt and verifies integrity, counts, FTS and ordered first-page IDs.
`fixture.json` records logical and closed-file SHA-256 and `results`. The
plan's `querySteps` is the common fixture, observer and scorer contract:
positive steps select those multiples in ID order, zero selects no rows.
Use the same Python/SQLite build for both sides.
Only the development child receives `PROMPTHUB_TEST_APP_DATA_ROOT`.
Dispose of the root only after product exit. The marker is not a signature.
Never point these tools at a personal library or reuse an opened database.

### Windows delivery evidence (#60)

Keep recipe smoke, development Release, NSIS and MSI results separate. Use
[gpui_evidence.py](../package/windows/gpui_evidence.py) with the fresh
`just native-windows` output, its independently approved `manifest.json`
SHA-256 and the development pins for that exact build. `packages` checks
both installer files and their recorded payloads, **not** installation.
Use absolute paths and 64-bit Python. From outside Git and the installation:

```powershell
python -I -S -B -X utf8 $evidence $packages $manifestSha $devPins packages
if ($LASTEXITCODE) { throw 'Reject the package pair' }
```

**Only in an authorized disposable Windows account or VM**, install one
format on a clean image. Run the following with `$format` set to `nsis`
or `msi`, its actual registered directory and a new private directory.
Leave **both** test-root overrides unset. Repeat separately from a clean
image for the other format. Never run discovery on a personal installation.

```powershell
python -I -S -B -X utf8 $evidence $packages $manifestSha $devPins discover `
  --disposable-account $format $installDir $newPrivateDirectory
if ($LASTEXITCODE) { throw 'Reject the installation' }
```

Discovery cross-checks Windows registration, installed bytes and helper
selection. It writes private `install.json` and `pins.json`. It does not
install, place data, launch an app or attest to the running process. Keep the
independent pre-launch synthetic fixture and process witness below. Return
to the recording checkout for the recorder command. Never publish either
private receipt, a launch path or a profile identifier.

1. `$install`: `delivery`, `source`, `exeSha256`, `helperSha256` matching the
   pins; `registered` and `installedPair` true; canonical absolute `root`,
   `desktop` (`root\prompthub.exe`) and `helper` (`root\prompthub-helper.exe`).
2. `$handoff`: `installationSha256`, `processPath`, `helperPath`, `helperSha256`
   matching that installation; numeric `pid`, `startedUtcTicks` (process
   creation UTC .NET ticks), `window` (visible main HWND), `launch` (QPC at
   launch); `ownerMatches`, `visible`, `synthetic` true, `testRoots` false;
   fresh `run` (32 lowercase hex), `size`, `snapshotSha256`, `databaseSha256`
   of the verified synthetic fixture before launch. Supply its independently
   retained digest as `$handoffSha`. The recorder checks the live image,
   process lifetime, main window, foreground owner and adjacent helper.
   Staged paths, a Web process, missing receipts or wrong pairs are invalid.
   An attach cannot reconstruct an earlier eligibility interval. If discovery
   or attachment missed the first eligible click, reject startup evidence;
   do not call an already settled attachment cold.

```powershell
dotnet $recorder --gpui-v3-installed $pins $install $handoff $handoffSha $machine $dest
if ($LASTEXITCODE) { throw 'Keep failed installed shard and stop' }
```

Collect at least 100 fresh launches **per side, delivery and size**, with
equal launch counts and no omitted attempts. Preserve failures, partial
files and both digests; never splice, retry individual inputs or replace
slow runs. Every case and mode must independently meet 100 activations and
100 completed observations per applicable metric. The extra spaced query
burst lets `a` complete independently of the 30 ms supersession trial.
For installed comparisons only, append `--installed-receipts $receipts`
where `$receipts` is #60's independently retained JSON object mapping
**every** run ID on both sides to its distinct approved handoff SHA-256.

To rebuild the timing index, put the independently approved `baseline.json`
and `candidate.json` pins under each of `$archive/development`, `$archive/nsis`
and `$archive/msi`. Use the corresponding discovery pins for installed
runs. Under each delivery, provide `0`, `25` and `10000` directories. Each
contains `baseline/` and `candidate/` raw shard directories, `dispatch.json`
as described below and, for installed deliveries only, `receipts.json`.

```powershell
python -I -S -B -X utf8 $evidence $packages $manifestSha $devPins timings $archive
if ($LASTEXITCODE) { throw 'Do not qualify this timing matrix' }
```

This re-scores raw captures, not uploaded summaries. It requires the same
candidate pair, machine and display, independent dispatch evidence and
all nine cells. Retain failed baseline and candidate inputs separately.
No output mode qualifies a release. Record effective material, appearance,
scale, observed rows, interactions and cropped synthetic screenshots alongside
the run IDs. Mark missing checks as not run; do not substitute local core
diagnostics, package extraction or a previous revision's screenshots.

```powershell
python -B -X utf8 migration/native/capture/gpui_score.py --size $size `
  --baseline $baselineShards $baselinePins --candidate $candidateShards $candidatePins `
  --output $newReport
```

This invocation compares **external observations only**. It writes per-side
counts, nearest-rank p95, maxima, outliers, input digests and `withinBudgets`,
including baseline misses. Search echo and one-step scroll have no new p95
budget. Without independent dispatch evidence, `dispatch` is `unverified`,
`passed` is null and a within-budget candidate exits **3**, not 0. Exit 1
records a candidate budget miss. Exit 2 rejects invalid inputs, including
missing anchors, missed cadence, missing results, timeouts, regressions or
invalid linked events. Preserve the inputs; rejection is not a percentile.

### Linking instrumented events

For a full check, repeat the command with a new output path and append
`--dispatch-evidence $events`. This private JSON object maps **every** run ID
on both sides to `{traceSha256, complete, dropped, handlers}`. Use independently
reviewed product instrumentation, never derived frame counts. `traceSha256`
is the lowercase SHA-256 of the exact JSONL bytes. `complete` must be true
and `dropped` zero for the complete lifetime of the trial, including late
events. Each entry in `handlers` has exactly these fields:

- `input`: the actual QPC tag carried by the activation's SendInput event
  (release, wheel or key); `target` and `effect`: the semantic handler target
  and intended effect actually handled, in plan vocabulary.
- `handled`, `state`, `layout`, `paint`: correlated QPC stamps in that order
  from activation through the first correct presentation. For a superseded
  query the handler still runs; link its echo rather than an absent result.

Include every handler invocation for the timed input tags, including probes,
not untimed setup. Missing, duplicate, wrong-target, disabled, unmatched or
out-of-order events fail even when the final screen looks right. Exit 0
requires matching events and candidate budgets, and still requires operator
review. The scorer checks linkage and consistency, not the authenticity of
instrumentation. This recorder supplies **no** in-process event source. No
linked evidence or verified handler counts are bundled.

### Trace contract and limits

All event times and actual `interval` values are QPC ticks. UTF-8 JSONL:

- Header `version:3`, `method:gpui-uia-sendinput-dxgi-v3`, `run`, `launch`,
  `frequency`, `planSha256`, `size`, `snapshotSha256`, `databaseSha256`,
  `pair` (pins), `installed` (null or redacted receipt, process, helper and
  window checks), `environment` (machine, power scheme, Windows build,
  CPU count, memory, GPU vendor/device, display, DPI, refresh and .NET).
- One record per applicable sequence: `index`, `mode`, `client`, `setup`
  (untimed search focus down/up and clear, or reverse wheels after single
  scrolls to restore the measured top row), `observations` and
  `attempts` in plan order. Observations include case name, source, target,
  attempt start (`began`), hit point, control bounds, observed state, viewport,
  first complete row and synthetic anchor when applicable. Bounds use
  screen pixels `{X,Y,Width,Height}`. Keyboard input has point `[0,0]`.
  Burst deadlines use cumulative plan offsets from the first actual down.
  Clicks and wheels use single-trial geometry and live hit checks; keys use
  the verified focused field. No prior result, readback or scoring step gates
  the next burst input. Intermediate outcomes use calibrated single-trial
  pixels (including Saved and each successive scroll position); result
  geometry/state and `checked`/`confirmed` are null, not invented UIA samples.
- Each attempt has `target`, `ready`, `enabled`, `down`, `activation` (release,
  wheel or committed key, **not** handler dispatch), `interval` since prior
  down, `frames`, `checked`, `confirmed`, `until`, `stale`. Frames are
  `[LastPresentTime,heldMatch,outcomeMatch,echoMatch]`. Every presentation
  in `[down,until)` belongs to the attempt. `until` is the next actual down,
  wheel, key, setup input or recording end, including time spent preparing
  the next target, even across groups. Singles and final results also
  require two settled readbacks 250 ms apart. The first stable presentation
  supplies latency, never a UIA check, GDI confirmation or last frame.
  Populated results require both the visible rows and the measured result
  count in the same frame. A count-only rollback fails even if rows stay
  correct. The disabled probe requires unchanged button pixels throughout
  and the same disabled control and bounds on both readbacks.
- For single clicks the independent held reference is sampled at the end
  of the planned hold, immediately before release, without waiting for
  another refresh. Only matching pre-release presentations distinct from
  hover supply feedback timing, including late frames above the 50 ms
  budget. Startup is cross-checked against the later Settings click.
  Bursts use the matching single's reference. Hover alone or an unrelated
  pixel change cannot substitute for a matching press. The measured hold
  and burst cadence must still meet the plan. Changes after a match fail.
  Only an `a`
  overtaken by logged `ab` before timeout may lack a result, never its echo.
  Supersessions do not count as results.
- End `{complete:true,end}` is mandatory. An interrupted sequence may end
  instead with `invalid:observation`, `invalid:timeout` or
  `invalid:interrupted` and partial stamps.
  Do not concatenate it with a fresh launch. No pixels, provider text,
  credentials, profile paths or private handoff fields belong in a report.

The recorder measures attempted input, visible UIA semantics and geometry,
and composed pixels. These do not establish internal handler invocations,
write counts, worker state or GPUI layout/paint timestamps. The Auto-save
route checks Saved, the switch and reopening;
it does not inject delayed writes, simulate failure or prove disk durability.
The classifier requires the specified English controls and geometry, an
unobstructed hit, stable hover/held readbacks, distinguishable pages and
no lost DXGI updates (96 client frames per attempt, 192 pending maximum).
It cannot identify arbitrary uncalibrated transient pages or infer which
component caused a delay. Ambiguous input, changed layouts without semantic
anchors, missed eligibility and unavailable operator environments remain
**unverified**, not passes. No performance cause or product fix is claimed.

## Release operator only

Use a release-maintainer-approved **disposable account or VM**, real supported hardware graphics and an unlocked local interactive Windows x64 session. Remote desktop, a busy machine, an ordinary user's profile, unverified binaries, or an unavailable tool block the run. Do not reconfigure the user's machine. Use an offline controlled lab image with:

- One landscape display, fixed 60 Hz, 96 DPI (100%), at least 1280×900 and room for the whole centered window. Confirm the physical refresh rate, no VRR, no overlay, no notification, no masking/protected content and no other input. The program checks the nominal Windows mode, not a physical photodiode. Park the pointer outside the centered client before launch. Leave the window foreground and unobstructed.
- English UI, fresh default product settings and expanded navigation. Microsoft Pinyin (Simplified Chinese, HKL language 0804), English conversion mode initially, Shift toggles conversion, `zhongguo` + Space commits 中国 as first candidate. Verify the layout, candidate and return to English on the disposable image **before** recording. No Unicode injection, clipboard substitution, keyboard remapping or IME simulation. The operator records the observed IME and version separately.
- A current WebView2 providing Chromium's complete UIA tree (including offscreen titles, enabled controls, pressed state, English range and scroll patterns), one runtime version, permission for same-integrity UIA, native input and DXGI desktop duplication. Use the same recorder DLL and runtime, OS image, defaults and physical machine for both sizes. Record CPU/GPU models, driver, display mode, OS patch, WebView, IME, tools, locale and defaults in a non-personal lab manifest. `machine` is a **random lab ID**, not a hostname, serial, user identifier or path.
- A reviewed Release `prompthub.exe` built from the full `commit` in [inventory.json](../inventory.json), with its matching helper/launcher and archived trusted SHA-256. Both recorder and scorer require the 40 lowercase hex digits to match the fixture manifest's `reference` exactly. Never take a newly calculated digest alone as proof of origin. Keep the same executable for both sizes. Exit all desktop, tray and helper owners first. Do not set app-root, debug or WebView environment overrides. Use a separate clean image for an installed-product check; this isolated reference is **not** one.

Run the safe checks above first. Keep `$archive` an existing private absolute directory outside any checkout, away from fixture roots. The examples expect paths and the reviewed lowercase hex digest from the offline manifest, never credentials. Do not enable session transcripts. Do not run the two captures in parallel.

```powershell
$exe = Read-Host 'Absolute path to the verified reference prompthub.exe'
$sha = Read-Host 'Approved SHA-256 of that executable'
$archive = Read-Host 'Absolute offline output directory for this pair'
$machine = [guid]::NewGuid().ToString('N')
$small = Join-Path $archive '25.jsonl'
$large = Join-Path $archive '10000.jsonl'
$fixture = python migration/native/fixtures/generate.py --size 25
if ($LASTEXITCODE) { throw 'Fixture verification failed' }
dotnet $recorder --disposable-release $exe $sha $fixture $machine $small
if ($LASTEXITCODE) { throw 'Invalid capture; do not resume' }
```

**Fully exit the product, including tray and IPC**, without terminating writes. Keep the terminal's `$machine` value for the next command. Cold means a new process on an unopened synthetic root, not a promise to purge filesystem, WebView or GPU caches. Keep the clean snapshot for the later matched comparison in the controlled lab, not in evidence. Never reuse the modified live root.

```powershell
$fixture = python migration/native/fixtures/generate.py --size 10000
if ($LASTEXITCODE) { throw 'Fixture verification failed' }
dotnet $recorder --disposable-release $exe $sha $fixture $machine $large
if ($LASTEXITCODE) { throw 'Invalid capture; do not resume' }
```

Fully exit again before disposing of disposable roots. The recorder only starts the reviewed executable. It requires the fresh generator's temporary-root shape, marker, pinned snapshot and closed file digest, rejects redirects/sidecars and sets `PROMPTHUB_TEST_APP_DATA_ROOT` **only in the child**. The host, unsigned fixture marker and operator inputs are not a security boundary. Do not accept arbitrary directories or another person's library. A failed command leaves any partial output and product open for orderly operator cleanup. Preserve failures privately. No retries, replacement samples, trace edits, outlier rejection or concatenation; a new attempt gets a new immutable set and must be described as such.

## What the recorder measures

`uia-sendinput-dxgi-v2` uses one QPC domain. Every event is identified by size, manifest action ID, run, ordinal and input tick. Native `SendInput` receives the tick as extra information; the timestamp is sampled at dispatch, not at an IPC response or UIA poll. It includes injection overhead; this is not a hardware keyboard-switch time. Click activation dispatches the button pair together. English search dispatches the declared virtual keys; IME dispatches real Pinyin keys and Space. The **last letter or Space** starts both the committed glyph and search clocks. Earlier keys and the mode toggle are unscored. The final value must match UIA exactly. The result timer includes the product's debounce. `favorite` selects the saved view and does not toggle a row's star.

Only `DXGI_OUTDUPL_FRAME_INFO.LastPresentTime` from the hardware output supplies presentation ticks. The capture thread ignores pointer-only updates, rejects accumulated frames and protected content, and maps a staging texture before releasing each frame. It retains SHA-256 fingerprints of the visible result region and footer plus the search text strip in RAM.

For startup and each non-scroll action, the recorder reads the desktop before launch or activation. For a warm action it waits 850 ms after dispatch before checking UIA. It verifies the ordered first page, total, range, empty state, layout, geometry and top anchor against the pinned action. After that check it calls `DwmFlush` and independently reads the desktop with GDI `CopyFromScreen`. It waits at least 250 ms, repeats the UIA check and takes another synchronized readback. DXGI remains active through both reads and drains pending updates before classification.

Both readbacks must agree on the result and, for searches, the committed text strip. The comparison uses RGB and tolerates up to two adjacent columns of caret movement in the strip. An unchanged source image, a missing expected footer change, a changed count with the wrong body, a regression after a match or a missing match by the first readback fails the capture. The **first matching DXGI presentation after input** determines each latency independently. Neither readback, the last DXGI frame alone, a query timestamp nor the UIA return time can supply a missing endpoint. This measures the OS-composited image, not scan-out completion. A timeout invalidates the run.

For each switch the first two UIA title rectangles must move from stacked to adjacent or back. Confirm visible edges at both destination prefixes and removal of at least half the old edges at both source prefixes between synchronized readbacks. A new hover color, toolbar state or footer cannot certify a switch. This additional rejection check is not OCR; review ambiguous glyphs and intermediate presentations separately.

Startup keeps the centered 1280×900 region in RAM until the result viewport is known (one baseline and up to 100 updates, no eviction). Record one separate launch-to-first-usable-page sample per size. Default 1200×800 and minimum 800×600 are client sizes. UIA records initial offset, fully contained row IDs and whether open, copy and favorite controls are enabled and on screen.

At both sizes `controls` records `visible` and `actionable` separately for search, list, grid, folder, tag and favorites. Search and both view buttons must be actionable. Leave the sidebar at its initial position: an offscreen item such as `export` at 800×600 is recorded as neither visible nor actionable. Restore 1200×800 before measurements. For an actual click the recorder scrolls an offscreen target into view via UIA before dispatch. It checks live visibility, enabled state and a clickable point inside the control and foreground client. Missing targets or unsupported required patterns block the action. Record selection, clipping, hover affordances and focus observations separately. This is not a screen-reader test.

Replay `cases` in pinned order. Verify the source page before activation. For `list-grid` use List → Grid; `grid-list` first selects Grid outside the timer, then activates List. Each times the target layout with its expected IDs and anchor. Reset by clearing search, selecting the unrestricted saved view, returning to list or returning to top, outside the timer. Run 0 is ten mandatory **unscored** actions per case. Runs 1–3 each contain 100 sequential actions per search, filter and switch direction. Scroll instead warms with ten one-second sweeps, then three independent continuous 10-second movements. Start at 50% via UIA, wheel over the sticky header, reverse every half-second or at the inner third and stay within 20–80%. Estimate pixel translation by matching nonflat scanlines across successive desktop images in a 550×390 moving strip; reject ambiguous matches, >64-pixel jumps, nonmoving or missing intervals over 100 ms, insufficient movement, unmatched wheel direction or endpoint drift. Stationary updates never earn fast samples: the gap to the next movement stays in the interval. Include the first complete interval crossing ten seconds.

**Limits:** The reference adapter supports only the legacy English, default-density presentation; the native adapter is separate. The frame classifier correlates exact visible pixels with a settled UIA tree; it is not per-frame semantic OCR. It cannot identify an intervening wrong offscreen row or every transient wrong same-count page before convergence. Ambiguous layout, caret, animation, unexpected selection/occlusion or a provider that hides rows must block operator acceptance; do not infer success or replace observations with expected IDs. Independently watch for stale pages, preedit searches and focus loss; keep cancellation and race runs separate. Check method equivalence on both renderers. The recorder cannot certify physical display behavior, a genuine IME configuration, binary provenance, or machine identity without the operator.

## Matched NSH capture (#43)

Use the **same reviewed recorder DLL**, hardware, display, power state, 60 Hz
session, 1200×800 logical client area, starting selection and offset, fixture
generator, warmups and run order as for the reference. Validate the archived
reference inputs and binaries before starting. Use a disposable Windows
account with permission for a real-time DXGI ETW session. Stage the exact
Release native executable and matching helper together. Never use a default
user profile or an installed production pair. Record approved lowercase
SHA-256 values independently, not by trusting a header in a trace.

```powershell
$build = Read-Host 'Full native commit'
$reference = '4223c27d85e8c1bfb6db522704b8c10c7ef28c08'
$native = Read-Host 'Disposable Release native executable'
$nativeSha = Read-Host 'Approved native executable SHA-256'
$helperSha = Read-Host 'Approved paired helper SHA-256'
$recorderSha = Read-Host 'Approved recorder DLL SHA-256'
if ((Get-FileHash $recorder -Algorithm SHA256).Hash -ne $recorderSha) { throw 'Recorder mismatch' }
foreach ($size in 25,10000) {
  $fixture = python -B migration/native/fixtures/generate.py --size $size
  if ($LASTEXITCODE) { throw 'Fixture failed' }
  $dest = Join-Path $archive "native-$size.jsonl"
  dotnet $recorder --disposable-native $native $nativeSha $helperSha $build $reference $fixture $machine $dest
  if ($LASTEXITCODE) { throw 'Discard the invalid set, not individual actions' }
}
```

Keep the product foreground, with no focused caret, pending work or animation
during idle capture. A DXGI presentation is not a desktop screenshot change.
Lost ETW events, partial observation or a foreground change cannot count as
zero presents. Preserve both raw sets outside Git. Use the independently
retained hashes for all four inputs, with a **new** output path:

```powershell
python -B migration/native/capture/compare.py `
  --reference-small $small $ref25Digest --reference-large $large $ref10000Digest `
  --native-small (Join-Path $archive 'native-25.jsonl') $native25Digest `
  --native-large (Join-Path $archive 'native-10000.jsonl') $native10000Digest `
  --reference-exe-sha256 $sha --native-exe-sha256 $nativeSha `
  --native-helper-sha256 $helperSha --recorder-sha256 $recorderSha `
  --native-commit $build --output (Join-Path $archive 'comparison.json')
```

Exit 2 rejects the inputs; 1 records a budget miss; 0 still requires operator
review. Never treat an existing output as a new receipt. Preserve failures.
On a miss, reproduce **separately**, one operation at a time, with symbols and
Windows Performance Recorder CPU sampling, scheduling and graphics events
in the isolated account. Align QPC endpoints for input, the 40 ms committed
search timer (not IME preedit), worker dispatch, `fetch_page` SQL/count and
mapping, `Screen::deliver`, row projection, GPUI layout and DXGI display.
Follow ready/wait intervals and overlapping branches in WPA; do not sum
concurrent spans or infer a database delay from an end-to-end percentile.
If stacks or endpoints are ambiguous, leave attribution unknown. Never
archive the ETL, stack strings or query parameters. Recheck each change on
the original uninstrumented pair and both sizes, without discarding outliers.

## Offline score and retention

```powershell
$out = Join-Path $archive 'windows-x86_64-release.json'
python -B migration/native/capture/score.py --exe-sha256 $sha --small $small --large $large --output $out
if ($LASTEXITCODE) { throw 'No usable reference' }
Get-FileHash -Algorithm SHA256 -Path $small,$large,$out
```

Use the same reviewed checkout and unchanged v1 fixture manifest bytes (including line endings). Each raw JSONL starts with a v2 environment/build header and ends with a mandatory completion record. Older recordings lack independent verification and cannot be scored. Startup and non-scroll actions carry `[presentTick, matchesPage, matchesGlyph]` frames and a `proof` tuple `[uiaCheckedTick, firstReadbackTick, confirmationTick]`. The scorer checks their order and stability interval. It cannot reconstruct the images. Scroll uses `[presentTick, offsetPx]` and `[wheelTick, direction]`.

No prompt bodies, screen images, user text, window titles, paths, process names, clipboard, credentials or signing material belong in an archive. The machine label must not encode personal data. Keep traces, packages, launcher, original manifests and operator observations in the controlled offline archive, never Git.

The scorer checks both datasets against their own manifest, build and matched environment. It rejects unknown fields, wrong IDs/order/layout/anchor/count, missing or extra rows, invalid warmups or trials and stale/nonmonotone observations. It computes nearest rank `ceil(0.95 × n)` over **pooled valid intervals or actions per case and size**, converting QPC ticks to ms (rank 285 of 300; never average runs or directions). Startup has no p95. This records a comparator, not a pass against native budgets. Creation is exclusive; never reuse an old output on failure. The summary includes each exact JSONL's immutable `sha256:<hex>` ID and SHA-256. Recheck both digests on clean retrieval; a digest binds bytes, not truth. Keep operator role, build provenance, review of invalid attempts, matched input/IME and physical presentation evidence and release-maintainer approval separate. Only after review may the maintainer link the sanitized result at `evidence/<exeSha256>/windows-x86_64-release.json` and update the evidence index. Preserve the unavailable attempt.

# Windows GPUI foreground replay

A build and a synthetic score do not qualify an installation. Use only [synthetic libraries](../fixtures/README.md).

## Safe checks (no desktop, app or database)

Run from the repository root. Python 3.12+ uses only the standard library. Building the separate x64 recorder requires an existing Windows .NET 10 SDK and Windows Desktop reference pack. Use a temporary directory **outside Git**. PowerShell:

```powershell
python -B -m unittest discover -s native/capture -v
$tools = Join-Path $env:TEMP ('ph-capture-' + [guid]::NewGuid().ToString('N'))
dotnet build native/capture/Recorder.csproj -c Release --artifacts-path $tools
if ($LASTEXITCODE) { throw 'Recorder build failed' }
$recorder = Join-Path $tools 'bin/Recorder/release/Recorder.dll'
dotnet $recorder self-test
if ($LASTEXITCODE) { throw 'Image classification failed' }
```

The Python tests use synthetic recordings; the recorder self-test checks in-memory images and UI observations. Neither establishes actual input, graphics, timings or accessibility.

## GPUI foreground replay v3 (#50 → #60)

`just dev`, other launch recipes,
and installer smoke checks are **not** timing inputs. Nothing here certifies a
working build, installation, first click or latency. This checkout bundles no paired timing evidence.
Follow the separate [Windows development replay](../README.md#windows-development-replay-68)
for resize, wheel, editing, restart and panel material checks. Never send
those inputs to the recorder or reuse one of its fixtures.

Run the safe build and `self-test` above from the checkout root. The additional
checks do not launch the product or record input. The fixture test uses only
fresh temporary SQLite databases (Python 3.12+ with FTS5).

```powershell
python -B -X utf8 native/fixtures/test_gpui.py
python -B -X utf8 native/capture/test_gpui_score.py
```

### Before a paired run

Use a release-maintainer-approved disposable, offline Windows x64 account or
VM on real graphics hardware. Use default English GPUI, English keyboard input with Caps Lock
off, no IME, 1200×800 client, 96 DPI, 60 Hz and no other foreground input.
Keep hardware, OS image, graphics driver, physical display, power settings,
machine ID, .NET, recorder DLL, fixture and plan fixed. Keep the operator's
lab manifest privately; the recorder reads the active power scheme, **not**
every effective power override. Do not change the user's OS settings. No
`PROMPTHUB_*` environment variables may be inherited.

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
  matching versions.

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
row or card the local workbench diagnostic matches the body, reading block,
Favorite and Copy by ID and synthetic title prefix. It checks the usage count
and separate action bounds. A remaining Edit or Info button fails. Actual opening
identity requires the separate attended replay, not a geometry observation.
The sealed v3 candidate still requires its historical three-action strip.
Ignore overscan and clipped items. Round the four physical edges for both
cached and live UIA bounds. Derive the Grid gutter from 16 logical units
at the verified window DPI. A scroll offset never changes the band stride.
The fixed fixtures contain only editable prompts. Only the exact baseline
source pinned in `gpui-v3.json` uses the earlier title bounds because that
build predates these measurement nodes.
The offline self-test also checks one through four columns, one result,
short final bands and clipped trailing controls. It does not alter the plan.

In the local workbench diagnostic only, the two historical command slots
become `commands-open` and `commands-back`. Click Commands in Library,
require the selected Commands tab, focused visible prompt lookup and real
Back to library, then click Back and require the original Library state.
Run one round trip and a four-click burst (two more trips). Match the live
hit chain, not just a rectangle. During local page bursts that use Back,
finish each intermediate read and the next live hit check strictly before
the scheduled down. If either is late, stop before sending another click.
Do not replay missing clicks or extend deadlines. Keep the sealed v3
modal targets and scores separate: these are not old palette timings.

For local workbench candidates, opening Settings requires **General & System**
to be selected and **Auto-save** to be visible. Each toggle must reach the
expected state with its own matching **Saved** receipt, both off and on.
A generic receipt, a stale opposite state or an unselected destination fails.
The sealed v3 checks retain the original General destination.

Locate **Back to library** by its live button ID and accessible name in
General & System and Appearance. Require enabled, fully visible bounds.
Check the hit chain at the measured center, including during a held press
or a remount. The resulting view must be Library. Do not reuse a historical
header coordinate.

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
the v3 scorer, an installed run or any latency gate.

### One launch, one new JSONL shard

Use separate, initially empty private shard directories outside Git and
outside the app, install and data directories. `$machine` is a random lab ID
shared by the pair, never a hostname. `$pins`, `$app`, `$shards` are absolute
paths; `$recorder` is the DLL built above. Fully exit all product and tray
owners between launches, without killing writes. For development only:

```powershell
$machine = [guid]::NewGuid().ToString('N') # once per lab pair
$size = 25 # repeat for 0 and 10000
$root = python -B -X utf8 native/fixtures/gpui.py --size $size
if ($LASTEXITCODE) { throw 'Synthetic fixture failed' }
$dest = Join-Path $shards ([guid]::NewGuid().ToString('N') + '.jsonl')
dotnet $recorder --gpui-v3 $pins $app $root $machine $dest
if ($LASTEXITCODE) { throw 'Keep failed shard and stop' }
```

The generator accepts no data path. It uses core's fresh v10 schema, FTS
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
`just package-windows` output, its independently approved `manifest.json`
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
python -B -X utf8 native/capture/gpui_score.py --size $size `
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

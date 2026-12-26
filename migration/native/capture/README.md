# Windows reference capture · v1

**Not a measurement.** No operator session or qualified sample set is bundled. An executable that compiles, synthetic tests, or a successful score alone does not qualify a reference. See the [reference build, profile, archive and retrieval procedure](../README.md) and [fixture contract](../fixtures/README.md). This tool does not change the product, invoke a debug hook, attach DevTools, set Windows preferences, or install anything.

## Safe checks (no desktop, app or database)

Run from the migration checkout root. Python 3.12+ uses only the standard library. Building the separate x64 recorder requires an existing Windows .NET 10 SDK and Windows Desktop reference pack. Use a temporary directory **outside Git**. PowerShell:

```powershell
python -B -m unittest discover -s migration/native/capture -p test_score.py -v
$tools = Join-Path $env:TEMP ('ph-capture-' + [guid]::NewGuid().ToString('N'))
dotnet build migration/native/capture/Recorder.csproj -c Release --artifacts-path $tools
if ($LASTEXITCODE) { throw 'Recorder build failed' }
$recorder = Join-Path $tools 'bin/Recorder/release/Recorder.dll'
dotnet $recorder self-test
if ($LASTEXITCODE) { throw 'Image classification failed' }
```

The first test suite constructs synthetic protocol objects in a private temporary directory and removes them. It rejects a wrong ID with the **right count and validity flag**, lost or stale frames, invalid warmups, substituted and out-of-order actions, mismatched environments, unrelated fields, boundary/idling and wrong-direction traces. It checks both switches and both datasets, separate cold startup, unscored warmups and pooled nearest rank. The recorder self-test uses only in-memory pixel arrays and page data. Neither test is evidence of actual input, graphics, timings or accessibility.

## Release operator only

Use a release-maintainer-approved **disposable account or VM**, real supported hardware graphics and an unlocked local interactive Windows x64 session. Remote desktop, a busy machine, an ordinary user's profile, unverified binaries, or an unavailable tool block the run. Do not reconfigure the user's machine. Use an offline controlled lab image with:

- One landscape display, fixed 60 Hz, 96 DPI (100%), at least 1280×900 and room for the whole centered window. Confirm the physical refresh rate, no VRR, no overlay, no notification, no masking/protected content and no other input. The program checks the nominal Windows mode, not a physical photodiode. Park the pointer outside the centered client before launch. Leave the window foreground and unobstructed.
- English UI, fresh default product settings and expanded navigation. Microsoft Pinyin (Simplified Chinese, HKL language 0804), English conversion mode initially, Shift toggles conversion, `zhongguo` + Space commits 中国 as first candidate. Verify the layout, candidate and return to English on the disposable image **before** recording. No Unicode injection, clipboard substitution, keyboard remapping or IME simulation. The operator records the observed IME and version separately.
- A current WebView2 providing Chromium's complete UIA tree (including offscreen titles, enabled controls, pressed state, English range and scroll patterns), one runtime version, permission for same-integrity UIA, native input and DXGI desktop duplication. Use the same recorder DLL and runtime, OS image, defaults and physical machine for both sizes. Record CPU/GPU models, driver, display mode, OS patch, WebView, IME, tools, locale and defaults in a non-personal lab manifest. `machine` is a **random lab ID**, not a hostname, serial, user identifier or path.
- A reviewed Release `prompthub.exe` built from `4223c27d85e8c1bfb6db522704b8c10c7ef28c08`, with its matching helper/launcher and archived trusted SHA-256. Never take a newly calculated digest alone as proof of origin. Keep the same executable for both sizes. Exit all desktop, tray and helper owners first. Do not set app-root, debug or WebView environment overrides. Use a separate clean image for an installed-product check; this isolated reference is **not** one.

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

`uia-sendinput-dxgi-v1` uses one QPC domain. Every event is identified by size, manifest action ID, run, ordinal and input tick. Native `SendInput` receives the tick as extra information; the timestamp is sampled at dispatch, not at an IPC response or UIA poll. It includes injection overhead; this is not a hardware keyboard-switch time. Click activation dispatches the button pair together. English search dispatches the declared virtual keys; IME dispatches real Pinyin keys and Space. The **last letter or Space** starts both the committed glyph and search clocks. Earlier keys and the mode toggle are unscored. The final value must match UIA exactly. The result timer includes the product's debounce. `favorite` selects the saved view and does not toggle a row's star.

The capture thread reads `DXGI_OUTDUPL_FRAME_INFO.LastPresentTime` from the hardware output. It ignores pointer-only updates and rejects accumulated frames or protected content during capture. It maps a staging texture before releasing the frame. A desktop update alone is **not** a successful result. The recorder retains the visible result region including the footer as an in-memory SHA-256 fingerprint and the search text strip in RAM. The post-action UIA read checks the full ordered first page, actual total and range, empty state, layout buttons, row geometry and top anchor against the pinned action. The first presented frame matching the checked terminal result region, and independently the committed search strip (allowing up to two adjacent columns for caret blinking), supply the timestamps. A regression after a match, an unexpected count with a different body, an unstable final state (<250 ms), a missing result or a lost input fails the capture. The observation window is 850 ms plus readback; a timeout is **not** a capped latency. The input-to-display endpoint is the OS-composited desktop image, not scan-out completion, a query timestamp, or the time UIA returned.

Before launch the centered 1280×900 region is retained transiently in RAM (100-update limit; no eviction) until the result viewport is known. Startup is one separate launch-to-first-usable-page sample per size. Default 1200×800 and minimum 800×600 are client sizes; UIA records initial offset, fully contained row IDs and whether open, copy and favorite controls are enabled and on screen. Record selection, clipping/hover affordances and focus observations separately; this is not a screen-reader test. Restore 1200×800 before measurements.

Replay `cases` in pinned order. Verify the source page before activation. For `list-grid` use List → Grid; `grid-list` first selects Grid outside the timer, then activates List. Each times the target layout with its expected IDs and anchor. Reset by clearing search, selecting the unrestricted saved view, returning to list or returning to top, outside the timer. Run 0 is ten mandatory **unscored** actions per case. Runs 1–3 each contain 100 sequential actions per search, filter and switch direction. Scroll instead warms with ten one-second sweeps, then three independent continuous 10-second movements. Start at 50% via UIA, wheel over the sticky header, reverse every half-second or at the inner third and stay within 20–80%. Estimate pixel translation by matching nonflat scanlines across successive desktop images in a 550×390 moving strip; reject ambiguous matches, >64-pixel jumps, nonmoving or missing intervals over 100 ms, insufficient movement, unmatched wheel direction or endpoint drift. Stationary updates never earn fast samples: the gap to the next movement stays in the interval. Include the first complete interval crossing ten seconds.

**Limits:** Only this legacy English, default-density presentation is supported. The frame classifier correlates exact visible pixels with a settled UIA tree; it is not per-frame semantic OCR. It cannot identify an intervening wrong offscreen row or every transient wrong same-count page before convergence. Ambiguous layout, caret, animation, unexpected selection/occlusion or a provider that hides rows must block operator acceptance; do not infer success or replace observations with expected IDs. Independently watch for stale pages, preedit searches and focus loss; keep cancellation and race runs separate. A different renderer needs its own observed UIA adapter and method-equivalence check, not a bypass. The recorder cannot certify physical display behavior, a genuine IME configuration, binary provenance, or machine identity without the operator.

## Offline score and retention

```powershell
$out = Join-Path $archive 'windows-x86_64-release.json'
python -B migration/native/capture/score.py --exe-sha256 $sha --small $small --large $large --output $out
if ($LASTEXITCODE) { throw 'No usable reference' }
Get-FileHash -Algorithm SHA256 -Path $small,$large,$out
```

Use the same reviewed checkout and unchanged manifest bytes (including line endings). Each raw JSONL starts with a versioned environment/build header and ends with a mandatory completion record. Action rows contain only synthetic IDs, page state, validity/drop status, event keys and QPC ticks. Frame tuples are `[presentTick, matchesPage, matchesGlyph]`; scroll uses `[presentTick, offsetPx]` and `[wheelTick, direction]`. No prompt bodies, screen images, user text, window titles, paths, process names, clipboard, credentials or signing material belong in an archive. The machine label must not encode personal data. Keep traces, packages, launcher, original manifests and operator observations in the controlled offline archive, never Git.

The scorer checks both datasets against their own manifest, build and matched environment. It rejects unknown fields, wrong IDs/order/layout/anchor/count, missing or extra rows, invalid warmups or trials and stale/nonmonotone observations. It computes nearest rank `ceil(0.95 × n)` over **pooled valid intervals or actions per case and size**, converting QPC ticks to ms (rank 285 of 300; never average runs or directions). Startup has no p95. This records a comparator, not a pass against native budgets. Creation is exclusive; never reuse an old output on failure. The summary includes each exact JSONL's immutable `sha256:<hex>` ID and SHA-256. Recheck both digests on clean retrieval; a digest binds bytes, not truth. Keep operator role, build provenance, review of invalid attempts, matched input/IME and physical presentation evidence and release-maintainer approval separate. Only after review may the maintainer link the sanitized result at `evidence/<exeSha256>/windows-x86_64-release.json` and update the evidence index. Preserve the unavailable attempt.

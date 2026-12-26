# Native signed updates · #42

This is the Windows x86-64 **disposable pair** adapter. It is not NSIS, MSI, a production service or installer qualification. The ordinary build has no update authority. In Settings → Updates it shows the installed version, OS and architecture and explains why checking is unavailable. No requests are automatic.

## Release contract

The stable `prompthub-start.exe` supervisor and each managed native executable must be built for the same trust domain. Cargo's immutable build inputs are `PROMPTHUB_UPDATE_TARGET=windows-x86_64-pair-v1`, `PROMPTHUB_UPDATE_HOST` (lowercase ASCII DNS name only) and `PROMPTHUB_UPDATE_KEY` (hex-encoded 32-byte Ed25519 public key). No production values are provided. Missing, invalid, placeholder, example or unsupported inputs, a test data override in an ordinary build, or an unmanaged executable do not enable checking. User preferences select only `stable` or `preview`; the UI, server, Tauri config and runtime environment cannot set a key. Key replacement requires independently trusted deployment of the application and supervisor.

A check fetches `https://<host>/v1/windows-x86_64-pair-v1/<channel>.phs` and a requested download fetches `<sha256>.phu` in that same directory. Use the shared public-only DNS-pinned Rustls client, a 30-second request timeout, no user credentials, no private-network exceptions and no redirects, even to the same origin. Accept only HTTP 200. Test builds have **no HTTP transport**: `update-fixture` selects a separate public key (`PROMPTHUB_FIXTURE_KEY`) and fixed absolute `PROMPTHUB_FIXTURE_ROOT` at build time. The supervisor and desktop require the fixture tree and its `app` override. Only `feed/` under that tree supplies release files. No production key, filesystem feed in a normal build or remote trust bootstrap is needed.

* `.phs` is at most 16 KiB: 64 raw Ed25519 signature bytes followed by the exact UTF-8 JSON bytes that were signed. No JSON reserialization or prehash. `ed25519-dalek = 3.0.0` (`verify_strict`, without legacy compatibility) verifies before parsing. Unknown fields and duplicate members fail. See `manifest` and `envelope` in [replay.mjs](replay.mjs) for machine-readable examples.
* The signed fields are `app` (`com.prompthub.desktop`), `version` (canonical SemVer without build metadata), `channel`, `os` (`windows`), `arch` (`x86_64`), `package` (`windows-x86_64-pair-v1`), `protocol` (1), `size`, `sha256` and `parts`. Stable excludes prereleases. Equal precedence means no update; older versions are rejected. Only a strictly newer release can activate.
* `.phu` is **exactly** the concatenation of three files, at most 512 MiB. Each element of `parts` binds `role`, `version`, `size` (positive bytes) and `sha256` (64 lowercase hexadecimal characters). The fixed mappings in order are `desktop` → `prompthub-native.exe`, `helper` → `prompthub-helper.exe` and `launcher` → `invoke.py` (at most 1 MiB). All versions must match. No archive paths, decompressor, shell commands or arbitrary package URLs are accepted. A transfer reaching 100% does not authorize installation.
* Verify the aggregate and individual lengths and SHA-256 hashes on disk. Before execution inspect the two signed x86-64 PE images' `.phid` sections for `desktop:<version>` and `helper:<version>` and the signed launcher's unique `HELPER_VERSION` assignment. Neither binary is run to identify a rejected candidate. Do not replace a user-installed skill. Explicitly select the launcher from the same verified slot as the helper.

Each immutable slot is addressed by the SHA-256 of `release.phs`, stored alongside those three files. Stage on the same volume, then recheck the exact address and pin ordinary files through selection and launch. `current.json` is the single atomic selection for the entire set. An install request alone does nothing: the supervisor waits for the desktop's explicit restart exit after the guarded shutdown, tray/IPC teardown and process exit. It requires the same root's exclusive owner lock, verifies both releases and publishes a trial selection with the previous address in the same atomic replace. A child acknowledges after opening the library, binding IPC and loading Settings. A failed launch or interrupted trial restores the verified prior selection; if the supervisor itself dies, run it again after full exit. If ownership or verification is uncertain, stop. Never recover software by replacing the library. Retain both complete slots.

## Isolated Windows replay

Use Windows x86-64, Node 24+, Python 3, Rust 1.90.0 (helper), Rust 1.100.1 (native), MSVC and a populated locked Cargo cache. From the migration checkout run:

```powershell
node migration/native/update/replay.mjs prepare
```

Run this from the checkout or its standalone export. The replay uses Python 3.11+ to project the locked core/helper workspace offline. It takes the tray icon from the native assets; no Tauri source or build is needed.

The last line gives a fresh temporary directory outside Git. Keep the path private. `prepare` generates a fresh Ed25519 key pair with Node crypto. The private key is process-local, never passed to Cargo or saved. Only the public key and isolated root are compiled into the fixture. The script copies source and locks, increments the patch version **in the copy**, builds both actual Release desktops and helpers offline, and selects matching copies of the protocol-v1 launcher. Compiler artifacts are isolated under `native/target/update-replay` and `target/update-replay`; never package them. A second run generates a different key and directory.

The automatically run Rust replay checks no update, wrong signer, invalid JSON, wrong target, downgrade, attempted key substitution, truncation, tampering, part swaps and correctly signed but mismatched desktop/helper/launcher bytes. It checks a live owner refusal, post-verification file replacement, Windows denial of atomic publication, successful selection of the new slot, actual launcher/helper probes, same-root reads and recovery after interruption before startup acknowledgement. It returns to the original version before handing over to the window operator. This part does not drive a window.

For a negative window check, run `node migration/native/update/replay.mjs select $r <case>` **between** requests. Choose `same`, `signature`, `malformed`, `target`, `downgrade`, `untrusted-key`, `interrupted`, `swapped`, `tampered`, `mixed`, `launcher` or `desktop`. Use Stable and check again. Invalid metadata must stop before Download. An invalid download must never show Install. Restore `select $r valid` before the upgrade. This switches only the disposable source data, never application trust.

Set `$r` to that private temporary path. In one terminal start the stable supervisor (it waits through restarts); use another for probes:

```powershell
node migration/native/update/replay.mjs start $r
node migration/native/update/replay.mjs probe $r online
```

1. Wait for `owner.json` with the ready desktop PID and version. The first online probe creates one synthetic Prompt and privately retains its receipt. Subsequent probes read the same row and check the selected launcher's reported protocol, helper version and mode. Do not repeat a write with an uncertain receipt.
2. Close with Ask → Hide to tray. Repeat the online probe while hidden. The owner and `current.json` must not change. A second `start` restores that same owner. Test tray Exit, wait for the supervisor to exit, run `probe $r offline`, then `start $r` again. Inspect the ordinary, unmanaged build separately: Updates must be unavailable.
3. In Settings → Updates, select Stable, **Check for updates**, **Download and verify**, then **Install and restart** only after verification. Watch for the new owner PID and next version. Confirm the same-root online probe and check again for no update. Quit fully and run the offline probe again. Record actual observed window and tray results separately from the programmatic checks.
4. After both processes exit and all helper work stops, run `node migration/native/update/replay.mjs clean $r`. This removes only the marked fixture directory, including test artifacts, generated data and vectors. Do not export a raw path, Prompt, key or screenshot as evidence. Keep only build digests, versions, target, check outcomes and outstanding qualifications.

For #44–46 repeat accepted and rejected upgrades, interruption, owner arbitration, same-root reads/writes, full exit and app-only restoration against **each real installed format**, with its own verified target mapping and platform activation adapter. Check discovery outside the checkout without either test override in a disposable OS account. Keep Tauri fallback sets and matching launchers. Do not count this Windows pair exercise as an installed test or authorize delivery to users.

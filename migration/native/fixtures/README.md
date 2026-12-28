# Legacy library fixtures · v1

For [#19](https://github.com/bahayonghang/PromptHub/issues/19), use a Git checkout containing `4223c27d85e8c1bfb6db522704b8c10c7ef28c08`, Python 3.12+ with SQLite, Git, rustup toolchain `1.90.0`, and the legacy Tauri development prerequisites. Run from the repository root:

```sh
python migration/native/fixtures/test_fixtures.py
python migration/native/fixtures/generate.py --check
python migration/native/fixtures/generate.py --size 25
python migration/native/fixtures/generate.py --size 10000
```

The test invokes `--check`; use the second command alone for its JSON digest report. Each check creates **two independent roots per size**, compares every action and logical digest with [25.json](v1/25.json) and [10000.json](v1/10000.json), then removes all four. A size command retains just one checked root and prints its absolute path for the local capture operator. It never accepts an existing database or output location. Keep the system temporary directory outside Git. The cold Cargo dependency compile is not part of any measurement.

Use only a disposable account or VM. Pass that exact fresh base to the isolated desktop as `PROMPTHUB_TEST_APP_DATA_ROOT`; it contains `data/prompthub.db` and `fixture.json` only. Before first launch, match the marker's version, size, schema, seed and `snapshotSha256` to the pinned manifest, and `databaseSha256` to the **closed** file. Reject sidecars, redirects, links or extra files. Use a fresh copy of the same unopened snapshot for each comparator. Never redirect a live library, reuse a capture root as a seed, commit generated files, or publish paths. Dispose of generated roots only after the owner exits. This generator launches neither shell nor helper and produces no timing or UI evidence.

## Separate GPUI v3 fixtures

For the [GPUI foreground recorder](../capture/README.md#gpui-foreground-replay-v3-50--60),
run `python -B -X utf8 migration/native/fixtures/test_gpui.py` for disposable
checks or `python -B -X utf8 migration/native/fixtures/gpui.py --size 25`
for one retained synthetic root. Sizes 0, 25 and 10000 use the frozen
[plan](../capture/gpui-v3.json), not the legacy manifests. Its `querySteps`
defines the first ID and stride for each ordered result (`0` means empty).
The generator checks SQLite and FTS counts, ordered page IDs and the pinned
logical snapshot before retaining a root. Never reuse a launched root.

## What is pinned

Each manifest records the full reference commit, command, seed, schema and `generatorSha256`: SHA-256 over the concatenated UTF-8 source of `generate.py`, then `native_fixture.rs`, with LF line endings. For repeated local runs you may set `CARGO_TARGET_DIR` to a dedicated cache in a private temporary directory outside Git. Otherwise the temporary build is discarded.

`generate.py` unpacks the legacy `src-tauri` and skill examples from the reference commit into a disposable build tree. It adds only `native_fixture.rs` as a focused `cargo +1.90.0 test --locked --test native_fixture` target. That target uses the unchanged `storage::init_schema`, `storage::fts::init_fts`, `security` and `prompt::search_secure` functions. Synthetic bulk inserts have fixed Prompt and revision IDs, dates and parent relationships. No other database is opened. The seed is the newest UTC timestamp in milliseconds. Each group of six shares `updated_at`; reverse insertion makes implicit row order disagree with the required ID tie-break, including across the 50-item boundary.

The schema is v8. Private records and their revisions have real encrypted content; a random, disposable password is used once for a lock/unlock round trip, then discarded. The fixture ends locked and is not for manual unlock testing. Never pin salts, nonces, keys or verifier bytes. `snapshotSha256` hashes UTF-8 `v1:8:<seed>` followed by `folders`, `prompts`, `prompt_versions` in that order, each table name followed by its rows sorted by ID. Every header and row ends in LF. Rows are compact JSON arrays in schema column order, with authenticated decryption in memory only. These are all seeded domain rows. Randomized security metadata, physical SQLite layout and derived FTS storage are excluded. The closed file hash is installation-specific, **not** the logical comparator.

For a reviewed new version, `--propose` prints both candidate manifests only after two matching generations. It cannot update the pins, authorize capture, or retain a database. Keep an existing baseline immutable; review changed inputs and outcomes together under a new version.

## Replay

Use the exact `cases[].actions[]` order and `input` in the size manifest. Each `id` identifies a step within that dataset. `startup` is the initial unfiltered list at offset zero, sorted by `updatedAt` descending, ID ascending. Type the entire English value or commit the specified `ime` value using the real Chinese IME and its `pinyin` keys. In particular, `nohi` matches one record before the final `t` produces zero. `folder` selects the top-level Studio folder itself, not descendants. `tag` selects exact `export`, not `exported`. `favorite` selects the Favorites saved view; it never mutates a Prompt.

`expected.pageIds` is the complete ordered first page (limit 50), not just visible rows. `total` counts all matching rows. Anchor is the first page ID or null for an empty page. UI Automation can recover IDs from the `PH` plus five digits and a space at the start of each title. `layout` requires a presented list or grid with the expected IDs and top anchor. `scroll` means continuous movement in the middle of the list without crossing a page; the page anchor is not a moving viewport coordinate.

Cold startup is separate. For repeated interactions, reach and verify the penultimate state before the final action. Reset outside the timed interval by clearing the search, selecting All Prompts, restoring the source layout or scrolling back to the top, as appropriate. Verify the source again. The grid-to-list case includes an untimed list-to-grid setup. Do not treat setup, reset or any rejected sample as a successful scored action.

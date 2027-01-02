# Testing

## How to run

```sh
cargo test --workspace                 # everything, all crates
cargo test --workspace --no-fail-fast  # keep going after a failure (what CI uses)
cargo test -p rustidrive-encryption    # one crate
cargo test -p rustidrive-encryption modified_chunk_is_rejected   # one test
cargo build --workspace --all-targets  # compile tests without running
```

No Telegram account, network access or special environment is needed: every
test uses in-memory or temporary-directory providers and a temporary SQLite
database. The whole suite runs in seconds apart from Argon2id tests, which each
derive a 64 MiB key.

## Organisation

Tests are unit tests in the same file as the code (`#[cfg(test)] mod tests`
at the bottom of each module), with a few integration-style tests in the
engine modules that drive several crates together. There is currently no
`tests/` integration directory with content (the top-level `tests/` folder is
empty) and no tests in `src-tauri`; the shell is thin and its logic lives in
the crates.

The frontend (`frontend/`) has **no unit tests yet**: there is no test runner
in `frontend/package.json` and no `*.test.*` files. The only automated check it
gets is type checking, because `npm run build` runs `tsc && vite build` and
`tsconfig.json` has `strict` on. Adding a runner (Vitest with Testing Library)
and tests for the explorer selection, IPC wrappers and settings forms is an
open item.

### Mock providers

- **`MemoryProvider`** (`rustidrive_storage-engine::memory`): stores parts in
  a `HashMap`. Used wherever a test needs a provider without touching disk.
- **`LocalProvider`** (`rustidrive_storage_engine::local`): stores parts as
  files under a directory (the app also uses it as the default "Local" mode
  before Telegram sign-in). Used to test ranged reads and resume across
  process-like boundaries.
- A throttling wrapper and a `RateLimiter` in `transfer-engine` let tests
  exercise bandwidth limits without sleeping for real time.

Both implement the `StorageProvider` trait exactly as `TelegramProvider`
does, which is why the engines can be tested without Telegram.

## Key tests by crate

| Crate | Count | Tests worth knowing |
|---|---|---|
| `app-core` | 16 | `atomic_write_replaces_existing_file`, `redacts_api_hash`, `redacts_phone_numbers`, `redacts_github_tokens`, `secret_string_never_prints`, `is_newer_ignores_prereleases_for_stable`, `device_id_is_stable_across_loads` |
| `encryption` | 25 | `create_unlock_roundtrip`, `wrong_password_is_rejected`, `tampered_wrapped_key_is_rejected`, `change_password_keeps_master_key`, `master_key_never_prints`, `modified_chunk_is_rejected`, `wrong_key_is_rejected`, `range_reads_match_plaintext`, `header_roundtrip`, `rejects_bad_magic_and_version`, `ciphertext_len_matches_encrypt_bytes`, `blind_index_is_deterministic_and_case_insensitive` |
| `storage-engine` | 12 | `stream_roundtrip_and_tags`, `short_read_leaves_no_blob`, `plans_parts_within_limit`, `range_mapping_spans_parts`, `validation_detects_gaps`, `plain_upload_download_and_range`, `encrypted_upload_spans_parts_and_resumes`, `resume_skips_confirmed_parts`, `range_and_corruption` |
| `telegram-provider` | 10 | `phone_validation`, `api_credential_shape_is_checked_before_network`, `resume_state_roundtrip`, `limits_match_documented_values`, `chunk_plan_has_no_empty_tail`, `parses_flood_wait`, `gate_opens_after_wait`. All of these are offline; none opens a connection |
| `metadata-store` | 12 | `duplicate_names_are_rejected_case_insensitively`, `delete_is_a_tombstone_and_purge_removes_it`, `move_refuses_self_ancestry_and_clashes`, `integrity_check_reports_orphans`, `newer_schema_is_refused`, `analytics_and_cache` |
| `sync-engine` | 16 | `remote_only_change_is_applied`, `local_only_change_is_published`, `concurrent_edits_create_conflict_copy`, `remote_deletion_wins_when_local_unchanged`, `modification_beats_deletion`, `deletion_without_tombstone_never_removes_local`, `two_devices_converge`, `rebuild_from_remote_recovers_index`, `encrypted_index_requires_unlocked_vault`, `signature_covers_content_and_mtime_but_not_favorites` |
| `transfer-engine` | 8 | `upload_folder_tree_then_download`, `duplicate_uploads_are_skipped`, `download_never_overwrites`, `cancel_marks_not_complete`, `throttled_provider_roundtrips`, `unlimited_passes_immediately` |
| `cache-engine` | 6 | `evicts_oldest_first`, `protects_pinned_and_dirty`, `fetch_caches_and_reads_ranges`, `encrypted_cache_roundtrips`, `verify_removes_corrupt_entries` |
| `filesystem` | 6 | `mkdir_list_create_write_release_read`, `rename_and_remove_with_tombstone`, `duplicate_create_is_rejected`, `paths_convert`, `errors_map_to_ntstatus`. These run against `DriveBackend` directly; the FUSE and WinFsp adapters themselves are not exercised in CI |
| `update-engine` | 7 | `trusted_url_rules`, `selects_setup_not_portable`, `newer_release_is_offered_and_older_is_not`, `prerelease_and_untrusted_asset_are_rejected`, `pe_header_and_size_checks`, `download_refuses_untrusted_url_without_network` |
| `platform` | 4 | `flags`, `exe_exists`, `toggle_roundtrip`, `power_state_does_not_panic` |
| `thumbnail-engine` | 3 | `generates_bounded_jpeg`, `refuses_garbage_and_oversized`, `refuses_dimension_bomb_header` |
| `diagnostics` | 1 | `report_redacts_and_renders` |

Total: 126 tests.

## Live Telegram tests (optional, manual)

There are currently **no tests in the tree that contact Telegram**, and CI
never will. If you add one, keep it out of the default run:

- Mark it `#[ignore]` so `cargo test --workspace` skips it.
- Read credentials from the environment so the test never depends on a saved
  settings file: `RUSTIDRIVE_API_ID` (integer) and `RUSTIDRIVE_API_HASH` (32
  hex characters). Skip, do not fail, when either is unset. (The app itself
  takes `api_hash` from Settings; the environment variable is only an
  override and the natural channel for tests.)
- Use a dedicated test account and a channel whose name includes `test`, and
  delete what you upload.
- Run explicitly: `cargo test -p rustidrive-telegram-provider -- --ignored`.

Never commit a session file, a real `api_hash` or a phone number.

## Benchmarks

RustiDrive has **no benchmarks yet**. No crate depends on `criterion` and no
`benches/` directory exists yet; adding criterion benchmarks for encryption
throughput, cache eviction and manifest planning is on the roadmap.

## CI matrix

`ci.yml` runs on pushes to `main` and on pull requests:

1. `version-sync` (Windows): `node scripts/check-version.mjs`.
2. `frontend` (Windows): `npm ci` and `npm run build`.
3. `rust` (Windows): `cargo check --all-targets` per crate, then
   `cargo build --workspace --all-targets` and `cargo test --workspace
   --no-fail-fast`.

The release workflow (`windows-ci.yml`) runs the same test suite before
building on a `v*` tag. Windows is the only CI platform.
Every CI job first builds the frontend with `npm ci --prefix frontend` and
`npm run build --prefix frontend`, which is also the frontend's type check.
See [BUILD.md](BUILD.md).

## Writing a new test

- Prefer `MemoryProvider` and `tempfile::tempdir()` over fixtures on disk.
- Test the failure paths: tampering, truncation, duplicate names, newer
  schema, untrusted URLs. Most of the security value in this codebase comes
  from those tests.
- For anything that touches secrets, assert through the public API that the
  value does not appear in `Debug` output, logs or the diagnostics report.
- Keep Argon2id-based tests to a minimum; each one costs 64 MiB and a noticeable
  fraction of a second.

## UI preview and screenshots

`scripts/ui-preview/preview.mjs` serves the built frontend (`frontend/dist`) with a mocked
Tauri IPC bridge (`scripts/ui-preview/mock.js`), opens it in a headless browser, walks every
page and writes a screenshot per page. It fails on page errors or on any command the mock
does not know, so it doubles as a smoke test for the UI.

```sh
npm ci --prefix frontend && npm run build --prefix frontend
node scripts/ui-preview/preview.mjs                 # dark theme, docs/screenshots/
node scripts/ui-preview/preview.mjs --light         # light theme
```

The mock returns sample data only; it never contacts Telegram. The backend itself is covered
by the Rust unit and integration tests.

# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

Cargo.toml says 0.4.3; not yet published to crates.io.

### Added

- **ingress** (feature `ingress`) - the ingress filter for
  `canister_inspect_message`: a `Rule` for each method (`NotIngress`,
  `Operator`, `SignedIn(max)`, `Member(max)`, `Query(max)`, `Open(max)`,
  `Inspect`), a `Filter` trait for the canister's operators and its answers
  on standing, `take` and `inspect_message` to run it, `http_request_less_body`
  to read an `http_request_update` without copying its body, and
  `against_did` / `stale` to hold the rules to a `.did` in tests.
- **icrc21** (feature `icrc21`) - ICRC-21 consent messages and the ICRC-10
  standards list: the types, `consent_message` over a canister's
  descriptions (a method none describes is refused), and character-counted
  wrapping for line displays.

## [0.4.2] - 2026-11-16

No API changes. Canisters using the `candle` or `text-generation` features
should read the first item.

### Documentation

- **candle / text-generation** - README: candle-core 0.11.1 does not build
  for `wasm32-unknown-unknown` with the custom getrandom backend unless
  getrandom 0.4 is patched (zip 9 enables getrandom's `wasm_js` feature, and
  stock getrandom 0.4.3 does not compile with both). The note gives the
  `[patch.crates-io]` entry and the alternative of holding candle at 0.11.0.
- `SECURITY.md`: where to report a vulnerability, what is in scope, and how
  a fix ships. The README has a Reporting section pointing at it.

### Dependencies and tooling

- Cargo.lock: candle 0.11.1 (zip 9.6.0, built against the patched getrandom
  0.4.3), candid 0.10.40, serde 1.0.229, serde_json 1.0.154, thiserror
  2.0.21.
- CI: `actions/checkout` v7. Dependabot no longer proposes changes to the
  `dtolnay/rust-toolchain` refs or to the patched getrandom.

## [0.4.1] - 2026-09-26

### Fixed

- **model_server** - `generate_model_endpoints!` emitted `$crate::...` paths
  in endpoint signatures. `ic_cdk::export_candid!` re-parses stringified
  signatures and cannot parse `$crate`, so any canister using the macro
  together with `export_candid!` failed to compile with "proc macro
  panicked". The request/response types are now bound to local type aliases
  (as the telemetry macro already did). Invoke `export_candid!` in the same
  module as the macro.
- New integration test `tests/candid_export.rs` expands all four
  endpoint macros at a crate root and runs `export_candid!` over them, so
  this class of bug is caught in CI.

### Documentation

- The README upgrade-persistence example kept its bytes in a `thread_local`,
  which an upgrade wipes; it now writes to stable memory like the example
  canister. Added README coverage for gateway streaming and the ML modules,
  completed the reference tables and macro arms, and added a Development
  section mirroring CI.
- Doc examples are now compiled: 46 doctests run (pure helpers execute,
  canister-shaped examples are `no_run`), down from 45 ignored. Public items
  must be documented (`#![warn(missing_docs)]`, enforced by clippy in CI).
- `STORAGE_EXAMPLES.md`: fixed a `load_candid` turbofish that did not
  compile and removed the duplicate API table.

## [0.4.0] - 2026-09-25

Hardening release. Fixes nondeterministic routing and invalid error JSON in
`http`, stops `storage::exists` from copying whole values out of stable memory,
prevents admin lockout in `auth`, adds a global upload cap in `large_objects`,
and makes the endpoint macros self-contained so consumers no longer need a
direct `canistergeek_ic_rust` dependency. Contains breaking changes — see below.

### Fixed

- **http** - `Router` matched pattern routes by iterating a `HashMap`, so when
  two patterns matched one path the winner depended on hash order. Routes are
  now kept in registration order: exact match first, then patterns in the
  order they were added. Re-registering a method/path replaces the handler in
  place.
- **http** - `error_response` hand-rolled its JSON escaping and produced
  invalid JSON for control characters other than `\n`, `\r`, `\t`. The body
  is now built with `serde_json`.
- **storage** - `exists` called `get` and discarded the value, copying the
  entire entry out of stable memory (a full read for a model-weight blob).
  `StorageRegistry` gained `contains_key` (default impl via `get`; overridden
  for `StableBTreeMap`) and `exists` uses it.
- **text_generation** - `generate_autoregressive` reported `MaxTokens` when
  the final generated token was EOS, and `max_tokens: 0` still generated one
  token. EOS is now checked after every token and `max_tokens: 0` returns an
  empty response. The instruction budget is exposed as `INSTRUCTION_LIMIT`.
- **text_generation** - `tokenizers::find_eos_token` returned `0` as a
  "not found" sentinel, but `0` is a real token id in most vocabularies. It now
  returns `Option<u32>`.
- **large_objects** - Empty appends (and `load_to_buffer` with empty data) no
  longer create a per-owner entry, and `remove_parallel_chunk` drops the
  owner's map when it empties, so buffers from one-off callers do not
  accumulate.
- **macros** - `generate_upload_endpoints!` and `generate_model_endpoints!`
  used `#[cfg(feature = "telemetry")]` inside their bodies, which Rust
  evaluates against the *consumer* crate's features. Telemetry calls in the
  generated endpoints were silently compiled out unless the consumer also
  declared a feature named `telemetry`. The macros now go through
  `#[doc(hidden)]` shims resolved in this crate.
- **docs** - `cargo doc` no longer fails with `-D warnings` when feature-gated
  modules are disabled (the crate docs linked to them unconditionally).

### Changed (breaking)

- **auth** - `remove_principal` (and the generated `deauthorize_principal`)
  refuse to remove the last authorized principal (`AuthError::LastPrincipal`),
  since an empty allowlist locks every guarded endpoint until the next
  upgrade. `Auth::remove_principal` now returns `bool`; `Auth::len` and
  `Auth::is_empty` were added. `deauthorize_principal` returns
  `Result<String, String>` instead of folding errors into a `String`, and
  removing a principal that was not in the allowlist succeeds with a message
  saying so rather than claiming a removal.
- **storage** - `StorageRegistry::get`/`remove` take `&str` instead of
  `&String`. Custom implementors must update their signatures.
- **large_objects** - New cap on bytes buffered across *all* owners
  (`DEFAULT_MAX_TOTAL_BYTES` = 2 GiB, `set_max_total_bytes`,
  `max_total_bytes`, `total_buffered_bytes_all_owners`); a per-owner cap alone
  cannot protect the heap because principals are free to mint. The per-owner
  default drops from 2 GiB to 1 GiB (`Vec` doubling made the old value
  unreachable on a 4 GiB heap). The `storage_key_exists` and
  `get_storage_size` endpoints generated by `generate_upload_endpoints!` are
  now guarded, since they exposed arbitrary registry keys.
- **model_server** - `generate_model_endpoints!` no longer hardcodes the
  crate name in guard strings (it defines a local `__model_admin_guard`, so a
  renamed dependency works), no longer emits a `use` at the call site, and
  accepts an optional `generate_guard: "fn_name"` argument to guard the
  `generate` endpoint. Without it inference remains public, which is now
  called out in the docs. `EmptyResult` was removed; `setup_model` and
  `reset_generation` return `Result<(), String>` (identical on the Candid
  wire). `InferenceResponse::failure` was added.
- **telemetry** - `export_telemetry_endpoints!` references Canistergeek types
  through the new `telemetry::canistergeek_ic_rust` re-export, so consumers no
  longer need a direct dependency on that crate (the example canister's was
  removed). Because `ic_cdk::export_candid!` re-parses endpoint signatures,
  the macro binds those types to local aliases; invoke `export_candid!` in the
  same module as the macro.

- **http** - `HttpMethod` implements `FromStr` (parse with `str::parse`;
  unknown methods yield `HttpError::MethodNotAllowed`) and is `Copy`. The
  inherent `HttpMethod::from_str` returning `Option` was removed.
  `extract_bearer_token` now matches the `Bearer` scheme case-insensitively
  and trims the token.
- **telemetry** - `MonitoringAuth` was removed; the monitoring allowlist is an
  [`auth::Auth`] internally and the module-level functions are unchanged.
- **features** - `candle` no longer implies `storage`. Enable `storage`
  explicitly when using `model_server` (which needs both).
- **text_generation** - The `tokenizers` helper module was renamed to
  `tokenizer` so a glob import of the prelude no longer shadows the
  `tokenizers` crate.

### Removed

- Dead API with no callers: `auth::check`, `auth::ensure_authorized`,
  `telemetry::TelemetryError`/`TelemetryResult` (never constructed),
  `telemetry::save_principals_to_bytes` (superseded by `save_to_bytes`),
  and `text_generation::StopReason::Error` (generation returns `Err` instead).

### Internal

- `intercanister` call variants share one execute-and-decode helper;
  `telemetry` log levels share one formatter; `large_objects` consolidation
  and `get_parallel_data` share one ordered-concatenation helper (and
  consolidation no longer discards the parallel buffer on its error path);
  `http::success_response` reuses `to_json`.

### Dependencies and tooling

- **Published on crates.io.** crates.io rejects git dependencies, so the
  `telemetry` feature now depends on the crates.io `canistergeek_ic_rust` 0.6
  instead of a git fork. That release still requires ic-cdk 0.19, which is
  linked privately next to 0.20: Canistergeek exposes no ic-cdk types, both
  versions share one `ic-cdk-executor`, and the measured wasm cost is about
  400 bytes. The fork's two-line ic-cdk 0.20 patch is being sent upstream;
  a later patch release will drop the overlap.
- Release workflow: pushing a `vX.Y.Z` tag publishes to crates.io after
  checking the tag matches `Cargo.toml`.
- `thiserror` 1 → 2 for this crate's own error derives (`thiserror` 1 stays
  in the graph via transitive dependencies). Minimum `ic-cdk` 0.20.3 and
  `candid` 0.10.36.
- Removed unused `async-trait` dependency and unused `tokio` dev-dependency.
- The crate is built as `rlib` only; the consumer's canister is the `cdylib`.
- `Cargo.lock` and the example's generated `.did` are now committed
  (`.gitignore` no longer excludes them), so a fresh clone builds and deploys
  reproducibly.
- The example canister's path dependency no longer assumes the repository
  directory is named `ic-dev-kit-rs`.
- CI now enforces `cargo fmt --check`, `cargo clippy -D warnings` (all
  features, all targets), and `cargo doc` with broken intra-doc links as
  errors; runs the native test suite with no features, `storage,telemetry`,
  and `--all-features` (the ML modules were previously only type-checked).
  The codebase is rustfmt-formatted and clippy-clean to match.

## [0.3.0] - 2026-07-18

Adds IC HTTP gateway callback streaming support to the `http` module. Contains
one breaking change: struct-literal construction of `HttpResponse` must add the
new `streaming_strategy` field. Construction via the new `HttpResponse::new` or
the existing response builders is unaffected.

### Added

- **http** - `streaming_strategy: Option<StreamingStrategy>` on `HttpResponse`,
  implementing the IC HTTP gateway callback streaming protocol. New types:
  `StreamingStrategy` (single `Callback` variant), `StreamingCallback` (candid
  function reference to a
  `(StreamingCallbackToken) -> (StreamingCallbackHttpResponse) query` method),
  `StreamingCallbackToken` (certified asset canister field convention: `key`,
  `content_encoding`, `index: Nat`, `sha256`), and
  `StreamingCallbackHttpResponse`. All are re-exported from the prelude.
  Note: JSON serialization of `HttpResponse` omits `streaming_strategy`
  (candid function references have no serde `Serialize` impl); the field is
  present on the candid wire, which is what the gateway reads.
- **http** - `HttpResponse::new(status_code, headers, body)` base constructor
  (optional gateway fields start unset) and builder-style
  `HttpResponse::with_streaming_strategy`. Prefer `HttpResponse::new` over
  struct literals; future optional fields will not break it.

### Changed (breaking)

- **http** - `HttpResponse` gained the `streaming_strategy` field, so
  downstream struct-literal construction without `..` must add it.

## [0.2.0] - 2026-07-03

Correctness and hardening release: HTTP types now work as IC endpoint types,
upload buffers are isolated per caller and size-capped, the auth/telemetry
modules are decoupled, and CI now checks the `wasm32-unknown-unknown` target.
Contains breaking API changes in `auth` and `large_objects` — see below.

### Fixed

- **http** - `HttpRequest` and `HttpResponse` now derive `CandidType`. Previously
  they only derived serde traits, so using them as `#[ic_cdk::query]` argument or
  return types (as documented in the README) failed to compile. An integration
  test (`tests/http_endpoint.rs`) and a non-ignored doctest now exercise the
  types through a real endpoint to keep this from regressing.

### Changed (breaking)

- **large_objects** - Buffers are now keyed by an `owner: Principal` (pass
  `ic_cdk::api::msg_caller()` from endpoints). Previously all callers shared a
  single global buffer, so concurrent uploads from different principals could
  interleave and corrupt each other's data. All functions take `owner` as their
  first argument; `generate_upload_endpoints!` passes the caller automatically.
- **large_objects** - Total buffered bytes per owner are capped
  (`DEFAULT_MAX_BYTES_PER_OWNER` = 2 GiB); `append_chunk`, `append_parallel_chunk`,
  and `load_to_buffer` now return `Result` and reject writes that would exceed
  the cap. Configure with `set_max_bytes_per_owner` (`None` disables).
- **auth** - Removed the `AuthStorage` type and the internal storage/cache split;
  both were in-memory `HashSet`s holding duplicate copies of the same data.
  `Auth::new()` takes no arguments; `Auth::with_principals(...)` replaces
  `AuthStorage::with_initial_principal`. `save_to_storage`/`load_from_storage`
  are gone — upgrade persistence remains via `save_to_bytes`/`init_from_saved`.
- **auth** - Guard and management functions no longer trap when auth was never
  initialized; they return an error instead. Removed unused
  `AuthError::StorageError`/`SerializationError` variants.
- **telemetry** - `export_telemetry_endpoints!` is now self-contained: the
  monitoring-admin endpoints are guarded by the new
  `telemetry::is_monitoring_admin` (controllers always allowed, plus `auth`
  admins when initialized) instead of silently requiring
  `export_auth_endpoints!` to have been invoked first in the same scope.
- **telemetry** - Monitoring-principal state lazily initializes on first use
  instead of trapping when `telemetry::init()` was not called.

### Added

- `export_telemetry_endpoints!(admin_guard = "my_guard")` - optional macro arm
  to supply a custom guard for the monitoring administration endpoints
  (defaults to `telemetry::is_monitoring_admin`).
- GitHub Actions CI: native tests plus `cargo check` for
  `wasm32-unknown-unknown` (the target consumers actually build for), with and
  without the ML features.

## [0.1.0] - 2026-06-29

Initial release. Built against `ic-cdk` 0.20, `candid` 0.10, `ic-stable-structures`
0.7, and `candle` 0.11. The optional `telemetry` feature uses the
`canistergeek_ic_rust` fork (tag `v0.6.0`) migrated to `ic-cdk` 0.20; all git
dependencies are pinned to immutable refs / published versions for reproducibility.

### Added

- **auth** - Principal-based authorization with guard functions
- **http** - IC-compatible HTTP request/response types, routing, JSON utilities
- **large_objects** - Chunked upload system for large files (sequential and parallel)
- **intercanister** - Inter-canister call wrappers with automatic logging
- **storage** - Type-safe stable storage utilities (feature-gated)
- **telemetry** - Canistergeek monitoring and logging integration (feature-gated)
- **candle** - Generic ML model infrastructure (feature-gated)
- **text_generation** - LLM text generation traits and utilities (feature-gated)
- **model_server** - Ready-to-use LLM inference server (feature-gated)

### Macros

- `export_auth_endpoints!` - Generate auth management IC endpoints
- `export_telemetry_endpoints!` - Generate Canistergeek-compatible endpoints
- `generate_upload_endpoints!` - Generate large object upload endpoints
- `generate_model_endpoints!` - Generate ML model inference endpoints
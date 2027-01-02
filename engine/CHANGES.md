# TinyASR for Dictagram

Upstream [TinyASR 0.2.0](https://github.com/dkaraush/tinyasr/commit/1aeee83863b9fd795a8b994965d379735dfdab67) is licensed under Apache-2.0.

- The README links to upstream files omitted from this copy.
- `Cargo.toml` builds only the Rust library. Keep the first 12 digits of the reviewed commit after `+` in its version and in the root lockfile.
- `src/lib.rs` exposes that version for About. The API level comes from upstream's `version()`.
- `src/file.rs` reports token confidence for language selection.
- `src/session.rs` replays audio on a language switch, skipping periodic decoding until a pause or the length limit.

Model files are pinned separately in `src/download.rs` in the app.

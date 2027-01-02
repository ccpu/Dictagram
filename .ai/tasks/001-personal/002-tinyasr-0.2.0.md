# TinyASR 0.2.0 security review

**Feature: [Personal build](README.md)** · Status: done · Depends on: [Windows build](001-windows-build.md)

**Docs:** [Models and updates](../../../docs/001-personal/build.md#models-and-updates) · [Review checklist](../../../AGENTS.md#required-review-for-every-upstream-change)

## Goal

Decide whether to use TinyASR 0.2.0 in the portable Windows app and show the running engine version in About.

## Design

Review and test the engine in a separate checkout. Keep the model pins, personal defaults and existing data folder. Replace only the two executables once the checks pass.

## Done when

- [x] integ · Compare the upstream tree, build inputs and model bytes against the personal baseline.
- [x] unit · Run locked offline tests for Dictagram and TinyASR.
- [x] live · Check About, first launch, legacy settings, restart, agent access and revocation.
- [x] live · Transcribe synthetic audio and reject changes to all five files.
- [x] integ · Back up the previous package and verify the installed executable hashes.

## Open questions

- None.

## Report

**Accept** on 2027-01-02 for the Windows x64 personal build below. The decision covers the Rust engine and existing language packs. It excludes upstream web binaries and the new English-only model.

### Source inspection

- Started from clean `personal` at `b1b166f2fda6f2fce1481231083bd272cd7296c3` in [ccpu/Dictagram](https://github.com/ccpu/Dictagram). The [Dictagram upstream](https://github.com/Evilenor/Dictagram) remote was unchanged. No Dictagram upstream changes were merged.
- The old engine sources match [ded454f](https://github.com/dkaraush/tinyasr/commit/ded454fb883c967cbb970a866170ada4b7f85fc9) except for file confidence and session replay. The local TinyASR checkout at `82df8aaa266baacd80f54f80459028dd24e55b31` was ahead of those sources.
- Fetched [dkaraush/tinyasr](https://github.com/dkaraush/tinyasr) into a separate bare repository with hooks disabled and fetch object checks enabled. GitHub and a final remote HEAD check agreed on [1aeee83863b9fd795a8b994965d379735dfdab67](https://github.com/dkaraush/tinyasr/commit/1aeee83863b9fd795a8b994965d379735dfdab67). This establishes the reviewed content, without independent signing-key verification.
- Scanned the [full 31-file diff](https://github.com/dkaraush/tinyasr/compare/ded454fb883c967cbb970a866170ada4b7f85fc9...1aeee83863b9fd795a8b994965d379735dfdab67) and inspected changes affecting execution, file access, parsing, CPU dispatch and build behavior. Five additions, 26 modifications, no deleted paths, symlinks, submodules or instruction changes. The new hidden Cargo config enables ARMv7 NEON. Left it, the demo, four changed WASM binaries, benchmarks, integration guide, model index and `en.tzf.gz` outside the build. Identified and hashed the incoming binaries without executing them.
- Compared the combined candidate against upstream and the personal base. [Local changes](../../../engine/CHANGES.md) preserve Rust-only output, confidence and replay, including the upstream length limit during replay. About reads the linked engine package version and API. The hash after `+` identifies the upstream source before local changes. No merge conflicts.
- New code processes audio, token context and model bytes in memory, including optional TZF8 punctuation, bounded resampling, CPU vector operations and thread limits. The C interface is disabled. No new network destination, command, permission, startup action, logging of speech or write outside the app was identified. No change to Windows microphone, keyboard/mouse hooks, field detection or clipboard delivery. Dictation can still leave text on the clipboard.
- The app still supports explicit model downloads over HTTPS and user-opened links. The app updater is excluded. Neither executable's Cargo input list includes `src/update.rs`. Neither binary contained its release endpoints or installer/portable archive names in ASCII or UTF-16.

### Build inputs and models

- Root and installer manifests, Windows static CRT flags, build scripts, installer, packaging and CI paths are unchanged. The root build embeds resources. Only [personal.py](../../../tools/personal.py) packaged the local release. No installer, CI publishing, upstream binary or release script ran.
- TinyASR has no dependencies or build script. Only its local version changed in [Cargo.lock](../../../Cargo.lock). [setup/Cargo.lock](../../../setup/Cargo.lock) was unchanged. No new build dependency or procedural macro. All 116 distinct registry versions across both locks matched crates.io checksums and were unyanked. Verified 108 cached archives and extracted sources. Eight uncached versions were checked against the index only and were unnecessary for the offline build.
- Matched locked versions against [RustSec 4aa6f0f](https://github.com/RustSec/advisory-db/tree/4aa6f0f063d6bc82de71ffb96c2e6ac5477029e2). No applicable vulnerability advisory found. [RUSTSEC-2026-0192](https://rustsec.org/advisories/RUSTSEC-2026-0192.html) flags unmaintained `ttf-parser 0.25.1` through `cosmic-text → fontdb`. This existing maintenance risk remains open. Recheck the dependency chain at the next reviewed UI dependency update.
- All 41 local archives matched the lengths and Git blob IDs in [download.rs](../../../src/download.rs) and the [pinned model tree](https://github.com/dkaraush/tinyasr/tree/39021c5372df3d311c9968583c60331e03ab097b/models). All 41 decompressed files matched [models.sha256](../../../assets/models.sha256). No hash or pack changes. [model_integrity.rs](../../../src/model_integrity.rs) returns the same verified buffer [asr.rs](../../../src/asr.rs) passes into the ASR, VAD, language and paragraph parsers for app and CLI.
- [Startup](../../../src/main.rs), [settings](../../../src/page.rs) and [controls](../../../src/settings.rs) gate agent discovery, configuration, skill creation and refresh on explicit opt-in. [CLI](../../../src/bin/cli.rs) gates all three commands. [MCP](../../../src/bin/mcp.rs) rereads the switch before listing or calling tools.

### Observed behavior

- Standard user, separate candidate and disposable profile. Rust 1.101.0 MSVC. `cargo test --locked --offline` passed 68 with four ignored. The model import test passed separately with verified fixtures. Three probes stayed skipped because they inspect the desktop, drive a window or export icons.
- TinyASR reported 109 unit and two documentation tests passing in both debug and release. Release tests used copies in `engine/models` for the silence and wordless audio tests. Some upstream tests return early without optional English-only or developer fixtures. One unused-mutability warning in test code. Locked offline release packaging succeeded.
- The packaged About page displayed `TinyASR 0.2.0+1aeee83863b9 · API 11` separately from Dictagram 0.1.8. Fresh launch, legacy `agent_server=true` and restart after opt-out all showed off with connection controls hidden. The dummy Codex configuration and skill stayed unchanged. No adjacent skill appeared.
- Disabled CLI refused `agents`, `skill` and `mcp`. Opt-in exposed the dummy connection and five tools. After opt-out the same running MCP process listed zero tools and refused `list_languages`. The portable Run entry stayed unchanged. History, startup and retention stayed off. Only settings, news and version files appeared in the test data folder.
- No candidate TCP or UDP endpoints appeared in 942 UI/agent and 372 speech-test samples across IPv4 and IPv6. Sampling can miss brief activity. No updater activity observed.
- Forced English and English/Persian auto-detection both returned “The weather is very nice today, and I would like to go for a long walk in the park.” A separate test of the built library replayed half the sample, streamed the rest and returned the same words. File confidence was finite.
- Flipping one byte in each disposable copy of `en-ru-uk.tzf`, `en-fa.tzf`, `tinylid.bin`, `silero_vad.onnx` and `tinypar.tpar` produced five named SHA-256 failures before recognition. No live microphone, private clipboard or spoken Persian test.

### Installed package

Rechecked the reviewed inputs and copied only the tested executables into `dist/personal`. Both installed SHA-256 values match the offline build, package and UI test copy. Settings and model files were left in place. The backup has its own portable marker, verified models and no personal data.

| File | SHA-256 |
| --- | --- |
| `dist/personal/Dictagram.exe` | `ebb1fcb6284716ea963c71dcff3f0b3472bae6a6f4741ff4c8d6a166605e4346` |
| `dist/personal/dictagram-cli.exe` | `8a4c19ce795f82badcab95dcb0f61e383ed2e260e72e0e9a62866a97e2f2d67d` |
| `dist/personal-before-tinyasr-0.2.0/Dictagram.exe` | `75f5983550e787c8a62be7eec5d763282d771a5dca12c682c52d8a08188fc214` |
| `dist/personal-before-tinyasr-0.2.0/dictagram-cli.exe` | `81b1cb0d6c3e371ec541d7bdf79274df81eb13d1edd8f66572bd1223a97c618d` |

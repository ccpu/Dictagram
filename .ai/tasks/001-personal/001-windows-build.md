# Personal Windows build checklist

**Feature: [Personal build](README.md)** · Status: done · Depends on: none

**Docs:** [Personal Windows build](../../../docs/001-personal/build.md)

## Goal

Run a locally compiled, portable Dictagram with verified models and explicit control over agent access.

## Design

Keep changes on `personal`. Use the verified TinyASR checkout and the existing Cargo lockfile.

## Done when

- [x] integ · Create the local branch from clean main.
- [x] unit · Disable AI agent access by default across the app and CLI.
- [x] integ · Exclude upstream updates and installation from the app.
- [x] unit · Default to no dictation history or audio retention.
- [x] integ · Use the verified local model archives.
- [x] unit · Verify installed models with SHA-256 before parsing.
- [x] unit · Keep Windows startup off by default.
- [x] integ · Run Rust tests and build with `cargo build --release --locked --offline`.
- [x] live · Check the portable release as a standard user with synthetic audio.

## Open questions

- None.

## Report

- Built the portable app and CLI in `dist/personal` as a standard Windows user. No installer ran.
- Synthetic speech transcribed correctly. Changing one byte in each of the four bundled files caused verification to fail.
- The [agent switch](../../../docs/001-personal/ui-guide/agents.md) passed a click test in an isolated profile. A disabled CLI refused agent commands. Old upstream settings did not enable integration.
- No microphone or live clipboard test. Four upstream tests were skipped by default, including desktop probes, icon export and import from an installed copy.

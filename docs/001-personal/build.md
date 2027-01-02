# Personal Windows build

[Docs](../README.md)

Keep `main` aligned with upstream. Work on `personal`, and keep personal changes out of pull requests.
For a contribution, branch from a clean `main` and cherry-pick only the change you want to share.
Use a separate Git worktree for that branch if personal edits are still uncommitted.

## Privacy

By default the portable build keeps settings in `data/settings.txt` beside the binaries. Fresh settings disable history, audio retention, Windows startup and agent access. Dictation still uses keyboard hooks and may leave text on the clipboard. Turning off history leaves old entries intact.

The [AI agents switch](ui-guide/agents.md) controls discovery, configuration and MCP access. Turning it off leaves any existing external configuration intact. Only enable it for trusted clients. A connected client can send tool results to its provider.

## Storage

Choose **About → Your data → Use one folder for everything**. Pick an empty private folder on a trusted drive. Both language packs, settings, recordings, words, drafts and history are copied. New automatic exports go in the same folder under `exports`. The previous files remain on disk. Keep the pointer in `data/data_path.txt` with the app. See [storage and recovery](../../README.md#one-folder-for-everything).

## Models and updates

Open **Settings → About** to see the TinyASR engine version and API level under the personal build label. The characters after `+` identify the upstream commit. [Dictagram’s engine changes](../../engine/CHANGES.md) describe the local adaptations. Language packs have separate model pins.

The executable has no built-in updater. Complete the [recurring security review](../../AGENTS.md#required-review-for-every-upstream-change) before adopting upstream changes.
Use local TinyASR archives matching the pinned Git objects. The engine verifies the unpacked bytes against the SHA-256 list compiled into the app. Changing the approved models requires reviewing and rebuilding the list.

## Rebuild

From the repo root on Windows with Rust MSVC, the Windows SDK and Python 3 installed, close the app and run

```powershell
cargo fetch --locked --target x86_64-pc-windows-msvc
cargo test --locked --offline --lib --bins
python -I tools/personal.py Z:/github/tinyasr/models
```

The last command builds offline and includes two language packs plus three support files. Dictagram prefers `en-ru-uk` for English and uses `en-fa` for Persian and mixed speech. Leave Auto-Detect and Mixed speech enabled to use both.

Explicit pack names replace the default list for packaging. For example, use `en-ru-uk en-fa fr-de` to include French and German too. The script preserves existing data and language packs. Run `dist/personal/Dictagram.exe` as a standard user. Keep `portable.txt` beside it to isolate this copy from installed settings.

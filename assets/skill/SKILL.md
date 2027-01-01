---
name: dictagram
description: Transcribe audio or video and make subtitles (SRT, VTT, TXT, LRC, JSON) on this Windows PC with Dictagram, fully offline. Use it to transcribe a recording, subtitle a video, or turn speech in a file into text.
---

# Dictagram

Speech to text that runs on this PC. Nothing is uploaded.

If you have the `dictagram` MCP tools (`transcribe`, `make_subtitles`, `read_draft`, `finish_subtitles`, `list_languages`), use them instead of the command line.

## Subtitles are a draft until you have read them

The recogniser mishears names, numbers and rare words. Your job is not done when it has run.

1. Draft: `make_subtitles` (or `subtitles`). Pass the names you know from the request, the file name and the folder as `names`.
2. Read **every page** (`read_draft` or `review <draft> <page>`). Each page ends with its code.
3. Correct each line that is wrong: misheard or half words, a name spelled two ways, numbers, punctuation, a sentence that makes no sense in its context. Stay in the spoken language and keep what was said: do not rephrase, translate or tidy the speaker's style. Each line stays one line of about 42 characters.
4. Where you cannot tell what was said, leave the text as it is and tell the person the line's time.
5. Finish: `finish_subtitles` (or `finish`) with every page's code, your `fixes`, and in `keep` the doubtful lines that are right. No file exists before this step.
6. Tell the person the paths, how many lines you corrected and which ones you are unsure of.

Do not use `--no-review` unless the person asks for the raw, unread result. Do not copy codes without reading their pages.

## Command line

Program: `{CLI}`
In PowerShell put `&` before the quoted path. Quote every file path.

## Commands

| Command | Does |
|---|---|
| `transcribe <files...>` | prints what is said |
| `subtitles <files...>` | drafts subtitles and prints page 1 |
| `review <draft> <page>` | prints another page |
| `finish <draft>` | writes files in `exports` under the chosen data folder, otherwise beside each input, and prints their paths |
| `languages` | lists the installed languages |
| `help` | all options |

## Options

| Option | Meaning |
|---|---|
| `--lang fa` | the file is in this language only |
| `--only "fa,en"` | the file mixes these languages |
| `--format "srt,vtt,txt,lrc,json"` | which files to write (default `srt`) |
| `--style standard\|short\|words` | one line per subtitle, shorter lines, or one word each |
| `--out-dir <folder>` | write the files there |
| `--json` | one JSON object on stdout, for reading in code |
| `--names "Sara,Kyiv"` | spellings to hold the draft against |
| `--codes "p1a2b3c,p4d5e6f"` | finish: the code of every page |
| `--fixes <file>` | finish: UTF-8 file, one `12=the right text` per line (safest for non-Latin text) |
| `--fix "12=text"`, `--keep "3,7"` | finish: one correction; doubtful lines that are right |

## Examples

```
& "{CLI}" languages --json
& "{CLI}" subtitles "C:\Videos\talk.mp4" --format "srt,vtt" --names "Sara"
& "{CLI}" finish 3f2a9c0d1b4e5f60 --codes "p1a2b3c" --fix "4=Sara is here." --keep "9"
& "{CLI}" transcribe "C:\Audio\note.m4a" --lang en
```

`--json` output:

```
{"files":[{"file":"C:\\Videos\\talk.mp4","ok":true,"language":"en","text":"...","written":["C:\\Videos\\talk.srt"]}]}
```

A failed file has `"ok":false` and `"error"`. Exit code: 0 all done, 1 something failed, 2 wrong usage.

## Good to know

- Only installed languages work. If `--lang` names another, ask the user to download it in Dictagram, **Languages**.
- When the user says which language is spoken, pass `--lang`; it is more reliable than detection.
- Existing files are never overwritten: a second run writes `talk.dictagram.srt`. Report the paths the command printed.
- Subtitles are in the language spoken. Dictagram does not translate.
- WAV, MP3, M4A, FLAC, OGG and most MP4/MKV files are read directly. Opus voice notes and some video files need ffmpeg installed.
- `transcribe` prints text without a review step: read it through and point out what looks doubtful before relying on it.

# ncm-convertor

Turns a NetEase Cloud Music (网易云音乐) download folder into a clean folder of mp3 files:

1. scans the source folder and its subfolders for `.ncm` and `.mp3`
2. finds duplicates: different file names, same music
3. converts `.ncm` to `.mp3` and copies one file per song into the target folder
4. deletes the duplicates from the source folder (moves them to the recycle bin)

Small executables, no runtime needed.

## Window

Start `ncm-convertor-gui`, choose the source and target folder and press **Start**.
**Preview** lists what would happen without changing anything.
Untick the checkbox to leave the duplicates in the source folder. Windows only.

## Command line

```
ncm-convertor <SOURCE> <TARGET> [OPTIONS]

ncm-convertor D:\CloudMusic D:\Music
```

| Option | |
|---|---|
| `--keep-duplicates` | do not delete duplicates from the source folder |
| `--exact` | only treat files with identical audio as duplicates |
| `--no-dedup` | export every file and delete nothing |
| `--dry-run` | show what would happen without changing anything |

All songs land directly in the target folder. Existing files with the same name are overwritten.
The exit code is 0 on success, 1 if some files failed, 2 on wrong usage.

## What counts as a duplicate

- the audio is identical, ignoring tags and file names, or
- title and artists are the same and the length differs by at most 3 seconds.
  This catches the same song downloaded from different albums. Use `--exact` to keep those.

The file with the shortest name is kept; if names are equally long, the one with the highest bitrate.
Every duplicate is listed together with the file kept instead, and is only deleted after that file
was exported successfully. Lyrics (`.lrc`) are not touched.

## Quality

Most `.ncm` files contain an mp3, which is extracted without re-encoding.
Some contain flac; these are encoded to 320 kbps mp3, which needs [ffmpeg](https://ffmpeg.org) on the `PATH`.

## Build

Needs [Rust](https://rustup.rs) 1.89 or newer.

```
cargo build --release
```

The programs are then in `target/release`.

## License

MIT. For personal use with music you are entitled to.

# ncm-convertor

Turns a NetEase Cloud Music (网易云音乐) download folder into a clean folder of mp3 files:

1. scans the source folder and its subfolders for `.ncm` and `.mp3`
2. skips duplicates: different file names, same music
3. converts `.ncm` to `.mp3` and copies everything into the target folder

One small executable, no runtime needed. The source folder is never modified.

## Usage

```
ncm-convertor <SOURCE> <TARGET> [OPTIONS]

ncm-convertor D:\CloudMusic D:\Music
```

| Option | |
|---|---|
| `--exact` | only treat files with identical audio as duplicates |
| `--no-dedup` | export every file, duplicates included |
| `--dry-run` | show what would happen without writing anything |

All songs land directly in the target folder. Existing files with the same name are overwritten.
The exit code is 0 on success, 1 if some files failed, 2 on wrong usage.

## What counts as a duplicate

- the audio is identical, ignoring tags and file names, or
- title and artists are the same and the length differs by at most 3 seconds.
  This catches the same song downloaded from different albums. Use `--exact` to keep those.

The file with the highest bitrate is kept, then the one without a ` (2)` style suffix.
Every skipped file is listed together with the file kept instead.

## Quality

Most `.ncm` files contain an mp3, which is extracted without re-encoding.
Some contain flac; these are encoded to 320 kbps mp3, which needs [ffmpeg](https://ffmpeg.org) on the `PATH`.

## Build

Needs [Rust](https://rustup.rs) 1.89 or newer.

```
cargo build --release
```

The program is then at `target/release/ncm-convertor`.

## Credits

- [kingwingfly/ncmc](https://github.com/kingwingfly/ncmc): its `ncmc_lib` crate does the ncm decryption
- [magic-akari/ncmc-web](https://github.com/magic-akari/ncmc-web): convert single files in the browser

For personal use with music you are entitled to. MIT licensed.

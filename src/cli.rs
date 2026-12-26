//! Command line interface.

use ncm_convertor::{Options, Result, run};
use std::{ffi::OsString, path::PathBuf, process::ExitCode};

const USAGE: &str = "\
Deduplicate a NetEase Cloud Music folder and export every song as mp3.
Duplicates are moved from the source folder to the recycle bin.

Usage: ncm-convertor <SOURCE> <TARGET> [OPTIONS]

  <SOURCE>           Folder to scan, including subfolders
  <TARGET>           Folder that receives the mp3 files

Options:
  --keep-duplicates  Do not delete duplicates from the source folder
  --exact            Only treat files with identical audio as duplicates
  --no-dedup         Export every file and delete nothing
  --dry-run          Show what would happen without changing anything
  -h, --help         Show this help
  -V, --version      Show the version";

fn parse_args(argv: impl Iterator<Item = OsString>) -> Result<Option<Options>> {
    let mut options = Options::default();
    let mut paths = Vec::new();
    for arg in argv {
        match arg.to_str() {
            Some("-h" | "--help") => {
                println!("{USAGE}");
                return Ok(None);
            }
            Some("-V" | "--version") => {
                println!("ncm-convertor {}", env!("CARGO_PKG_VERSION"));
                return Ok(None);
            }
            Some("--keep-duplicates") => options.keep_duplicates = true,
            Some("--exact") => options.exact = true,
            Some("--no-dedup") => options.no_dedup = true,
            Some("--dry-run") => options.dry_run = true,
            Some(s) if s.starts_with('-') => return Err(format!("unknown option {s}").into()),
            _ => paths.push(PathBuf::from(arg)),
        }
    }
    let [source, target] = <[PathBuf; 2]>::try_from(paths)
        .map_err(|_| "expected a source and a target folder (see --help)")?;
    (options.source, options.target) = (source, target);
    Ok(Some(options))
}

fn main() -> ExitCode {
    let result = parse_args(std::env::args_os().skip(1))
        .and_then(|o| o.map_or(Ok(0), |o| run(&o, &|line| println!("{line}"))));
    match result {
        Ok(0) => ExitCode::SUCCESS,
        Ok(_) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(2)
        }
    }
}

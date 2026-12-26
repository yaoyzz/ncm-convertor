//! Deduplicate a NetEase Cloud Music folder and export every song as mp3.

mod dedup;

use dedup::{Song, dedup};
use lofty::{
    file::{AudioFile, TaggedFileExt},
    probe::Probe,
    tag::ItemKey,
};
use ncmc_lib::NcmFile;
use std::{
    collections::HashSet,
    error::Error,
    fs,
    hash::{DefaultHasher, Hasher},
    io::{Cursor, ErrorKind, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};

pub type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

#[derive(Default)]
pub struct Options {
    pub source: PathBuf,
    pub target: PathBuf,
    /// Only treat files with identical audio as duplicates.
    pub exact: bool,
    /// Export every file and delete nothing.
    pub no_dedup: bool,
    /// Do not delete duplicates from the source folder.
    pub keep_duplicates: bool,
    /// Change nothing.
    pub dry_run: bool,
}

/// Convert everything, reporting progress line by line to `log`.
/// Returns the number of files that failed.
pub fn run(args: &Options, log: &dyn Fn(&str)) -> Result<usize> {
    if !args.source.is_dir() {
        return Err(format!("{} is not a folder", args.source.display()).into());
    }
    // Otherwise the next run would pick up our own output, or overwrite the originals.
    if resolve(&args.target)?.starts_with(resolve(&args.source)?) {
        return Err("the target folder must be outside the source folder".into());
    }

    let mut files = Vec::new();
    scan(&args.source, &mut files)?;
    files.sort();
    log(&format!("Found {} ncm/mp3 files, reading...", files.len()));

    let mut failed = 0;
    let mut songs = Vec::new();
    for (path, result) in files.iter().zip(parallel(&files, |p| inspect(p))) {
        match result {
            Ok(song) => songs.push(song),
            Err(e) => {
                failed += 1;
                log(&format!("FAILED {}: {e}", path.display()));
            }
        }
    }

    let duplicates = if args.no_dedup {
        Vec::new()
    } else {
        let duplicates;
        (songs, duplicates) = dedup(songs, args.exact);
        duplicates
    };
    let show = |p: &Path| {
        p.strip_prefix(&args.source)
            .unwrap_or(p)
            .display()
            .to_string()
    };
    for (dropped, kept) in &duplicates {
        log(&format!(
            "duplicate: {}  ->  keeping {}",
            show(dropped),
            show(kept)
        ));
    }

    songs.sort_by(|a, b| a.path.cmp(&b.path));
    let jobs = name_outputs(&songs, &args.target);
    let mut exported = 0;
    let mut deleted = 0;
    if args.dry_run {
        for (from, to) in &jobs {
            log(&format!(
                "would export: {}  ->  {}",
                show(from),
                to.display()
            ));
        }
    } else {
        fs::create_dir_all(&args.target)?;
        let mut safe = HashSet::new();
        log(&format!("Exporting {} songs...", jobs.len()));
        for ((from, _), result) in jobs.iter().zip(parallel(&jobs, |(f, t)| export(f, t))) {
            match result {
                Ok(()) => {
                    exported += 1;
                    safe.insert(from);
                }
                Err(e) => {
                    failed += 1;
                    log(&format!("FAILED {}: {e}", from.display()));
                }
            }
        }
        // Only delete a duplicate once the file kept instead is safely exported.
        if !args.keep_duplicates && !duplicates.is_empty() {
            log("Moving duplicates to the recycle bin...");
            for (dropped, _) in duplicates.iter().filter(|(_, kept)| safe.contains(kept)) {
                match recycle(dropped) {
                    Ok(()) => deleted += 1,
                    Err(e) => {
                        failed += 1;
                        log(&format!("FAILED to delete {}: {e}", dropped.display()));
                    }
                }
            }
        }
    }
    log(&format!(
        "Done: {} scanned, {} duplicates found, {deleted} deleted, {exported} exported, {failed} failed",
        files.len(),
        duplicates.len(),
    ));
    Ok(failed)
}

/// Move a file to the recycle bin.
#[cfg(windows)]
fn recycle(path: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use winapi::um::shellapi::*;

    // A list of paths, each terminated by a zero, with another zero at the end.
    let from: Vec<u16> = std::path::absolute(path)?
        .as_os_str()
        .encode_wide()
        .chain([0, 0])
        .collect();
    // Windows only asks if the file cannot be recycled and would be lost for good.
    let flags =
        FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING | FOF_SILENT | FOF_NOERRORUI;
    // SAFETY: all-zero is a valid value, and `from` outlives the call.
    let (code, aborted) = unsafe {
        let mut operation: SHFILEOPSTRUCTW = std::mem::zeroed();
        operation.wFunc = FO_DELETE.into();
        operation.pFrom = from.as_ptr();
        operation.fFlags = flags;
        let code = SHFileOperationW(&mut operation);
        // The struct is packed on 32 bit, so copy the field out.
        let aborted = operation.fAnyOperationsAborted;
        (code, aborted)
    };
    if code != 0 {
        return Err(format!("Windows error {code:#x}").into());
    }
    if aborted != 0 {
        return Err("cancelled".into());
    }
    Ok(())
}

#[cfg(not(windows))]
fn recycle(path: &Path) -> Result<()> {
    Ok(trash::delete(path)?)
}

/// Canonical form of a path whose last components may not exist yet.
fn resolve(path: &Path) -> Result<PathBuf> {
    let path = std::path::absolute(path)?;
    for dir in path.ancestors() {
        if let Ok(real) = dir.canonicalize() {
            return Ok(real.join(path.strip_prefix(dir)?));
        }
    }
    Ok(path)
}

fn has_ext(path: &Path, ext: &str) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(ext))
}

fn scan(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            scan(&path, out)?;
        } else if has_ext(&path, "ncm") || has_ext(&path, "mp3") {
            out.push(path);
        }
    }
    Ok(())
}

/// Run `f` over `items` on all cores, keeping the order of the results.
fn parallel<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let mut results: Vec<(usize, R)> = std::thread::scope(|s| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                s.spawn(|| {
                    let mut done = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(item) = items.get(i) else { break done };
                        done.push((i, f(item)));
                    }
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().unwrap())
            .collect()
    });
    results.sort_by_key(|(i, _)| *i);
    results.into_iter().map(|(_, r)| r).collect()
}

/// Decode a file and collect what is needed to recognise duplicates.
fn inspect(path: &Path) -> Result<Song> {
    let mut audio = Vec::new();
    let mut title = String::new();
    let mut artists = String::new();
    let is_ncm = has_ext(path, "ncm");
    if is_ncm {
        let mut ncm = NcmFile::open(path)?;
        ncm.read_to_end(&mut audio)?;
        let meta = ncm.meta();
        title = meta.music_name.clone();
        artists = meta
            .artist
            .iter()
            .map(|a| a.name.as_str())
            .collect::<Vec<_>>()
            .join("/");
    } else {
        fs::File::open(path)?.read_to_end(&mut audio)?;
    }

    let mut hasher = DefaultHasher::new();
    hasher.write(strip_id3(&audio));
    let hash = hasher.finish();

    let (mut seconds, mut bitrate) = (0.0, 0);
    match Probe::new(Cursor::new(&audio)).guess_file_type()?.read() {
        Ok(file) => {
            seconds = file.properties().duration().as_secs_f64();
            bitrate = file.properties().audio_bitrate().unwrap_or(0);
            if let Some(tag) = file.primary_tag().or(file.first_tag()).filter(|_| !is_ncm) {
                title = tag
                    .get_string(ItemKey::TrackTitle)
                    .unwrap_or_default()
                    .to_owned();
                artists = tag
                    .get_strings(ItemKey::TrackArtist)
                    .collect::<Vec<_>>()
                    .join("/");
            }
        }
        // An unreadable mp3 is still copied as is, but broken ncm output is an error.
        Err(e) if is_ncm => return Err(format!("no valid audio inside: {e}").into()),
        Err(_) => {}
    }
    Ok(Song::new(
        path.to_owned(),
        hash,
        &title,
        &artists,
        seconds,
        bitrate,
    ))
}

/// The audio data without ID3v2 (front) and ID3v1 (end) tags.
fn strip_id3(mut data: &[u8]) -> &[u8] {
    if data.len() > 10 && data.starts_with(b"ID3") {
        let size = data[6..10]
            .iter()
            .fold(0, |n, b| n << 7 | (*b & 0x7f) as usize);
        data = data.get(10 + size..).unwrap_or(data);
    }
    match data.len().checked_sub(128) {
        Some(end) if data[end..].starts_with(b"TAG") => &data[..end],
        _ => data,
    }
}

/// Pick a unique `<target>/<name>.mp3` for every song.
fn name_outputs(songs: &[Song], target: &Path) -> Vec<(PathBuf, PathBuf)> {
    let mut used = HashSet::new();
    let mut jobs = Vec::new();
    for song in songs {
        let stem = song.path.file_stem().unwrap_or_default().to_string_lossy();
        let mut name = stem.to_string();
        let mut n = 2;
        while !used.insert(name.to_lowercase()) {
            name = format!("{stem} ({n})");
            n += 1;
        }
        jobs.push((song.path.clone(), target.join(name + ".mp3")));
    }
    jobs
}

/// Write to a temporary file first, so an interrupted run never leaves a broken mp3.
fn export(from: &Path, to: &Path) -> Result<()> {
    let part = to.with_file_name(format!(
        "{}.part",
        to.file_name().unwrap_or_default().to_string_lossy()
    ));
    let result = write_mp3(from, &part).and_then(|()| Ok(fs::rename(&part, to)?));
    if result.is_err() {
        let _ = fs::remove_file(&part);
    }
    result
}

fn write_mp3(from: &Path, to: &Path) -> Result<()> {
    if !has_ext(from, "ncm") {
        fs::copy(from, to)?;
        return Ok(());
    }
    let mut ncm = NcmFile::open(from)?;
    let mut audio = Vec::new();
    ncm.read_to_end(&mut audio)?;
    if audio.starts_with(b"fLaC") {
        return flac_to_mp3(&ncm, &audio, to);
    }
    let file = Probe::new(Cursor::new(&audio)).guess_file_type()?.read()?;
    let tagged = file
        .primary_tag()
        .is_some_and(|t| t.get_string(ItemKey::TrackTitle).is_some() && t.picture_count() > 0);
    if tagged {
        fs::write(to, audio)?; // the embedded tag is complete, keep it untouched
    } else {
        NcmFile::open(from)?.save_to(to)?; // let ncmc write tag and cover
    }
    Ok(())
}

fn flac_to_mp3(ncm: &NcmFile, flac: &[u8], to: &Path) -> Result<()> {
    let meta = ncm.meta();
    let artists = meta
        .artist
        .iter()
        .map(|a| a.name.as_str())
        .collect::<Vec<_>>()
        .join("/");
    let mut command = Command::new("ffmpeg");
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000); // no console window
    let mut child = command
        .args([
            "-v", "error", "-y", "-i", "pipe:0", "-map", "0:a", "-map", "0:v?",
        ])
        .args([
            "-c:v",
            "copy",
            "-c:a",
            "libmp3lame",
            "-b:a",
            "320k",
            "-id3v2_version",
            "3",
        ])
        .args(["-metadata", &format!("title={}", meta.music_name)])
        .args(["-metadata", &format!("artist={artists}")])
        .args(["-metadata", &format!("album={}", meta.album)])
        .args(["-f", "mp3"])
        .arg(to)
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| match e.kind() {
            ErrorKind::NotFound => "contains flac, install ffmpeg to convert it to mp3".into(),
            _ => format!("cannot start ffmpeg: {e}"),
        })?;
    let written = child.stdin.take().unwrap().write_all(flac);
    if !child.wait()?.success() {
        return Err("ffmpeg failed".into());
    }
    Ok(written?)
}

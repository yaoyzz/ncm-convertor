//! Decides which songs are the same music.

use std::{cmp::Reverse, path::PathBuf};

/// The same recording differs by a little silence between albums; other
/// recordings of a song (live, re-recorded) usually differ by more than this.
const TOLERANCE_SECONDS: f64 = 3.0;

pub struct Song {
    pub path: PathBuf,
    /// Hash of the audio data without tags.
    hash: u64,
    /// Normalised title and artists, `None` if the file has no usable tags.
    key: Option<(String, Vec<String>)>,
    seconds: f64,
    bitrate: u32,
}

impl Song {
    /// `artists` is separated by `/`, as in the tags written by NetEase.
    pub fn new(
        path: PathBuf,
        hash: u64,
        title: &str,
        artists: &str,
        seconds: f64,
        bitrate: u32,
    ) -> Self {
        let title = normalise(title);
        let mut artists: Vec<_> = artists
            .split('/')
            .map(normalise)
            .filter(|a| !a.is_empty())
            .collect();
        artists.sort();
        let usable = !title.is_empty() && !artists.is_empty() && seconds > 0.0;
        Self {
            path,
            hash,
            key: usable.then_some((title, artists)),
            seconds,
            bitrate,
        }
    }

    fn same_music(&self, other: &Self, exact: bool) -> bool {
        self.hash == other.hash
            || !exact
                && self.key.is_some()
                && self.key == other.key
                && (self.seconds - other.seconds).abs() <= TOLERANCE_SECONDS
    }
}

/// Lowercase without whitespace, full-width brackets as ASCII.
fn normalise(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            '（' => '(',
            '）' => ')',
            c => c,
        })
        .collect()
}

/// Is this a name like `song (2)`, as created for repeated downloads?
fn is_numbered(stem: &str) -> bool {
    stem.strip_suffix(')')
        .and_then(|s| s.rsplit_once(" ("))
        .is_some_and(|(_, n)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Split songs into the ones to keep and `(duplicate, kept)` pairs. The best
/// quality wins, then the cleanest file name.
pub fn dedup(mut songs: Vec<Song>, exact: bool) -> (Vec<Song>, Vec<(PathBuf, PathBuf)>) {
    songs.sort_by_cached_key(|s| {
        let stem = s.path.file_stem().unwrap_or_default().to_string_lossy();
        let numbered = is_numbered(&stem);
        (Reverse(s.bitrate), numbered, stem.len(), s.path.clone())
    });
    let mut kept: Vec<Song> = Vec::new();
    let mut duplicates = Vec::new();
    for song in songs {
        match kept.iter().find(|k| k.same_music(&song, exact)) {
            Some(k) => duplicates.push((song.path, k.path.clone())),
            None => kept.push(song),
        }
    }
    duplicates.sort();
    (kept, duplicates)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(path: &str, hash: u64, title: &str, artists: &str, seconds: f64) -> Song {
        Song::new(path.into(), hash, title, artists, seconds, 320)
    }

    fn kept(songs: Vec<Song>, exact: bool) -> Vec<String> {
        let (kept, _) = dedup(songs, exact);
        let mut names: Vec<_> = kept.iter().map(|s| s.path.display().to_string()).collect();
        names.sort();
        names
    }

    #[test]
    fn identical_audio_is_duplicate_whatever_the_tags() {
        let songs = || {
            vec![
                song("b (1).ncm", 1, "x", "y", 9.0),
                song("a.mp3", 1, "", "", 0.0),
            ]
        };
        assert_eq!(kept(songs(), true), ["a.mp3"]);
        assert_eq!(kept(songs(), false), ["a.mp3"]);
    }

    #[test]
    fn same_recording_on_another_album() {
        let songs = || {
            vec![
                song("s (2).ncm", 1, "Song （Live）", "B/A", 200.0),
                song("s.ncm", 2, "song (live)", "a/b", 201.5),
            ]
        };
        assert_eq!(kept(songs(), false), ["s.ncm"]);
        assert_eq!(kept(songs(), true), ["s (2).ncm", "s.ncm"]);
    }

    #[test]
    fn different_music_is_kept() {
        let songs = vec![
            song("1", 1, "song", "a", 200.0),
            song("2", 2, "song", "a", 240.0), // other recording
            song("3", 3, "song (live)", "a", 200.0), // other version
            song("4", 4, "song", "b", 200.0), // cover
            song("5", 5, "", "", 200.0),      // untagged
            song("6", 6, "", "", 200.0),
        ];
        assert_eq!(kept(songs, false).len(), 6);
    }

    #[test]
    fn best_quality_wins() {
        let low = Song::new("a".into(), 1, "s", "x", 100.0, 128);
        let high = Song::new("a (2)".into(), 2, "s", "x", 100.0, 320);
        assert_eq!(kept(vec![low, high], false), ["a (2)"]);
    }

    #[test]
    fn numbered_names() {
        assert!(is_numbered("song (2)"));
        assert!(!is_numbered("song (Live)"));
        assert!(!is_numbered("song"));
    }
}

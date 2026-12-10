//! Reads only the beginning and the end of a transcript, which can be hundreds of megabytes.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

const HEAD_BYTES: u64 = 64 * 1024;
const FIRST_TAIL_BYTES: u64 = 256 * 1024;
/// A single line, such as a large tool result, can exceed the first tail read; the read
/// grows to find where the last line starts but stops here.
const MAX_TAIL_BYTES: u64 = 16 * 1024 * 1024;

pub(super) struct TranscriptEnds {
    head: Vec<u8>,
    is_head_the_whole_file: bool,
    tail: Vec<u8>,
    does_tail_start_the_file: bool,
}

impl TranscriptEnds {
    pub(super) fn read(path: &Path) -> io::Result<Self> {
        let mut file = File::open(path)?;
        let length = file.metadata()?.len();
        let head = read_range(&mut file, 0, HEAD_BYTES.min(length))?;
        let mut tail_bytes = FIRST_TAIL_BYTES;
        loop {
            let start = length.saturating_sub(tail_bytes);
            let tail = read_range(&mut file, start, length - start)?;
            let is_last_line_whole = start == 0 || last_line_starts_in(&tail);
            if is_last_line_whole || tail_bytes >= MAX_TAIL_BYTES {
                return Ok(Self {
                    head,
                    is_head_the_whole_file: length <= HEAD_BYTES,
                    tail,
                    does_tail_start_the_file: start == 0,
                });
            }
            tail_bytes *= 4;
        }
    }

    /// The lines that start in the head and end inside it.
    pub(super) fn head_lines(&self) -> Vec<&[u8]> {
        let mut lines = non_empty_lines(&self.head);
        if !self.is_head_the_whole_file {
            lines.pop();
        }
        lines
    }

    /// The lines that start and end inside the tail. A last line still being written is
    /// included; its reader decides whether it parses.
    pub(super) fn tail_lines(&self) -> Vec<&[u8]> {
        let mut lines = non_empty_lines(&self.tail);
        if !self.does_tail_start_the_file && !lines.is_empty() {
            lines.remove(0);
        }
        lines
    }
}

fn read_range(file: &mut File, start: u64, length: u64) -> io::Result<Vec<u8>> {
    file.seek(SeekFrom::Start(start))?;
    let mut buffer = Vec::new();
    file.take(length).read_to_end(&mut buffer)?;
    Ok(buffer)
}

/// Whether the buffer holds a line break before its last line, so the last line is not cut.
fn last_line_starts_in(buffer: &[u8]) -> bool {
    let trimmed = buffer.trim_ascii_end();
    trimmed.contains(&b'\n')
}

fn non_empty_lines(buffer: &[u8]) -> Vec<&[u8]> {
    buffer
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.trim_ascii().is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    fn ends_of(contents: &[u8]) -> TranscriptEnds {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = directory.path().join("transcript.jsonl");
        File::create(&path)
            .expect("transcript")
            .write_all(contents)
            .expect("write");
        TranscriptEnds::read(&path).expect("reads")
    }

    #[test]
    fn a_small_file_is_read_whole_from_both_ends() {
        let ends = ends_of(b"one\ntwo\nthree\n");

        assert_eq!(ends.head_lines(), [&b"one"[..], b"two", b"three"]);
        assert_eq!(ends.tail_lines(), [&b"one"[..], b"two", b"three"]);
    }

    #[test]
    fn a_large_file_drops_the_lines_cut_by_either_read() {
        let line = format!("{}\n", "x".repeat(1000));
        let contents = line.repeat(2000);

        let ends = ends_of(contents.as_bytes());

        assert!(ends.head_lines().iter().all(|line| line.len() == 1000));
        assert!(ends.tail_lines().iter().all(|line| line.len() == 1000));
        assert!(ends.head_lines().len() < 2000);
    }

    #[test]
    fn a_last_line_longer_than_the_first_tail_read_is_still_found_whole() {
        let huge = "y".repeat(1024 * 1024);
        let contents = format!("first\n{huge}\n");

        let ends = ends_of(contents.as_bytes());

        let lines = ends.tail_lines();
        assert_eq!(lines.last().map(|line| line.len()), Some(huge.len()));
    }

    #[test]
    fn an_unfinished_last_line_is_kept_for_its_reader_to_judge() {
        let ends = ends_of(b"complete\npartial");

        assert_eq!(ends.tail_lines(), [&b"complete"[..], b"partial"]);
    }

    #[test]
    fn an_empty_file_has_no_lines_at_either_end() {
        let ends = ends_of(b"");

        assert!(ends.head_lines().is_empty());
        assert!(ends.tail_lines().is_empty());
    }

    #[test]
    fn a_single_unterminated_line_is_read_whole_from_both_ends() {
        let ends = ends_of(b"only");

        assert_eq!(ends.head_lines(), [&b"only"[..]]);
        assert_eq!(ends.tail_lines(), [&b"only"[..]]);
    }

    #[test]
    fn blank_lines_are_not_returned() {
        let ends = ends_of(b"one\n\n  \ntwo\n");

        assert_eq!(ends.head_lines(), [&b"one"[..], b"two"]);
    }

    #[test]
    fn a_file_exactly_as_long_as_the_head_read_keeps_its_last_head_line() {
        let contents = format!(
            "first\n{}",
            "x".repeat(HEAD_BYTES as usize - "first\n".len())
        );

        let ends = ends_of(contents.as_bytes());

        assert_eq!(ends.head_lines().len(), 2);
    }

    #[test]
    fn a_file_one_byte_longer_than_the_head_read_drops_its_last_head_line() {
        let contents = format!(
            "first\n{}",
            "x".repeat(HEAD_BYTES as usize - "first\n".len() + 1)
        );

        let ends = ends_of(contents.as_bytes());

        assert_eq!(ends.head_lines(), [&b"first"[..]]);
    }

    #[test]
    fn lines_cut_inside_a_multi_byte_character_are_dropped_at_both_ends() {
        let line = format!("{}\n", "\u{20ac}".repeat(1001));
        let contents = line.repeat(200);

        let ends = ends_of(contents.as_bytes());

        let kept: Vec<&[u8]> = ends
            .head_lines()
            .into_iter()
            .chain(ends.tail_lines())
            .collect();
        assert!(!kept.is_empty());
        for kept_line in kept {
            assert_eq!(
                std::str::from_utf8(kept_line)
                    .expect("whole characters")
                    .chars()
                    .count(),
                1001
            );
        }
    }

    #[test]
    fn a_single_line_beyond_the_tail_limit_is_not_read_in_full() {
        let contents = "z".repeat(MAX_TAIL_BYTES as usize + 1024 * 1024);

        let ends = ends_of(contents.as_bytes());

        assert!(ends.tail_lines().is_empty());
    }
}

use std::fs::File;
use std::io::{self, BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};

const READ_BUFFER_BYTES: usize = 256 * 1024;

/// Receives the lines of a JSONL file as a [`JsonlFollower`] reads them.
pub(super) trait LineSink {
    fn apply_line(&mut self, line: &[u8]);

    /// Forgets everything applied so far, because the file was rewritten.
    fn reset(&mut self);
}

/// Follows an append-only JSONL file, reading only what was appended since the previous call.
#[derive(Debug)]
pub(super) struct JsonlFollower {
    path: PathBuf,
    offset: u64,
    partial_line: Vec<u8>,
}

impl JsonlFollower {
    pub(super) fn new(path: PathBuf) -> Self {
        Self {
            path,
            offset: 0,
            partial_line: Vec::new(),
        }
    }

    pub(super) fn path(&self) -> &Path {
        &self.path
    }

    /// Streams each complete line appended since the last call into `sink`, one line in
    /// memory at a time. A trailing line without its newline waits for the next call. A file
    /// that shrank was rewritten, so the sink is reset and the file is read from the start.
    pub(super) fn read_appended(&mut self, sink: &mut impl LineSink) -> io::Result<()> {
        let file = File::open(&self.path)?;
        let file_length = file.metadata()?.len();
        if file_length < self.offset {
            self.offset = 0;
            self.partial_line.clear();
            sink.reset();
        }
        if file_length == self.offset {
            return Ok(());
        }
        let mut reader = BufReader::with_capacity(READ_BUFFER_BYTES, file);
        reader.seek(SeekFrom::Start(self.offset))?;
        let mut line = std::mem::take(&mut self.partial_line);
        loop {
            let bytes_read = reader.read_until(b'\n', &mut line)?;
            if bytes_read == 0 {
                break;
            }
            self.offset += bytes_read as u64;
            let Some(complete_line) = line.strip_suffix(b"\n") else {
                break;
            };
            sink.apply_line(complete_line);
            line.clear();
        }
        if !line.is_empty() {
            self.partial_line = line;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::fs::OpenOptions;
    use std::io::Write;

    use super::*;

    #[derive(Default)]
    struct RecordedLines {
        lines: Vec<String>,
        resets: usize,
    }

    impl LineSink for RecordedLines {
        fn apply_line(&mut self, line: &[u8]) {
            self.lines.push(String::from_utf8_lossy(line).into_owned());
        }

        fn reset(&mut self) {
            self.lines.clear();
            self.resets += 1;
        }
    }

    fn append(path: &Path, text: &str) {
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .expect("open file");
        file.write_all(text.as_bytes()).expect("append");
    }

    #[test]
    fn only_appended_lines_are_delivered() {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = directory.path().join("lines.jsonl");
        append(&path, "one\ntwo\n");
        let mut follower = JsonlFollower::new(path.clone());
        let mut sink = RecordedLines::default();
        follower.read_appended(&mut sink).expect("first read");

        append(&path, "three\n");
        follower.read_appended(&mut sink).expect("second read");

        assert_eq!(sink.lines, ["one", "two", "three"]);
    }

    #[test]
    fn a_line_without_its_newline_waits_for_the_rest() {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = directory.path().join("lines.jsonl");
        append(&path, "one\ntw");
        let mut follower = JsonlFollower::new(path.clone());
        let mut sink = RecordedLines::default();
        follower.read_appended(&mut sink).expect("first read");
        assert_eq!(sink.lines, ["one"]);

        append(&path, "o\n");
        follower.read_appended(&mut sink).expect("second read");

        assert_eq!(sink.lines, ["one", "two"]);
    }

    #[test]
    fn a_shrunk_file_resets_the_sink_and_is_read_again() {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = directory.path().join("lines.jsonl");
        append(&path, "a long first line\n");
        let mut follower = JsonlFollower::new(path.clone());
        let mut sink = RecordedLines::default();
        follower.read_appended(&mut sink).expect("first read");

        std::fs::write(&path, "new\n").expect("rewrite");
        follower.read_appended(&mut sink).expect("second read");

        assert_eq!(sink.resets, 1);
        assert_eq!(sink.lines, ["new"]);
    }
}

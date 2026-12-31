//! The terminal theme's own green, yellow and red. A program only knows them by name, so
//! blending between them means asking the terminal for their values (OSC 4).

use std::io::{IsTerminal, Write};
use std::os::fd::AsFd;
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::io::Errno;

/// Long enough for a slow remote link, because a reply that arrives after it is read as key
/// presses. A prompt terminal never waits this long: its reply to
/// [`DEVICE_ATTRIBUTES_QUERY`] ends the wait.
const REPLY_TIMEOUT: Duration = Duration::from_secs(3);
/// Every terminal answers this, including one that ignores colour queries.
const DEVICE_ATTRIBUTES_QUERY: &str = "\x1b[c";
const DEVICE_ATTRIBUTES_REPLY_START: &str = "\x1b[?";
const RED_SLOT: u8 = 1;
const GREEN_SLOT: u8 = 2;
const YELLOW_SLOT: u8 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Rgb {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TerminalPalette {
    pub green: Rgb,
    pub yellow: Rgb,
    pub red: Rgb,
}

/// The theme's colours, or `None` on a terminal that cannot show blends of them or does not
/// report them. The terminal must be in raw mode, with nothing else reading its input yet.
pub(crate) fn query() -> std::io::Result<Option<TerminalPalette>> {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let has_truecolor = std::env::var("COLORTERM").is_ok_and(|value| is_truecolor(&value));
    if !has_truecolor || !stdin.is_terminal() || !stdout.is_terminal() {
        return Ok(None);
    }
    query_over(stdin, stdout.lock(), REPLY_TIMEOUT)
}

fn is_truecolor(colorterm: &str) -> bool {
    matches!(colorterm, "truecolor" | "24bit")
}

fn query_over(
    input: impl AsFd,
    mut output: impl Write,
    timeout: Duration,
) -> std::io::Result<Option<TerminalPalette>> {
    for slot in [RED_SLOT, GREEN_SLOT, YELLOW_SLOT] {
        write!(output, "\x1b]4;{slot};?\x07")?;
    }
    output.write_all(DEVICE_ATTRIBUTES_QUERY.as_bytes())?;
    output.flush()?;
    Ok(parse_palette(&read_replies(input, timeout)?))
}

fn read_replies(input: impl AsFd, timeout: Duration) -> std::io::Result<String> {
    let deadline = Instant::now() + timeout;
    let mut replies = Vec::new();
    while !has_device_attributes_reply(&replies) {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() || !wait_for_input(&input, remaining)? {
            break;
        }
        let mut chunk = [0; 256];
        let length = rustix::io::read(&input, &mut chunk)?;
        if length == 0 {
            break;
        }
        replies.extend_from_slice(&chunk[..length]);
    }
    Ok(String::from_utf8_lossy(&replies).into_owned())
}

fn wait_for_input(input: &impl AsFd, timeout: Duration) -> std::io::Result<bool> {
    let timeout = Timespec::try_from(timeout).map_err(std::io::Error::other)?;
    let mut watched = [PollFd::new(input, PollFlags::IN)];
    loop {
        match poll(&mut watched, Some(&timeout)) {
            Ok(ready_count) => return Ok(ready_count > 0),
            Err(Errno::INTR) => {}
            Err(error) => return Err(error.into()),
        }
    }
}

fn has_device_attributes_reply(replies: &[u8]) -> bool {
    let start = DEVICE_ATTRIBUTES_REPLY_START.as_bytes();
    replies
        .windows(start.len())
        .position(|window| window == start)
        .is_some_and(|position| replies[position + start.len()..].contains(&b'c'))
}

fn parse_palette(replies: &str) -> Option<TerminalPalette> {
    Some(TerminalPalette {
        green: parse_slot(replies, GREEN_SLOT)?,
        yellow: parse_slot(replies, YELLOW_SLOT)?,
        red: parse_slot(replies, RED_SLOT)?,
    })
}

/// Reads a reply such as `ESC ] 4 ; 2 ; rgb:0000/cdcd/0000 BEL`.
fn parse_slot(replies: &str, slot: u8) -> Option<Rgb> {
    let (_, colour) = replies.split_once(&format!("\x1b]4;{slot};rgb:"))?;
    let mut channels = colour.splitn(3, '/').map(parse_channel);
    Some(Rgb {
        red: channels.next()??,
        green: channels.next()??,
        blue: channels.next()??,
    })
}

/// Terminals report a channel with one to four hex digits; all are scaled to eight bits.
fn parse_channel(text: &str) -> Option<u8> {
    let digits: String = text.chars().take_while(char::is_ascii_hexdigit).collect();
    let digit_count = u32::try_from(digits.len()).ok()?;
    if !(1..=4).contains(&digit_count) {
        return None;
    }
    let channel = u32::from_str_radix(&digits, 16).ok()?;
    let largest = 16_u32.pow(digit_count) - 1;
    u8::try_from(channel * u32::from(u8::MAX) / largest).ok()
}

#[cfg(test)]
mod tests {
    use std::io::Read;
    use std::os::unix::net::UnixStream;

    use super::*;

    const GREEN: Rgb = Rgb {
        red: 0,
        green: 205,
        blue: 0,
    };
    const YELLOW: Rgb = Rgb {
        red: 205,
        green: 205,
        blue: 0,
    };
    const RED: Rgb = Rgb {
        red: 205,
        green: 0,
        blue: 0,
    };
    const COLOUR_REPLIES: &str = "\x1b]4;1;rgb:cdcd/0000/0000\x07\
                                  \x1b]4;2;rgb:0000/cdcd/0000\x1b\\\
                                  \x1b]4;3;rgb:cd/cd/00\x07";
    const ATTRIBUTES_REPLY: &str = "\x1b[?62;22c";

    fn query_answered_with(reply: &str) -> (Option<TerminalPalette>, String) {
        let (ours, mut terminal) = UnixStream::pair().expect("socket pair");
        terminal.write_all(reply.as_bytes()).expect("reply");
        let mut sent = Vec::new();
        let palette = query_over(&ours, &mut sent, REPLY_TIMEOUT).expect("query");
        (palette, String::from_utf8(sent).expect("utf-8 query"))
    }

    #[test]
    fn a_terminal_that_reports_its_colours_gives_the_palette() {
        let (palette, _) = query_answered_with(&format!("{COLOUR_REPLIES}{ATTRIBUTES_REPLY}"));

        let expected = TerminalPalette {
            green: GREEN,
            yellow: YELLOW,
            red: RED,
        };
        assert_eq!(palette, Some(expected));
    }

    #[test]
    fn the_query_asks_for_the_three_colours_and_then_the_device_attributes() {
        let (_, sent) = query_answered_with(ATTRIBUTES_REPLY);

        assert_eq!(sent, "\x1b]4;1;?\x07\x1b]4;2;?\x07\x1b]4;3;?\x07\x1b[c");
    }

    #[test]
    fn a_terminal_that_only_reports_its_attributes_gives_no_palette() {
        let (palette, _) = query_answered_with(ATTRIBUTES_REPLY);

        assert_eq!(palette, None);
    }

    #[test]
    fn a_partly_reported_palette_is_not_used() {
        let reply = format!("\x1b]4;2;rgb:0000/cdcd/0000\x07{ATTRIBUTES_REPLY}");

        let (palette, _) = query_answered_with(&reply);

        assert_eq!(palette, None);
    }

    #[test]
    fn reading_stops_at_the_attributes_reply() {
        let (ours, mut terminal) = UnixStream::pair().expect("socket pair");
        terminal
            .write_all(ATTRIBUTES_REPLY.as_bytes())
            .expect("reply");
        let started = Instant::now();

        read_replies(&ours, REPLY_TIMEOUT).expect("replies");

        assert!(started.elapsed() < REPLY_TIMEOUT);
    }

    #[test]
    fn a_silent_terminal_is_given_up_on() {
        let (mut ours, _terminal) = UnixStream::pair().expect("socket pair");
        ours.set_nonblocking(true).expect("nonblocking");

        let palette = query_over(&ours, std::io::sink(), Duration::from_millis(10)).expect("query");

        assert_eq!(palette, None);
        let unread = ours.read(&mut [0; 1]).map_err(|error| error.kind());
        assert_eq!(unread, Err(std::io::ErrorKind::WouldBlock));
    }

    #[test]
    fn only_the_two_truecolor_names_count_as_truecolor() {
        assert!(is_truecolor("truecolor"));
        assert!(is_truecolor("24bit"));
        assert!(!is_truecolor("256color"));
    }
}

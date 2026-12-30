//! The clipboard: clip.txt in the app's data folder. The keyboard writes it (Copy) and reads it
//! (Paste); scripts/clipboard.sh makes it open to all beforehand, so the app reads it and empties it
//! (Clear) without root. And the simulator's clipboards.

/// The most of clip.txt the panel reads: Copy writes at most 2048 bytes.
const READ_MAX: usize = 8192;

/// What the panel shows of the clipboard.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Clip {
    /// The start of the text (READ_MAX bytes at most), as UTF-8 with stand-ins for bad bytes.
    pub text: String,
    /// The file's length.
    pub bytes: u64,
}

impl Clip {
    pub fn new(start: &[u8], bytes: u64) -> Clip {
        Clip { text: String::from_utf8_lossy(&start[..start.len().min(READ_MAX)]).into_owned(), bytes }
    }

    /// clip.txt, `len` bytes long; a file that cannot be read is an empty clipboard.
    pub fn read(path: &str, len: u64) -> Clip {
        use std::io::Read;
        let mut start = Vec::new();
        match std::fs::File::open(path).and_then(|f| f.take(READ_MAX as u64).read_to_end(&mut start)) {
            Ok(_) => Clip::new(&start, len),
            Err(e) => {
                crate::log!("{path}: {e}");
                Clip::default()
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.bytes == 0
    }

    /// The text's paragraphs, for the panel: line breaks kept, every other control character a space,
    /// the spaces at the ends of lines gone, no empty lines at the start or the end.
    pub fn paragraphs(&self) -> Vec<String> {
        let clean: String = self.text.chars().map(|c| if c != '\n' && c.is_control() { ' ' } else { c }).collect();
        let mut lines: Vec<String> = clean.split('\n').map(|l| l.trim_end().to_string()).collect();
        while lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        let first = lines.iter().position(|l| !l.is_empty()).unwrap_or(lines.len());
        lines.split_off(first)
    }
}

/// The simulator's clipboards: what Copy took in an app, a long text and nothing.
pub const SAMPLES: &[(&str, &str)] = &[
    (
        "text",
        "Torrent server: http://192.168.0.10:8090\nCopied in one app, pasted in another with the TV's own keyboard.",
    ),
    (
        "long",
        "The clipboard holds up to 2 KB: the panel shows its start. Copy takes the whole text of the field being \
         typed in, as the app it belongs to has it, or what was typed into it since the keyboard came up. Paste \
         types the clipboard into the field, at the cursor, as if each letter were pressed.\n\nA second paragraph \
         that the panel has no room for, and a third after it, so that the text goes on well past the card's last \
         line and ends in an ellipsis.",
    ),
    ("empty", ""),
];

pub fn sample(name: &str) -> &'static str {
    SAMPLES.iter().find(|(n, _)| *n == name).map(|(_, s)| *s).unwrap_or(SAMPLES[0].1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paragraphs() {
        let c = Clip::new(b"\n\n  one\ttwo  \r\n\nthree\n\n", 23);
        assert_eq!(c.paragraphs(), ["  one two", "", "three"]);
        assert!(Clip::new(b"\n \n", 3).paragraphs().is_empty());
        assert!(Clip::default().is_empty() && Clip::default().paragraphs().is_empty());
    }

    #[test]
    fn bad_bytes_and_length() {
        let c = Clip::new(&[b'a', 0xff, b'b'], 3);
        assert_eq!(c.text, "a\u{fffd}b");
        let long = vec![b'x'; READ_MAX + 10];
        let c = Clip::new(&long, long.len() as u64);
        assert_eq!((c.text.len(), c.bytes), (READ_MAX, READ_MAX as u64 + 10));
    }

    #[test]
    fn samples() {
        assert!(sample("text").contains("http://"));
        assert_eq!(sample("empty"), "");
        assert_eq!(sample("nope"), sample("text"));
        assert!(sample("long").len() < 2048);
    }
}

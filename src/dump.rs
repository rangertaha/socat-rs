//! The -v and -x data dumps, in socat's format.
//!
//! Every block starts with a header naming the direction (`>` left to
//! right, `<` right to left), the time, the length and the byte offsets in
//! that direction:
//!
//! ```text
//! > 2026/12/15 10:00:00.000123456  length=6 from=0 to=5
//! ```
//!
//! -x alone prints the bytes in hex on one line. -v alone prints the text
//! with `\a`, `\b`, `\v`, `\f`, `\r` and `\\` spelled out and other
//! control and non-ASCII bytes as `.`.
//! Together they print 16 bytes a line, hex then text, and end with `--`.

/// Direction of a transfer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    /// Left address to right address.
    Right,
    /// Right address to left address.
    Left,
}

impl Dir {
    fn index(self) -> usize {
        match self {
            Dir::Right => 0,
            Dir::Left => 1,
        }
    }

    fn arrow(self) -> char {
        match self {
            Dir::Right => '>',
            Dir::Left => '<',
        }
    }
}

/// Keeps the byte offsets of both directions between blocks.
#[derive(Debug, Default)]
pub struct Dumper {
    text: bool,
    hex: bool,
    pos: [u64; 2],
}

impl Dumper {
    pub fn new(text: bool, hex: bool) -> Self {
        Dumper {
            text,
            hex,
            pos: [0, 0],
        }
    }

    pub fn active(&self) -> bool {
        self.text || self.hex
    }

    /// The dump of one block. `stamp` is the date and time as
    /// `YYYY/MM/DD HH:MM:SS` and `micros` the microseconds, which socat
    /// prints with nine digits.
    pub fn block(&mut self, dir: Dir, data: &[u8], stamp: &str, micros: u32) -> String {
        let from = self.pos[dir.index()];
        self.pos[dir.index()] += data.len() as u64;
        if !self.active() || data.is_empty() {
            return String::new();
        }
        let mut out = format!(
            "{} {stamp}.{micros:09}  length={} from={from} to={}\n",
            dir.arrow(),
            data.len(),
            from + data.len() as u64 - 1
        );
        match (self.text, self.hex) {
            (true, true) => {
                for line in lines(data) {
                    let mut hex: String = line.iter().map(|b| format!(" {b:02x}")).collect();
                    while hex.len() < 48 {
                        hex.push(' ');
                    }
                    out.push_str(&hex);
                    out.push_str("  ");
                    out.extend(line.iter().map(|&b| {
                        if (0x20..0x7f).contains(&b) {
                            b as char
                        } else {
                            '.'
                        }
                    }));
                    out.push('\n');
                }
                out.push_str("--\n");
            }
            (false, true) => {
                out.extend(data.iter().map(|b| format!(" {b:02x}")));
                out.push('\n');
            }
            (true, false) => {
                for &b in data {
                    match b {
                        0x07 => out.push_str("\\a"),
                        0x08 => out.push_str("\\b"),
                        0x0b => out.push_str("\\v"),
                        0x0c => out.push_str("\\f"),
                        b'\r' => out.push_str("\\r"),
                        b'\\' => out.push_str("\\\\"),
                        b'\n' | b'\t' | 0x20..=0x7e => out.push(b as char),
                        _ => out.push('.'),
                    }
                }
            }
            (false, false) => unreachable!("checked by active()"),
        }
        out
    }
}

/// Splits data into lines of at most 16 bytes that also end after a
/// newline.
fn lines(data: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let mut start = 0;
    for (i, &b) in data.iter().enumerate() {
        if b == b'\n' || i + 1 - start == 16 {
            out.push(&data[start..=i]);
            start = i + 1;
        }
    }
    if start < data.len() {
        out.push(&data[start..]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: &str = "2026/12/15 08:55:05";

    #[test]
    fn hex_only() {
        let mut d = Dumper::new(false, true);
        assert_eq!(
            d.block(Dir::Right, b"ab", T, 239994),
            "> 2026/12/15 08:55:05.000239994  length=2 from=0 to=1\n 61 62\n"
        );
        assert_eq!(
            d.block(Dir::Right, b"c\n", T, 5),
            "> 2026/12/15 08:55:05.000000005  length=2 from=2 to=3\n 63 0a\n"
        );
        assert_eq!(
            d.block(Dir::Left, b"\x01", T, 0),
            "< 2026/12/15 08:55:05.000000000  length=1 from=0 to=0\n 01\n"
        );
    }

    #[test]
    fn hex_and_text() {
        let mut d = Dumper::new(true, true);
        let data = b"hello world, this is a longer line of text to see wrapping\n\x01\x02";
        let want = "\
> 2026/12/15 08:55:05.000262655  length=61 from=0 to=60
 68 65 6c 6c 6f 20 77 6f 72 6c 64 2c 20 74 68 69  hello world, thi
 73 20 69 73 20 61 20 6c 6f 6e 67 65 72 20 6c 69  s is a longer li
 6e 65 20 6f 66 20 74 65 78 74 20 74 6f 20 73 65  ne of text to se
 65 20 77 72 61 70 70 69 6e 67 0a                 e wrapping.
 01 02                                            ..
--
";
        assert_eq!(d.block(Dir::Right, data, T, 262655), want);
        assert_eq!(
            d.block(Dir::Left, b"a\tb\x7f\x80 ~", T, 911917),
            "< 2026/12/15 08:55:05.000911917  length=7 from=0 to=6\n 61 09 62 7f 80 20 7e                             a.b.. ~\n--\n"
        );
    }

    #[test]
    fn text_only() {
        let mut d = Dumper::new(true, false);
        assert_eq!(
            d.block(Dir::Right, b"ab", T, 1),
            "> 2026/12/15 08:55:05.000000001  length=2 from=0 to=1\nab"
        );
        assert_eq!(
            d.block(Dir::Right, b"x\ty\x7f\xc3\xa9\r\n", T, 2),
            "> 2026/12/15 08:55:05.000000002  length=8 from=2 to=9\nx\ty...\\r\n"
        );
        assert_eq!(
            d.block(Dir::Left, b"\x07\x08\x0b\x0c\\\x01", T, 3),
            "< 2026/12/15 08:55:05.000000003  length=6 from=0 to=5\n\\a\\b\\v\\f\\\\."
        );
    }

    #[test]
    fn nothing_when_off_or_empty() {
        let mut d = Dumper::new(false, false);
        assert!(!d.active());
        assert_eq!(d.block(Dir::Right, b"abc", T, 0), "");
        let mut d = Dumper::new(true, true);
        assert_eq!(d.block(Dir::Right, b"", T, 0), "");
        // Offsets still advance while dumping is off.
        let mut d = Dumper::new(false, false);
        d.block(Dir::Left, b"abc", T, 0);
        assert_eq!(d.pos, [0, 3]);
    }

    #[test]
    fn line_splitting() {
        assert_eq!(lines(b"a\nb"), vec![&b"a\n"[..], &b"b"[..]]);
        assert_eq!(lines(&[b'x'; 16]).len(), 1);
        assert_eq!(lines(&[b'x'; 17]).len(), 2);
        let mut sixteen = vec![b'x'; 15];
        sixteen.push(b'\n');
        assert_eq!(lines(&sixteen).len(), 1);
        assert!(lines(b"").is_empty());
    }
}

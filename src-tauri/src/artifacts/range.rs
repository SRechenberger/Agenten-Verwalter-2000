//! `Range` für Rohdateien des Artefakt-Servers (ADR 091): Welche Spanne verlangt der Kopf, und nur
//! diese Spanne wird gelesen und gestreamt. Ohne Spanne spult ein `<video>` in WebKit und WebView2
//! nicht.
use std::io::{self, Read, Seek, SeekFrom, Write};

/// Was ein `Range`-Kopf von einer Datei verlangt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Span {
    /// Kein Kopf, andere Einheit oder mehrere Spannen: die ganze Datei mit 200 (RFC 9110 erlaubt das).
    Whole,
    /// Erstes und letztes Byte, beide eingeschlossen; ein offenes Ende läuft bis zum letzten Byte.
    Part { first: u64, last: u64 },
    /// Eine Spanne, die unlesbar ist oder außerhalb der Datei liegt: 416.
    Unsatisfiable,
}

/// Die Spanne, die `header` von einer Datei der Größe `size` verlangt. Erlaubt sind `bytes=a-b`,
/// `bytes=a-` und `bytes=-n`; ein Ende hinter der Datei wird gekappt.
pub fn parse(header: &str, size: u64) -> Span {
    let Some(spec) = header
        .get(..6)
        .filter(|unit: &&str| unit.eq_ignore_ascii_case("bytes="))
        .map(|_| &header[6..])
    else {
        return Span::Whole;
    };
    if spec.contains(',') {
        return Span::Whole;
    }
    let Some((first_text, last_text)) = spec.split_once('-') else {
        return Span::Unsatisfiable;
    };
    let Some(end) = size.checked_sub(1) else {
        return Span::Unsatisfiable;
    };
    let (first, last) = if first_text.is_empty() {
        // `-<n>`: die letzten n Bytes.
        match number(last_text).filter(|length: &u64| *length > 0) {
            Some(length) => (size.saturating_sub(length), end),
            None => return Span::Unsatisfiable,
        }
    } else {
        let Some(first) = number(first_text) else {
            return Span::Unsatisfiable;
        };
        let last = if last_text.is_empty() {
            end
        } else {
            match number(last_text) {
                Some(requested) => requested.min(end),
                None => return Span::Unsatisfiable,
            }
        };
        (first, last)
    };
    if first > last {
        return Span::Unsatisfiable;
    }
    Span::Part { first, last }
}

/// Nur Ziffern: `parse` allein nähme auch ein `+` an.
fn number(text: &str) -> Option<u64> {
    if text.is_empty() || !text.bytes().all(|byte: u8| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// Kopiert höchstens `len` Bytes ab `first` nach `out`: `seek`, `take`, `io::copy` — ohne die Spanne
/// im Speicher zu halten. Liefert, wie viele Bytes kamen; weniger heißt, die Datei ist kürzer geworden.
pub fn copy_span<R: Read + Seek, W: Write + ?Sized>(
    reader: &mut R,
    first: u64,
    len: u64,
    out: &mut W,
) -> io::Result<u64> {
    reader.seek(SeekFrom::Start(first))?;
    io::copy(&mut reader.take(len), out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: u64 = 1000;

    fn part(first: u64, last: u64) -> Span {
        Span::Part { first, last }
    }

    #[test]
    fn a_closed_range_is_that_range() {
        assert_eq!(parse("bytes=0-99", SIZE), part(0, 99));
        assert_eq!(parse("bytes=500-500", SIZE), part(500, 500));
    }

    #[test]
    fn an_open_range_runs_to_the_end_of_the_file() {
        assert_eq!(parse("bytes=900-", SIZE), part(900, 999));
    }

    #[test]
    fn a_suffix_range_is_the_last_n_bytes_and_longer_than_the_file_is_the_whole_file() {
        assert_eq!(parse("bytes=-100", SIZE), part(900, 999));
        assert_eq!(parse("bytes=-5000", SIZE), part(0, 999));
    }

    #[test]
    fn an_end_beyond_the_file_is_cut_to_the_last_byte() {
        assert_eq!(parse("bytes=990-5000", SIZE), part(990, 999));
    }

    #[test]
    fn a_suffix_of_zero_bytes_is_unsatisfiable() {
        assert_eq!(parse("bytes=-0", SIZE), Span::Unsatisfiable);
    }

    #[test]
    fn a_start_after_the_end_is_unsatisfiable() {
        assert_eq!(parse("bytes=50-10", SIZE), Span::Unsatisfiable);
    }

    #[test]
    fn a_start_at_or_beyond_the_size_is_unsatisfiable() {
        assert_eq!(parse("bytes=1000-", SIZE), Span::Unsatisfiable);
        assert_eq!(parse("bytes=1000-1010", SIZE), Span::Unsatisfiable);
        assert_eq!(parse("bytes=5000-", SIZE), Span::Unsatisfiable);
    }

    #[test]
    fn an_empty_file_has_no_satisfiable_range() {
        for header in ["bytes=0-", "bytes=0-0", "bytes=-1"] {
            assert_eq!(parse(header, 0), Span::Unsatisfiable, "{header}");
        }
    }

    #[test]
    fn several_ranges_send_the_whole_file() {
        assert_eq!(parse("bytes=0-10,20-30", SIZE), Span::Whole);
    }

    #[test]
    fn another_unit_sends_the_whole_file() {
        assert_eq!(parse("items=0-10", SIZE), Span::Whole);
        assert_eq!(parse("", SIZE), Span::Whole);
    }

    #[test]
    fn a_sign_a_space_or_no_dash_is_unsatisfiable() {
        for header in [
            "bytes=+5-10",
            "bytes=5-+10",
            "bytes= 5-10",
            "bytes=5 -10",
            "bytes=5",
            "bytes=-",
            "bytes=a-b",
        ] {
            assert_eq!(parse(header, SIZE), Span::Unsatisfiable, "{header}");
        }
    }

    #[test]
    fn the_unit_is_read_without_regard_to_case() {
        assert_eq!(parse("Bytes=0-9", SIZE), part(0, 9));
    }

    #[test]
    fn an_open_end_runs_to_the_last_byte_of_a_large_file() {
        let size = 20 * 1024 * 1024;
        assert_eq!(parse("bytes=100-", size), part(100, size - 1));
        assert_eq!(parse("bytes=0-", size), part(0, size - 1));
        assert_eq!(parse("bytes=0-19999999", size), part(0, 19_999_999));
        assert_eq!(
            parse("bytes=-10485760", size),
            part(10 * 1024 * 1024, size - 1)
        );
    }

    /// Ein Leser über `size` Nullen, der zählt, wie viel er hergegeben hat.
    struct Counting {
        size: u64,
        at: u64,
        read: u64,
    }

    impl Read for Counting {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let left = usize::try_from(self.size - self.at).unwrap_or(usize::MAX);
            let count = buf.len().min(left);
            buf[..count].fill(0);
            self.at += count as u64;
            self.read += count as u64;
            Ok(count)
        }
    }

    impl Seek for Counting {
        fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
            if let SeekFrom::Start(at) = position {
                self.at = at;
            }
            Ok(self.at)
        }
    }

    #[test]
    fn a_span_of_100_bytes_out_of_20_mib_reads_at_most_100_bytes() {
        let size = 20 * 1024 * 1024;
        let mut reader = Counting {
            size,
            at: 0,
            read: 0,
        };
        let Span::Part { first, last } = parse("bytes=5000000-5000099", size) else {
            panic!("erfüllbar");
        };
        let mut body = Vec::new();
        let copied = copy_span(&mut reader, first, last - first + 1, &mut body).expect("lesbar");
        assert_eq!((copied, body.len()), (100, 100));
        assert!(reader.read <= 100, "gelesen: {}", reader.read);
    }

    #[test]
    fn a_span_copies_the_bytes_at_that_place() {
        let mut reader = io::Cursor::new((0u8..=255).collect::<Vec<u8>>());
        let mut body = Vec::new();
        assert_eq!(copy_span(&mut reader, 10, 3, &mut body).expect("lesbar"), 3);
        assert_eq!(body, [10, 11, 12]);
    }

    #[test]
    fn a_file_that_got_shorter_copies_what_is_left() {
        let mut reader = io::Cursor::new(vec![7u8; 5]);
        let mut body = Vec::new();
        assert_eq!(copy_span(&mut reader, 3, 10, &mut body).expect("lesbar"), 2);
    }
}

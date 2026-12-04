//! `Range` für Rohdateien des Artefakt-Servers (ADR 091): Welche Spanne verlangt der Kopf, und nur
//! diese Spanne wird gelesen. Ohne Spanne spult ein `<video>` in WebKit und WebView2 nicht.
use std::io::{self, Read, Seek, SeekFrom};

/// Mehr als so viele Bytes geht nie in eine Antwort auf `Range`, auch bei offenem Ende: Der Leser
/// fragt weiter, wenn er mehr braucht.
pub const MAX_RANGE_BYTES: u64 = 8 * 1024 * 1024;

/// Was ein `Range`-Kopf von einer Datei verlangt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Span {
    /// Kein Kopf, andere Einheit oder mehrere Spannen: die ganze Datei mit 200 (RFC 9110 erlaubt das).
    Whole,
    /// Erstes und letztes Byte, beide eingeschlossen, höchstens `MAX_RANGE_BYTES` lang.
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
    // `first <= last < size`, die Summe läuft also nicht über.
    Span::Part {
        first,
        last: last.min(first + (MAX_RANGE_BYTES - 1)),
    }
}

/// Nur Ziffern: `parse` allein nähme auch ein `+` an.
fn number(text: &str) -> Option<u64> {
    if text.is_empty() || !text.bytes().all(|byte: u8| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// Liest genau `len` Bytes ab `first`: öffnen, `seek`, `take` — nie die ganze Datei.
pub fn read_span<R: Read + Seek>(reader: &mut R, first: u64, len: u64) -> io::Result<Vec<u8>> {
    reader.seek(SeekFrom::Start(first))?;
    let mut bytes = Vec::new();
    reader.take(len).read_to_end(&mut bytes)?;
    Ok(bytes)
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
    fn an_open_end_stops_at_eight_mib() {
        let size = 20 * 1024 * 1024;
        assert_eq!(
            parse("bytes=100-", size),
            part(100, 100 + MAX_RANGE_BYTES - 1)
        );
        assert_eq!(
            parse("bytes=0-", size),
            part(0, MAX_RANGE_BYTES - 1),
            "Content-Range nennt das gekappte Ende"
        );
        // Auch ein ausdrückliches Ende und ein Suffix werden gekappt.
        assert_eq!(
            parse("bytes=0-19999999", size),
            part(0, MAX_RANGE_BYTES - 1)
        );
        assert_eq!(
            parse("bytes=-10485760", size),
            part(10 * 1024 * 1024, 10 * 1024 * 1024 + MAX_RANGE_BYTES - 1)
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
        let body = read_span(&mut reader, first, last - first + 1).expect("lesbar");
        assert_eq!(body.len(), 100);
        assert!(reader.read <= 100, "gelesen: {}", reader.read);
    }

    #[test]
    fn an_open_end_reads_eight_mib_and_no_more() {
        let size = 20 * 1024 * 1024;
        let mut reader = Counting {
            size,
            at: 0,
            read: 0,
        };
        let Span::Part { first, last } = parse("bytes=1000-", size) else {
            panic!("erfüllbar");
        };
        let body = read_span(&mut reader, first, last - first + 1).expect("lesbar");
        assert_eq!(body.len() as u64, MAX_RANGE_BYTES);
        assert_eq!(reader.read, MAX_RANGE_BYTES);
    }

    #[test]
    fn a_span_reads_the_bytes_at_that_place() {
        let mut reader = io::Cursor::new((0u8..=255).collect::<Vec<u8>>());
        assert_eq!(read_span(&mut reader, 10, 3).expect("lesbar"), [10, 11, 12]);
    }
}

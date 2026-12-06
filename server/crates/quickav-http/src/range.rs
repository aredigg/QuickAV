//! `Range` request headers (RFC 9110 §14), single byte ranges only.

/// How a `Range` header applies to a resource of known size.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RangeOutcome {
    /// No (usable) range: send the whole resource with 200. Covers absent, malformed and
    /// multi-range headers, which RFC 9110 allows a server to ignore.
    Full,
    /// Send bytes `start..=end` with 206.
    Partial {
        /// First byte, inclusive.
        start: u64,
        /// Last byte, inclusive.
        end: u64,
    },
    /// The range starts beyond the end: answer 416 with `Content-Range: bytes */size`.
    Unsatisfiable,
}

/// Evaluates a `Range` header value against a resource of `size` bytes.
#[must_use]
pub fn evaluate(header: Option<&str>, size: u64) -> RangeOutcome {
    let Some(header) = header else {
        return RangeOutcome::Full;
    };
    let Some((unit, spec)) = header.trim().split_once('=') else {
        return RangeOutcome::Full;
    };
    if !unit.trim().eq_ignore_ascii_case("bytes") || spec.contains(',') {
        return RangeOutcome::Full;
    }
    let Some((first, last)) = spec.trim().split_once('-') else {
        return RangeOutcome::Full;
    };
    let parse = |text: &str| -> Option<Option<u64>> {
        let text = text.trim();
        if text.is_empty() {
            Some(None)
        } else if text.bytes().all(|b| b.is_ascii_digit()) {
            text.parse().ok().map(Some)
        } else {
            None
        }
    };
    let (Some(first), Some(last)) = (parse(first), parse(last)) else {
        return RangeOutcome::Full;
    };
    match (first, last) {
        (Some(start), last) => {
            if last.is_some_and(|last| last < start) {
                return RangeOutcome::Full;
            }
            if start >= size {
                return RangeOutcome::Unsatisfiable;
            }
            let end = last.map_or(size - 1, |last| last.min(size - 1));
            RangeOutcome::Partial { start, end }
        }
        (None, Some(suffix)) => {
            if suffix == 0 || size == 0 {
                return RangeOutcome::Unsatisfiable;
            }
            RangeOutcome::Partial {
                start: size.saturating_sub(suffix),
                end: size - 1,
            }
        }
        (None, None) => RangeOutcome::Full,
    }
}

/// Table-driven tests (ported from ApusDLNA's `parseRange`, plus the 416 cases).
#[cfg(test)]
mod tests {
    use super::{RangeOutcome, evaluate};

    /// Every documented form, including 64-bit sizes of 8K files.
    #[test]
    fn range_table() {
        use RangeOutcome::{Full, Partial, Unsatisfiable};
        let cases: [(Option<&str>, u64, RangeOutcome); 17] = [
            (None, 10, Full),
            (Some("bytes=0-4"), 10, Partial { start: 0, end: 4 }),
            (Some("bytes=5-"), 10, Partial { start: 5, end: 9 }),
            (Some("bytes=5-99"), 10, Partial { start: 5, end: 9 }),
            (Some("bytes=-3"), 10, Partial { start: 7, end: 9 }),
            (Some("bytes=-30"), 10, Partial { start: 0, end: 9 }),
            (Some("bytes=0-0"), 10, Partial { start: 0, end: 0 }),
            (Some("Bytes = 2 - 3"), 10, Partial { start: 2, end: 3 }),
            (Some("bytes=0-1,3-4"), 10, Full),
            (Some("units=0-1"), 10, Full),
            (Some("bytes=a-b"), 10, Full),
            (Some("bytes=9-5"), 10, Full),
            (Some("bytes=-"), 10, Full),
            (Some("bytes=-0"), 10, Unsatisfiable),
            (Some("bytes=10-"), 10, Unsatisfiable),
            (Some("bytes=0-"), 0, Unsatisfiable),
            (
                Some("bytes=68719476736-"),
                80_000_000_000,
                Partial {
                    start: 68_719_476_736,
                    end: 79_999_999_999,
                },
            ),
        ];
        for (header, size, expected) in cases {
            assert_eq!(evaluate(header, size), expected, "{header:?} of {size}");
        }
    }
}

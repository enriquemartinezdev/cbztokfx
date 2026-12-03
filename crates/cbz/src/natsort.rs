//! Natural sort for page paths: digit-run-aware, overflow-safe,
//! case-insensitive with a case-sensitive tie-break.

use std::cmp::Ordering;

/// Case-insensitive natural compare (page paths). Ties are broken by the
/// case-sensitive comparison so the order is total and deterministic.
pub fn cmp_natural_ci(a: &str, b: &str) -> Ordering {
    cmp_tokens(a, b, true).then_with(|| cmp_tokens(a, b, false))
}

/// Tokenize into maximal digit runs and non-digit runs; digit runs
/// compare numerically (overflow-safe: by stripped length, then bytes),
/// non-digit runs byte-wise (optionally case-folded).
fn cmp_tokens(a: &str, b: &str, fold: bool) -> Ordering {
    let mut ta = tokens(a);
    let mut tb = tokens(b);
    loop {
        match (ta.next(), tb.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) => {
                let ord = match (x, y) {
                    (Token::Digits(dx), Token::Digits(dy)) => cmp_digit_runs(dx, dy),
                    (Token::Text(sx), Token::Text(sy)) => cmp_text(sx, sy, fold),
                    // Mixed token kinds: fall back to a byte compare of
                    // the runs (digits sort before letters, as in ASCII).
                    (x, y) => cmp_text(x.as_str(), y.as_str(), fold),
                };
                if ord != Ordering::Equal {
                    return ord;
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Token<'a> {
    Digits(&'a str),
    Text(&'a str),
}

impl<'a> Token<'a> {
    fn as_str(&self) -> &'a str {
        match self {
            Token::Digits(s) | Token::Text(s) => s,
        }
    }
}

fn tokens(s: &str) -> impl Iterator<Item = Token<'_>> {
    let bytes = s.as_bytes();
    let mut pos = 0;
    std::iter::from_fn(move || {
        if pos >= bytes.len() {
            return None;
        }
        let start = pos;
        let is_digit = bytes[pos].is_ascii_digit();
        while pos < bytes.len() && bytes[pos].is_ascii_digit() == is_digit {
            pos += 1;
        }
        let run = &s[start..pos];
        Some(if is_digit {
            Token::Digits(run)
        } else {
            Token::Text(run)
        })
    })
}

/// Numeric compare without parsing (overflow-safe for arbitrarily long
/// digit runs): strip leading zeros, compare lengths, then bytes. Runs
/// that are numerically equal but written differently ("007" vs "7")
/// compare by the shorter (fewer leading zeros) first for determinism.
fn cmp_digit_runs(a: &str, b: &str) -> Ordering {
    let sa = a.trim_start_matches('0');
    let sb = b.trim_start_matches('0');
    sa.len()
        .cmp(&sb.len())
        .then_with(|| sa.cmp(sb))
        .then_with(|| a.len().cmp(&b.len()))
}

fn cmp_text(a: &str, b: &str, fold: bool) -> Ordering {
    if fold {
        let fa = a.bytes().map(|c| c.to_ascii_lowercase());
        let fb = b.bytes().map(|c| c.to_ascii_lowercase());
        fa.cmp(fb)
    } else {
        a.as_bytes().cmp(b.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digit_runs_numeric() {
        assert_eq!(cmp_natural_ci("c2", "c10"), Ordering::Less);
        assert_eq!(cmp_natural_ci("rsrc9", "rsrc10"), Ordering::Less);
        assert_eq!(cmp_natural_ci("a", "a1"), Ordering::Less);
        assert_eq!(cmp_natural_ci("a1", "a1"), Ordering::Equal);
    }

    #[test]
    fn overflow_safe() {
        let big_a = format!("p{}", "9".repeat(40));
        let big_b = format!("p1{}", "0".repeat(40));
        assert_eq!(cmp_natural_ci(&big_a, &big_b), Ordering::Less);
    }

    #[test]
    fn leading_zeros_deterministic() {
        assert_eq!(cmp_natural_ci("a007", "a7"), Ordering::Greater);
        assert_eq!(cmp_natural_ci("a7", "a007"), Ordering::Less);
    }

    #[test]
    fn case_rules() {
        assert_eq!(cmp_natural_ci("Page2.jpg", "page10.jpg"), Ordering::Less);
        assert_eq!(cmp_natural_ci("B", "a"), Ordering::Greater);
        // equal ignoring case: uppercase first (byte order), never Equal
        assert_eq!(cmp_natural_ci("A", "a"), Ordering::Less);
    }
}

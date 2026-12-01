//! Ordering file names as a person reads them: `page2` before `page10`.

use std::cmp::Ordering;

/// Compares `a` and `b` with runs of digits compared as numbers.
pub(crate) fn natural_cmp(a: &str, b: &str) -> Ordering {
    let mut left = chunks(a);
    let mut right = chunks(b);
    loop {
        match (left.next(), right.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(left), Some(right)) => match left.cmp(&right) {
                Ordering::Equal => {}
                other => return other,
            },
        }
    }
}

/// A run of digits or a run of other characters.
#[derive(Debug, PartialEq, Eq)]
enum Chunk {
    Number(u128, usize),
    Word(String),
}

impl Ord for Chunk {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Number(left, left_len), Self::Number(right, right_len)) => left
                .cmp(right)
                // `01` and `1` are the same number; the shorter run first.
                .then_with(|| left_len.cmp(right_len)),
            (Self::Number(..), Self::Word(_)) => Ordering::Less,
            (Self::Word(_), Self::Number(..)) => Ordering::Greater,
            (Self::Word(left), Self::Word(right)) => left.cmp(right),
        }
    }
}

impl PartialOrd for Chunk {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// The alternating runs of `text`.
fn chunks(text: &str) -> impl Iterator<Item = Chunk> + '_ {
    let mut rest = text;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let digits = rest.starts_with(|character: char| character.is_ascii_digit());
        let end = rest
            .char_indices()
            .find(|(_, character)| character.is_ascii_digit() != digits)
            .map_or(rest.len(), |(index, _)| index);
        let (chunk, tail) = rest.split_at(end);
        rest = tail;
        Some(if digits {
            Chunk::Number(chunk.parse().unwrap_or(u128::MAX), chunk.len())
        } else {
            Chunk::Word(chunk.to_lowercase())
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sorted(mut names: Vec<&str>) -> Vec<&str> {
        names.sort_by(|a, b| natural_cmp(a, b));
        names
    }

    #[test]
    fn digits_compare_as_numbers() {
        assert_eq!(
            sorted(vec!["p10.jpg", "p2.jpg", "p1.jpg"]),
            ["p1.jpg", "p2.jpg", "p10.jpg"]
        );
    }

    #[test]
    fn zero_padding_does_not_change_the_number() {
        assert_eq!(sorted(vec!["p01.jpg", "p1.jpg"]), ["p1.jpg", "p01.jpg"]);
    }

    #[test]
    fn text_compares_case_insensitively() {
        assert_eq!(sorted(vec!["B.jpg", "a.jpg"]), ["a.jpg", "B.jpg"]);
    }
}

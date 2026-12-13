//! Conservative volume markers for local books with no series metadata.

/// Only accept explicit volume labels. Bare years and chapter numbers often
/// belong to the title, and decimal side stories cannot fit a u32 index.
pub(super) fn infer(title: &str) -> Option<(String, u32)> {
    let normalized: String = title
        .trim()
        .chars()
        .map(|c| match c {
            '０'..='９' => char::from_u32(c as u32 - '０' as u32 + '0' as u32).unwrap_or(c),
            _ => c.to_ascii_lowercase(),
        })
        .collect();
    let (name, number) = if let Some((name, suffix)) = normalized.rsplit_once('第') {
        let end = suffix.find(['卷', '巻', '册', '冊'])?;
        (name, suffix[..end].trim())
    } else {
        let (name, suffix) = [" volume ", " vol.", " vol ", " book "]
            .iter()
            .find_map(|marker| normalized.rsplit_once(marker))?;
        (name, suffix.trim())
    };
    let index = number.parse::<u32>().ok().or_else(|| chinese(number))?;
    // Full-width digits shrink when normalized. Apply the character count to
    // the original title so leading numbers and their typography survive.
    let original = title.trim();
    let end = original.char_indices().nth(name.chars().count())?.0;
    let series = original
        .get(..end)?
        .trim_end_matches([' ', '-', '_', '·', '：', ':', '　']);
    (!series.is_empty() && index > 0).then(|| (series.to_owned(), index))
}

fn chinese(s: &str) -> Option<u32> {
    let digit = |v: &str| {
        ["零", "一", "二", "三", "四", "五", "六", "七", "八", "九"]
            .iter()
            .position(|n| *n == v)
            .map(|i| i as u32)
    };
    if let Some((a, b)) = s.split_once('十') {
        let tens = if a.is_empty() { 1 } else { digit(a)? };
        let units = if b.is_empty() { 0 } else { digit(b)? };
        Some(tens * 10 + units)
    } else {
        digit(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explicit_volumes_only() {
        for (title, name, index) in [
            ("２０２５年の駅 第１２巻", "２０２５年の駅", 12),
            ("雪国 第１２巻 冬", "雪国", 12),
            ("雪国第二十一卷", "雪国", 21),
            ("The River Vol. 009", "The River", 9),
            ("The River Book 2", "The River", 2),
            ("雪国 第十冊", "雪国", 10),
        ] {
            assert_eq!(infer(title), Some((name.into(), index)));
        }
        for title in [
            "1984",
            "雪国 2025",
            "雪国 第0卷",
            "雪国 第1.5卷",
            "雪国 第3章",
            "第一卷",
            "A Vol. 1.5",
        ] {
            assert_eq!(infer(title), None);
        }
    }
}

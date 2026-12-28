//! Text that is written from right to left: the order in which its letters stand, and how Arabic letters join.

use std::borrow::Cow;

use unicode_bidi::BidiInfo;

/// Arabic letters have up to four forms, which Unicode lists one after the other from here on: alone, at the end, at the start and in the middle.
/// Those with two forms do not join the next letter.
const FORMS: u32 = 0xfe80;
/// First letter of each row, how many letters it has, and how many forms each of them.
const ROWS: [(u32, u32, u32); 13] = [
    (0x621, 1, 1),
    (0x622, 4, 2),
    (0x626, 1, 4),
    (0x627, 1, 2),
    (0x628, 1, 4),
    (0x629, 1, 2),
    (0x62a, 5, 4),
    (0x62f, 4, 2),
    (0x633, 8, 4),
    (0x641, 7, 4),
    (0x648, 2, 2),
    (0x64a, 1, 4),
    // Lengthens a line between two letters.
    (0x640, 1, 0),
];
/// Letters of Persian and Urdu, their first form and how many there are.
const OTHERS: [(char, u32, u32); 6] =
    [('پ', 0xfb56, 4), ('چ', 0xfb7a, 4), ('ژ', 0xfb8a, 2), ('ک', 0xfb8e, 4), ('گ', 0xfb92, 4), ('ی', 0xfbfc, 4)];

/// The first form of a letter and how many it has.
fn forms(letter: char) -> Option<(u32, u32)> {
    if let Some(other) = OTHERS.iter().find(|o| o.0 == letter) {
        return Some((other.1, other.2));
    }
    let mut form = FORMS;
    for (first, count, each) in ROWS {
        if (first..first + count).contains(&u32::from(letter)) {
            return Some((form + (u32::from(letter) - first) * each, each));
        }
        form += count * each;
    }
    None
}

/// Signs above and below letters, which do not part them.
fn is_mark(letter: char) -> bool {
    matches!(letter, '\u{64b}'..='\u{65f}' | '\u{670}')
}

/// Letters as they join, each with its place in the text.
fn join(letters: &[(char, usize)]) -> Vec<(char, usize)> {
    // Four forms join on both sides, two only the letter before. The one that lengthens joins everything.
    let ahead = |l: char| l == 'ـ' || forms(l).is_some_and(|f| f.1 == 4);
    let back = |l: char| l == 'ـ' || forms(l).is_some_and(|f| f.1 >= 2);
    let mut out = Vec::with_capacity(letters.len());
    let mut i = 0;
    while i < letters.len() {
        let (letter, place) = letters[i];
        let before = letters[..i].iter().rev().map(|l| l.0).find(|l| !is_mark(*l));
        let next = letters[i + 1..].iter().map(|l| l.0).find(|l| !is_mark(*l));
        let joined = before.is_some_and(ahead);
        i += 1;
        // Lam and alef are one sign.
        let alef = letters.get(i).and_then(|l| "آأإا".chars().position(|a| a == l.0)).filter(|_| letter == 'ل');
        let form = match (alef, forms(letter)) {
            (Some(alef), _) => {
                i += 1;
                Some(0xfef5 + 2 * alef as u32 + u32::from(joined))
            }
            (None, Some((first, count))) if count > 0 => {
                let joins = count == 4 && next.is_some_and(back);
                Some(first + u32::from(joined && count > 1) + 2 * u32::from(joins))
            }
            _ => None,
        };
        out.push((form.and_then(char::from_u32).unwrap_or(letter), place));
    }
    out
}

fn mirrored(letter: char) -> char {
    const PAIRS: &str = "()[]{}<>«»";
    let Some(i) = PAIRS.chars().position(|p| p == letter) else { return letter };
    PAIRS.chars().nth(i ^ 1).unwrap_or(letter)
}

/// The letters as they stand from left to right, each with its place in the text, counted in letters. None if that is how they are written.
pub fn visual(text: &str) -> Option<Vec<(char, usize)>> {
    let leftward = |c| matches!(c, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{feff}');
    if !text.contains(leftward) {
        return None;
    }
    let info = BidiInfo::new(text, None);
    let mut out = Vec::new();
    for paragraph in &info.paragraphs {
        let (levels, runs) = info.visual_runs(paragraph, paragraph.range.clone());
        for run in runs {
            let first = text[..run.start].chars().count();
            let mut letters: Vec<_> = text[run.clone()].chars().zip(first..).collect();
            if levels[run.start].is_rtl() {
                letters = join(&letters);
                letters.reverse();
                letters.iter_mut().for_each(|l| l.0 = mirrored(l.0));
            }
            out.extend(letters);
        }
    }
    Some(out)
}

/// The same without the places.
pub fn line(text: &str) -> Cow<'_, str> {
    visual(text).map_or(Cow::Borrowed(text), |letters| Cow::Owned(letters.into_iter().map(|l| l.0).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_stand_from_right_to_left_and_join() {
        assert!(visual("Frost (1)").is_none());
        // Hebrew: turned round, with numbers as they are and brackets that still open towards their words.
        assert_eq!(line("שלום (12)"), "(12) םולש");
        assert_eq!(line("Frost שלום!"), "Frost םולש!");
        // Seen, lam-alef and meem: start, one sign for two letters that ends the join, and a letter alone.
        assert_eq!(line("سلام"), "\u{fee1}\u{fefc}\u{feb3}");
        // The last of the regular forms is the one that Unicode has there.
        assert_eq!(line("ي"), "\u{fef1}");
        assert_eq!(line("بيت"), "\u{fe96}\u{fef4}\u{fe91}");
        assert_eq!(visual("aשb").unwrap(), [('a', 0), ('ש', 1), ('b', 2)]);
    }
}

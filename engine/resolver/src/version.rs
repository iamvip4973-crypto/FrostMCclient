//! Versions, and the two ways in which mods say which ones they accept.

use std::cmp::Ordering;

/// Numbers, then a name of a preview. What follows a `+` does not count.
#[derive(Debug, PartialEq)]
struct Version {
    numbers: Vec<u64>,
    preview: Option<String>,
}

/// None for versions without a number at the front, which nothing can be said about.
fn parse(text: &str) -> Option<Version> {
    let text = text.trim().split('+').next()?;
    let (numbers, preview) = match text.split_once('-') {
        Some((numbers, preview)) => (numbers, Some(preview.to_owned())),
        None => (text, None),
    };
    let numbers: Option<Vec<u64>> = numbers.split('.').map(|n| n.parse().ok()).collect();
    Some(Version { numbers: numbers?, preview })
}

fn part_order(a: &str, b: &str) -> Ordering {
    match (a.parse::<u64>(), b.parse::<u64>()) {
        (Ok(a), Ok(b)) => a.cmp(&b),
        (Ok(_), Err(_)) => Ordering::Less,
        (Err(_), Ok(_)) => Ordering::Greater,
        _ => a.cmp(b),
    }
}

fn order(a: &Version, b: &Version) -> Ordering {
    let longest = a.numbers.len().max(b.numbers.len());
    let at = |v: &Version, i: usize| v.numbers.get(i).copied().unwrap_or(0);
    let numbers = (0..longest).map(|i| at(a, i).cmp(&at(b, i))).find(|o| o.is_ne());
    numbers.unwrap_or_else(|| match (&a.preview, &b.preview) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(a), Some(b)) => {
            let (mut a, mut b) = (a.split('.'), b.split('.'));
            loop {
                match (a.next(), b.next()) {
                    (None, None) => return Ordering::Equal,
                    // An empty name ("1.2-") is before all previews.
                    (Some(a), None) => return if a.is_empty() { Ordering::Less } else { Ordering::Greater },
                    (None, Some(_)) => return Ordering::Less,
                    (Some(a), Some(b)) if a != b => return part_order(a, b),
                    _ => {}
                }
            }
        }
    })
}

/// Below the next step of the number at `place`: `1.4` and place 0 end before `2`.
fn before_next(v: &Version, start: &Version, place: usize) -> bool {
    let mut end = start.numbers.clone();
    end.resize(place + 1, 0);
    end[place] += 1;
    order(v, &Version { numbers: end, preview: Some(String::new()) }).is_lt()
}

/// One condition of a `fabric.mod.json` or `quilt.mod.json`.
fn condition(version: &str, found: Option<&Version>, text: &str) -> Option<bool> {
    let operators = [">=", "<=", ">", "<", "=", "~", "^"];
    let (operator, wanted) =
        operators.iter().find_map(|o| text.strip_prefix(o).map(|rest| (*o, rest.trim()))).unwrap_or(("", text));
    if matches!(wanted, "*" | "") {
        return Some(true);
    }
    // `1.2.x` is any version that starts with 1.2.
    let stem = wanted.trim_end_matches(".x").trim_end_matches(".X").trim_end_matches(".*");
    if stem.len() < wanted.len() {
        let (start, v) = (parse(stem)?, found?);
        return Some(
            order(v, &Version { preview: Some(String::new()), numbers: start.numbers.clone() }).is_ge()
                && before_next(v, &start, start.numbers.len() - 1),
        );
    }
    if matches!(operator, "" | "=") && version == wanted {
        return Some(true);
    }
    let (wanted, v) = (parse(wanted)?, found?);
    let than = order(v, &wanted);
    Some(match operator {
        ">=" => than.is_ge(),
        "<=" => than.is_le(),
        ">" => than.is_gt(),
        "<" => than.is_lt(),
        "~" => than.is_ge() && before_next(v, &wanted, 1.min(wanted.numbers.len() - 1)),
        "^" => than.is_ge() && before_next(v, &wanted, 0),
        _ => than.is_eq(),
    })
}

/// Fabric's and Quilt's form: `>=1.2 <2`. None if it cannot be told.
pub fn fits_fabric(version: &str, range: &str) -> Option<bool> {
    let found = parse(version);
    let mut all = Some(true);
    for part in range.split_whitespace() {
        match condition(version, found.as_ref(), part) {
            Some(false) => return Some(false),
            None => all = None,
            Some(true) => {}
        }
    }
    all
}

/// Forge's and NeoForge's form: `[1.2,2)`, `[1.2,)`, several with commas. None if it cannot be told.
pub fn fits_maven(version: &str, range: &str) -> Option<bool> {
    let range = range.trim();
    if range.is_empty() || range == "*" || !range.starts_with(['[', '(']) {
        // A bare version is only a recommendation in Maven.
        return Some(true);
    }
    let found = parse(version)?;
    let mut rest = range;
    while !rest.is_empty() {
        let end = rest.find([']', ')'])?;
        let (low_in, high_in) = (rest.starts_with('['), rest[end..].starts_with(']'));
        let inside = rest.get(1..end)?;
        let (low, high) = inside.split_once(',').unwrap_or((inside, inside));
        let above = low.trim().is_empty() || {
            let than = order(&found, &parse(low)?);
            than.is_gt() || low_in && than.is_eq()
        };
        let below = high.trim().is_empty() || {
            let than = order(&found, &parse(high)?);
            than.is_lt() || high_in && than.is_eq()
        };
        if above && below {
            return Some(true);
        }
        rest = rest[end + 1..].trim_start_matches([',', ' ']);
    }
    Some(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fabric_ranges() {
        for (version, range, fits) in [
            ("26.4.1", ">=26.4", true),
            ("26.4.1", "~26.4", true),
            ("26.4", "~26.4-", true),
            ("26.4-rc.1", ">=26.4-", true),
            ("26.4-rc.1", ">=26.4", false),
            ("26.5", "~26.4", false),
            ("26.4.1", "26.4.x", true),
            ("26.5", "26.4.x", false),
            ("0.170.1+26.4.1", ">=0.170.1", true),
            ("2.0", "^1.4", false),
            ("1.9.9", "^1.4", true),
            ("1.10", ">1.9", true),
            ("1.2", ">=1.2 <1.2", false),
            ("anything", "*", true),
            ("mc-1", "mc-1", true),
        ] {
            assert_eq!(fits_fabric(version, range), Some(fits), "{version} {range}");
        }
        assert_eq!(fits_fabric("${version}", ">=1"), None);
        assert_eq!(fits_fabric("1.0", ">=next"), None);
    }

    #[test]
    fn maven_ranges() {
        for (version, range, fits) in [
            ("26.4.1", "[26.4,)", true),
            ("26.4.1", "[26.4,26.4.1)", false),
            ("26.4.1", "[26.4.1]", true),
            ("26.4.1", "(,26.4],[26.4.1,)", true),
            ("26.4.1", "(26.4.1,)", false),
            ("5", "4", true),
        ] {
            assert_eq!(fits_maven(version, range), Some(fits), "{version} {range}");
        }
        assert_eq!(fits_maven("1", "[broken"), None);
    }
}

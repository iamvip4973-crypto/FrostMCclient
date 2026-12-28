//! Where the places of each kind of container are on its picture.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    /// Below `textures/gui/container/`.
    pub picture: &'static str,
    pub size: [f32; 2],
    pub slots: Vec<[f32; 2]>,
    /// Rows of a chest, whose picture is put together from two parts.
    pub rows: Option<usize>,
    /// Where the word for the inventory stands.
    pub label: Option<[f32; 2]>,
}

fn grid(columns: usize, rows: usize, x: f32, y: f32) -> impl Iterator<Item = [f32; 2]> {
    (0..rows).flat_map(move |r| (0..columns).map(move |c| [x + 18.0 * c as f32, y + 18.0 * r as f32]))
}

/// The three rows of the inventory and the hotbar below them.
fn carried(x: f32, y: f32) -> impl Iterator<Item = [f32; 2]> {
    grid(9, 3, x, y).chain(grid(9, 1, x, y + 58.0))
}

pub fn own() -> Layout {
    let mut slots = vec![[154.0, 28.0]];
    slots.extend(grid(2, 2, 98.0, 18.0));
    slots.extend(grid(1, 4, 8.0, 8.0));
    slots.extend(carried(8.0, 84.0));
    slots.push([77.0, 62.0]);
    Layout { picture: "inventory", size: [176.0, 166.0], slots, rows: None, label: None }
}

/// The bags of a mount: saddle and armour, then `columns` of three places each.
pub fn mount(nautilus: bool, columns: usize) -> Layout {
    let own = [[8.0, 18.0], [8.0, 36.0]];
    let bags = (0..3).flat_map(|r| (0..columns).map(move |c| [80.0 + 18.0 * c as f32, 18.0 + 18.0 * r as f32]));
    let slots = own.into_iter().chain(bags).chain(carried(8.0, 84.0)).collect();
    let picture = if nautilus { "nautilus" } else { "horse" };
    Layout { picture, size: [176.0, 166.0], slots, rows: None, label: Some([8.0, 72.0]) }
}

/// `count` is how many places the server sent.
pub fn container(kind: &str, count: usize) -> Layout {
    let usual = |picture, first: Vec<[f32; 2]>| {
        let slots = first.into_iter().chain(carried(8.0, 84.0)).collect();
        Layout { picture, size: [176.0, 166.0], slots, rows: None, label: Some([8.0, 72.0]) }
    };
    match kind {
        "generic_3x3" => usual("dispenser", grid(3, 3, 62.0, 17.0).collect()),
        "crafter_3x3" => {
            let mut layout = usual("crafter", grid(3, 3, 26.0, 17.0).collect());
            layout.slots.push([134.0, 35.0]);
            layout
        }
        "crafting" => usual("crafting_table", [[124.0, 35.0]].into_iter().chain(grid(3, 3, 30.0, 17.0)).collect()),
        "furnace" => usual("furnace", vec![[56.0, 17.0], [56.0, 53.0], [116.0, 35.0]]),
        "blast_furnace" => usual("blast_furnace", vec![[56.0, 17.0], [56.0, 53.0], [116.0, 35.0]]),
        "smoker" => usual("smoker", vec![[56.0, 17.0], [56.0, 53.0], [116.0, 35.0]]),
        "brewing_stand" => usual("brewing_stand", vec![[56.0, 51.0], [79.0, 58.0], [102.0, 51.0], [79.0, 17.0], [17.0, 17.0]]),
        "enchantment" => usual("enchanting_table", vec![[15.0, 47.0], [35.0, 47.0]]),
        "anvil" => usual("anvil", vec![[27.0, 47.0], [76.0, 47.0], [134.0, 47.0]]),
        "grindstone" => usual("grindstone", vec![[49.0, 19.0], [49.0, 40.0], [129.0, 34.0]]),
        "smithing" => usual("smithing", vec![[8.0, 48.0], [26.0, 48.0], [44.0, 48.0], [98.0, 48.0]]),
        "cartography_table" => usual("cartography_table", vec![[15.0, 15.0], [15.0, 52.0], [145.0, 39.0]]),
        "stonecutter" => usual("stonecutter", vec![[20.0, 33.0], [143.0, 33.0]]),
        "loom" => usual("loom", vec![[13.0, 26.0], [33.0, 26.0], [23.0, 45.0], [143.0, 57.0]]),
        "shulker_box" => usual("shulker_box", grid(9, 3, 8.0, 18.0).collect()),
        "hopper" => Layout {
            picture: "hopper",
            size: [176.0, 133.0],
            slots: grid(5, 1, 44.0, 20.0).chain(carried(8.0, 51.0)).collect(),
            rows: None,
            label: Some([8.0, 39.0]),
        },
        "beacon" => Layout {
            picture: "beacon",
            size: [230.0, 219.0],
            slots: [[136.0, 110.0]].into_iter().chain(carried(36.0, 137.0)).collect(),
            rows: None,
            label: None,
        },
        "merchant" => Layout {
            picture: "villager",
            size: [276.0, 166.0],
            slots: [[136.0, 37.0], [162.0, 37.0], [220.0, 37.0]].into_iter().chain(carried(108.0, 84.0)).collect(),
            rows: None,
            label: Some([107.0, 72.0]),
        },
        _ => {
            let named = kind.strip_prefix("generic_9x").and_then(|r| r.parse::<usize>().ok());
            // Unknown ones look like a chest that is large enough.
            let rows = named.unwrap_or(count.saturating_sub(36).div_ceil(9)).clamp(1, 6);
            let own = count.saturating_sub(36).min(rows * 9);
            let height = 18.0 * rows as f32;
            Layout {
                picture: "generic_54",
                size: [176.0, 114.0 + height],
                slots: grid(9, rows, 8.0, 18.0).take(own).chain(carried(8.0, 31.0 + height)).collect(),
                rows: Some(rows),
                label: Some([8.0, 20.0 + height]),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_do_not_overlap_and_stay_inside() {
        let kinds = [
            ("generic_9x1", 45),
            ("generic_9x6", 90),
            ("generic_3x3", 45),
            ("crafter_3x3", 46),
            ("crafting", 46),
            ("furnace", 39),
            ("brewing_stand", 41),
            ("enchantment", 38),
            ("anvil", 39),
            ("smithing", 40),
            ("stonecutter", 38),
            ("loom", 40),
            ("hopper", 41),
            ("beacon", 37),
            ("merchant", 39),
            ("shulker_box", 63),
            ("something_new", 50),
        ];
        let layouts = kinds.into_iter().map(|(kind, count)| (container(kind, count), count)).chain([
            (own(), 46),
            (mount(false, 5), 53),
            (mount(true, 0), 38),
        ]);
        for (layout, count) in layouts {
            assert_eq!(layout.slots.len(), count, "{}", layout.picture);
            for (i, a) in layout.slots.iter().enumerate() {
                assert!((0..2).all(|k| a[k] >= 0.0 && a[k] + 16.0 <= layout.size[k]), "{} {a:?}", layout.picture);
                let apart = |b: &[f32; 2]| (a[0] - b[0]).abs() >= 16.0 || (a[1] - b[1]).abs() >= 16.0;
                assert!(layout.slots[..i].iter().all(apart), "{} {a:?}", layout.picture);
            }
        }
    }
}

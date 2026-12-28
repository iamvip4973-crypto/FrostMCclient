//! The colours of grass, leaves and water by biome.

use crate::pack::Pack;
use crate::sprites::Image;

/// Finished colours of a biome.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Biome {
    pub grass: [u8; 3],
    pub foliage: [u8; 3],
    pub dry_foliage: [u8; 3],
    pub water: [u8; 3],
    /// The grass has a second shade in patches.
    pub swamp: bool,
}

impl Biome {
    pub fn grass_at(&self, x: i32, z: i32) -> [u8; 3] {
        let [x, z] = [x, z].map(|v| v as f32 * 0.06);
        // shortcut: patches of the same size as Minecraft's, at other places. Its noise would be needed for the same ones.
        if self.swamp && (x + 1.3 * (z * 0.7).sin()).sin() + (z * 1.1 + 1.7 * (x * 0.6).sin()).sin() < -0.3 {
            [0x4C, 0x76, 0x3C]
        } else {
            self.grass
        }
    }
}

/// Minecraft's pictures that give colours by temperature and rainfall.
pub struct ColorMaps {
    grass: Image,
    foliage: Image,
    dry_foliage: Image,
}

impl ColorMaps {
    pub fn load(pack: &mut Pack) -> Self {
        let mut image =
            |name| pack.read(&format!("textures/colormap/{name}.png")).and_then(|png| Image::decode(&png)).unwrap_or_default();
        Self { grass: image("grass"), foliage: image("foliage"), dry_foliage: image("dry_foliage") }
    }

    /// `fixed` has the colours that a biome sets itself, in the order grass, foliage, dry foliage, water.
    pub fn biome(&self, temperature: f32, downfall: f32, fixed: [Option<[u8; 3]>; 4], grass_modifier: &str) -> Biome {
        let temperature = temperature.clamp(0.0, 1.0);
        let downfall = downfall.clamp(0.0, 1.0) * temperature;
        let at = |map: &Image| {
            let place = |v: f32| ((1.0 - v) * 255.0) as usize;
            let [r, g, b, _] = map.at(place(temperature), place(downfall));
            [r, g, b]
        };
        let mut grass = fixed[0].unwrap_or_else(|| at(&self.grass));
        match grass_modifier {
            "dark_forest" => grass = std::array::from_fn(|i| u8::midpoint(grass[i] & 0xFE, [0x28, 0x34, 0x0A][i])),
            "swamp" => grass = [0x6A, 0x70, 0x39],
            _ => {}
        }
        Biome {
            grass,
            foliage: fixed[1].unwrap_or_else(|| at(&self.foliage)),
            dry_foliage: fixed[2].unwrap_or_else(|| at(&self.dry_foliage)),
            water: fixed[3].unwrap_or([0x3F, 0x76, 0xE4]),
            swamp: grass_modifier == "swamp",
        }
    }
}

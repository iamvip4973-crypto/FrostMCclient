//! Block textures as the layers of one texture array. Layers do not bleed into each other, so mipmaps stay clean.

use std::collections::HashMap;

use serde_json::Value;

use crate::pack::Pack;

/// Edge of a layer in texels. Most textures have 16, whose texels are then doubled; the look is the same.
const USUAL_SIZE: usize = 32;
/// Finer resource packs get larger layers. This takes about 100 MB on the graphics card.
// shortcut: packs with 256 texels or more are shown with 128. Needs textures that are loaded only near the player.
const LARGEST_SIZE: usize = 128;
/// Larger pictures are left out, whatever a pack says.
const LARGEST_IMAGE: u32 = 8192;

/// How a surface is drawn.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum Pass {
    #[default]
    Solid,
    /// With holes.
    Cutout,
    Translucent,
}

#[derive(Clone, Debug, Default)]
pub struct Image {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<[u8; 4]>,
}

impl Image {
    pub fn decode(png: &[u8]) -> Option<Self> {
        let mut decoder = png::Decoder::new(std::io::Cursor::new(png));
        decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
        let mut reader = decoder.read_info().ok()?;
        if reader.info().width.max(reader.info().height) > LARGEST_IMAGE {
            return None;
        }
        let mut data = vec![0; reader.output_buffer_size()?];
        let info = reader.next_frame(&mut data).ok()?;
        let rgba = match info.color_type {
            png::ColorType::Rgba => data.as_chunks::<4>().0.to_vec(),
            png::ColorType::GrayscaleAlpha => data.as_chunks::<2>().0.iter().map(|&[v, a]| [v, v, v, a]).collect(),
            _ => return None,
        };
        Some(Self { width: info.width as usize, height: info.height as usize, rgba })
    }

    fn crop(&self, x: usize, y: usize, size: usize) -> Self {
        let row = |y| (x..x + size).map(move |x| self.at(x, y));
        Self { width: size, height: size, rgba: (y..y + size).flat_map(row).collect() }
    }

    /// Transparent outside the image.
    pub fn at(&self, x: usize, y: usize) -> [u8; 4] {
        if x < self.width && y < self.height { self.rgba[y * self.width + x] } else { [0; 4] }
    }

    /// A square of this size.
    fn resized(&self, size: usize) -> Self {
        if self.width >= size * 2 && self.width == self.height {
            return self.halved().resized(size);
        }
        let rgba = (0..size * size).map(|i| self.at(i % size * self.width / size, i / size * self.height / size)).collect();
        Self { width: size, height: size, rgba }
    }

    fn pass(&self) -> Pass {
        let min = self.rgba.iter().map(|p| p[3]).min().unwrap_or(255);
        if self.rgba.iter().any(|p| !matches!(p[3], 0 | 255)) {
            Pass::Translucent
        } else if min == 0 {
            Pass::Cutout
        } else {
            Pass::Solid
        }
    }

    /// Half the size. Transparent texels do not lend their colour, which would give leaves dark edges.
    pub fn halved(&self) -> Self {
        let (width, height) = (self.width / 2, self.height / 2);
        let rgba = (0..width * height)
            .map(|i| {
                let (x, y) = (i % width * 2, i / width * 2);
                let texels = [self.at(x, y), self.at(x + 1, y), self.at(x, y + 1), self.at(x + 1, y + 1)];
                let alpha: f32 = texels.iter().map(|t| f32::from(t[3])).sum();
                let channel = |c: usize| {
                    let square = |t: &[u8; 4]| f32::from(t[c]) * f32::from(t[c]);
                    // Squares come close to adding light instead of sRGB values.
                    let mean = if alpha > 0.0 {
                        texels.iter().map(|t| square(t) * f32::from(t[3])).sum::<f32>() / alpha
                    } else {
                        texels.iter().map(square).sum::<f32>() / 4.0
                    };
                    mean.sqrt().round() as u8
                };
                [channel(0), channel(1), channel(2), (alpha / 4.0).round() as u8]
            })
            .collect();
        Self { width, height, rgba }
    }

    fn coverage(&self, scale: f32) -> f32 {
        self.rgba.iter().filter(|p| f32::from(p[3]) * scale >= 127.5).count() as f32 / self.rgba.len() as f32
    }

    /// All levels, largest first. Cutouts keep their share of visible texels, or distant leaves would thin out.
    pub fn mips(self, pass: Pass) -> Vec<Self> {
        let wanted = self.coverage(1.0);
        let mut levels = vec![self];
        while levels[levels.len() - 1].width > 1 {
            levels.push(levels[levels.len() - 1].halved());
        }
        if pass == Pass::Cutout {
            for level in &mut levels[1..] {
                let (mut low, mut high) = (0.0, 8.0);
                for _ in 0..10 {
                    let middle = (low + high) / 2.0;
                    *(if level.coverage(middle) < wanted { &mut low } else { &mut high }) = middle;
                }
                for p in &mut level.rgba {
                    p[3] = (f32::from(p[3]) * high).ceil().min(255.0) as u8;
                }
            }
        }
        levels
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Sprite {
    pub layer: u16,
    pub pass: Pass,
}

#[derive(Debug)]
pub struct Animation {
    pub layer: u16,
    pub pass: Pass,
    pub interpolate: bool,
    /// Frame and its length in ticks.
    pub steps: Vec<(usize, u32)>,
    /// Each with all its smaller versions, because working them out twenty times a second takes longer than a frame.
    pub frames: Vec<Vec<Image>>,
}

/// Which frames a picture shows, and for how many ticks. `animation` is that part of its description.
pub fn steps(animation: &Value, frames: usize) -> Vec<(usize, u32)> {
    let time = |v: Option<&Value>| v.and_then(Value::as_u64).map(|t| t.clamp(1, 1 << 20) as u32);
    let default = time(animation.get("frametime")).unwrap_or(1);
    let mut steps: Vec<_> = match animation.get("frames").and_then(Value::as_array) {
        Some(list) => list
            .iter()
            .filter_map(|f| {
                let index = f.as_u64().or_else(|| f.get("index")?.as_u64())?;
                Some((index as usize, time(f.get("time")).unwrap_or(default)))
            })
            .collect(),
        None => (0..frames).map(|i| (i, default)).collect(),
    };
    steps.retain(|s| s.0 < frames);
    steps
}

/// The step at a tick, and for how long it has been shown.
pub fn step_at(steps: &[(usize, u32)], tick: u64) -> Option<(usize, u32)> {
    let length: u64 = steps.iter().map(|s| u64::from(s.1)).sum();
    let mut rest = tick.checked_rem(length)? as u32;
    let step = steps.iter().position(|&(_, time)| {
        if rest < time {
            true
        } else {
            rest -= time;
            false
        }
    })?;
    Some((step, rest))
}

impl Animation {
    /// The picture at a tick, and whether it differs from the one before.
    pub fn at(&self, tick: u64) -> Option<Vec<Image>> {
        let (step, rest) = step_at(&self.steps, tick)?;
        let (frame, time) = self.steps[step];
        if !self.interpolate {
            return (rest == 0).then(|| self.frames[frame].clone());
        }
        let next = &self.frames[self.steps[(step + 1) % self.steps.len()].0];
        let mix = |a: u8, b: u8| ((u32::from(a) * (time - rest) + u32::from(b) * rest) / time) as u8;
        let mut mips = self.frames[frame].clone();
        for (a, b) in mips.iter_mut().zip(next).flat_map(|(a, b)| a.rgba.iter_mut().zip(&b.rgba)) {
            *a = [mix(a[0], b[0]), mix(a[1], b[1]), mix(a[2], b[2]), a[3]];
        }
        Some(mips)
    }
}

/// A texture as the models see it: a file, or a part of one that is larger than a layer.
type Key = (String, Option<[usize; 2]>);

#[derive(Default)]
pub struct Sprites {
    /// Edge of all layers in texels, a power of two.
    pub size: usize,
    pub layers: Vec<(Image, Pass)>,
    pub animations: Vec<Animation>,
    known: HashMap<Key, Sprite>,
    files: HashMap<String, Image>,
}

impl Sprites {
    /// Layer 0 shows that something is missing. `finest` is the width of the largest picture of a block.
    pub fn new(finest: usize) -> Self {
        let size = finest.next_power_of_two().clamp(USUAL_SIZE, LARGEST_SIZE);
        let checker = |i: usize| {
            if (i % 32 / 16) ^ (i / 32 / 16) == 0 { [0, 0, 0, 255] } else { [248, 0, 248, 255] }
        };
        let missing = Image { width: 32, height: 32, rgba: (0..1024).map(checker).collect() };
        Self { layers: vec![(missing.resized(size), Pass::Solid)], size, ..Self::default() }
    }

    /// Finds the sprite for a surface with these texture coordinates (0 to 1) and moves them into its layer.
    pub fn sprite(&mut self, pack: &mut Pack, id: &str, uv: &mut [[f32; 2]; 4]) -> Sprite {
        if !self.files.contains_key(id) {
            let image = pack.read(&format!("textures/{id}.png")).and_then(|png| Image::decode(&png));
            self.files.insert(id.to_owned(), image.unwrap_or_default());
        }
        let file = &self.files[id];
        let mut part = None;
        // Animations have their frames below each other, so only the width tells the size.
        if file.width > self.size {
            let scale = file.width as f32;
            let min = |i: usize| (uv.iter().map(|c| c[i]).fold(1.0, f32::min) * scale).floor();
            let max = |i: usize| (uv.iter().map(|c| c[i]).fold(0.0, f32::max) * scale).ceil();
            let corner = [min(0), min(1)];
            let size = self.size as f32;
            if max(0) - corner[0] <= size && max(1) - corner[1] <= size {
                part = Some(corner.map(|v| v as usize));
                *uv = uv.map(|c| [(c[0] * scale - corner[0]) / size, (c[1] * scale - corner[1]) / size]);
            }
        }
        let key = (id.to_owned(), part);
        if let Some(&sprite) = self.known.get(&key) {
            return sprite;
        }
        let sprite = self.load(pack, id, part).unwrap_or_default();
        self.known.insert(key, sprite);
        sprite
    }

    fn load(&mut self, pack: &mut Pack, id: &str, part: Option<[usize; 2]>) -> Option<Sprite> {
        let file = self.files.get(id).filter(|f| f.width > 0)?;
        let layer = u16::try_from(self.layers.len()).ok()?;
        if let Some([x, y]) = part {
            let image = file.crop(x, y, self.size);
            let pass = image.pass();
            self.layers.push((image, pass));
            return Some(Sprite { layer, pass });
        }
        let info = pack.json(&format!("textures/{id}.png.mcmeta"));
        let animation = info.as_ref().and_then(|i| i.get("animation"));
        let size = file.width;
        let frames: Vec<Image> = if animation.is_some() {
            (0..file.height / size).map(|i| file.crop(0, i * size, size).resized(self.size)).collect()
        } else {
            vec![file.resized(self.size)]
        };
        let pass = frames.iter().map(Image::pass).max_by_key(|p| *p as u8)?;
        self.layers.push((frames[0].clone(), pass));
        if let Some(animation) = animation {
            let steps = steps(animation, frames.len());
            if steps.len() > 1 {
                let interpolate = animation.get("interpolate").and_then(Value::as_bool).unwrap_or(false);
                let frames = frames.into_iter().map(|f| f.mips(pass)).collect();
                self.animations.push(Animation { layer, pass, interpolate, steps, frames });
            }
        }
        Some(Sprite { layer, pass })
    }

    /// Whether a rectangle of a layer has no holes, so that it can be drawn like a solid one.
    pub(crate) fn is_opaque(&self, sprite: Sprite, uv: &[[f32; 2]; 4]) -> bool {
        if self.animations.iter().any(|a| a.layer == sprite.layer) {
            return false;
        }
        let image = &self.layers[usize::from(sprite.layer)].0;
        let size = self.size as f32;
        let min = |i: usize| (uv.iter().map(|c| c[i]).fold(1.0, f32::min) * size + 0.01) as usize;
        let max = |i: usize| (uv.iter().map(|c| c[i]).fold(0.0, f32::max) * size - 0.01).max(0.0) as usize;
        (min(1)..=max(1)).all(|y| (min(0)..=max(0)).all(|x| image.at(x, y)[3] == 255))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(size: usize, texel: impl Fn(usize) -> [u8; 4]) -> Image {
        Image { width: size, height: size, rgba: (0..size * size).map(texel).collect() }
    }

    #[test]
    fn distant_cutouts_keep_their_share_of_texels() {
        // A quarter of the texels is visible, scattered so that plain averages would all disappear.
        let leaves = image(32, |i| if i % 2 == 0 && i / 32 % 2 == 0 { [0, 200, 0, 255] } else { [0; 4] });
        let mips = leaves.mips(Pass::Cutout);
        assert_eq!(mips.len(), 6);
        assert!(mips[1].coverage(1.0) >= 0.25);
        assert_eq!(mips[2].rgba[0][..3], [0, 200, 0], "holes do not darken the colour");
    }

    #[test]
    fn animations_wrap_and_interpolate() {
        let frames = vec![vec![image(1, |_| [0, 0, 0, 255])], vec![image(1, |_| [100, 0, 0, 255])]];
        let mut animation = Animation { layer: 1, pass: Pass::Solid, interpolate: false, steps: vec![(0, 4), (1, 2)], frames };
        let red = |a: &Animation, tick| a.at(tick).map(|i| i[0].rgba[0][0]);
        assert_eq!(
            (red(&animation, 0), red(&animation, 1), red(&animation, 4), red(&animation, 6)),
            (Some(0), None, Some(100), Some(0))
        );
        animation.interpolate = true;
        assert_eq!((red(&animation, 1), red(&animation, 5)), (Some(25), Some(50)));
    }
}

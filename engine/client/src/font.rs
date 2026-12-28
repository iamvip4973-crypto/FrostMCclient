//! The letters of Frost's own interface. Minecraft's letters are in [`crate::text`].

use std::collections::HashMap;
use std::io::Read;
use std::rc::Rc;

use ab_glyph::{Font, FontVec, GlyphId, PxScale, ScaleFont};
use frost_assets::Image;
use frost_render::{Atlas, Rect};

use crate::files::{Drawn, Unifont};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Face {
    /// Titles.
    Display,
    Body,
    Strong,
}

const FILES: [&[u8]; 3] = [
    include_bytes!("../fonts/chakra-petch-latin-600-normal.woff"),
    include_bytes!("../fonts/ibm-plex-sans-latin-400-normal.woff"),
    include_bytes!("../fonts/ibm-plex-sans-latin-600-normal.woff"),
];

/// How tall a capital letter is, compared with the size of the font. Nearly the same in all three.
pub const CAPITAL: f32 = 0.7;

struct Letter {
    /// Nothing to see for a space.
    picture: Option<Rect>,
    size: [f32; 2],
    /// From the pen to the upper left corner of the picture.
    offset: [f32; 2],
    advance: f32,
}

pub struct Fonts {
    /// For letters that Frost's fonts lack.
    unifont: Rc<Unifont>,
    faces: [FontVec; 3],
    /// By face, size in pixels and letter.
    letters: HashMap<(Face, u16, char), Letter>,
    /// Of the atlas that the letters are in.
    generation: u32,
}

/// A WOFF file is a TrueType file whose tables are compressed one by one.
fn unpack(woff: &[u8]) -> Option<Vec<u8>> {
    let short = |at: usize| Some(u16::from_be_bytes(woff.get(at..at + 2)?.try_into().ok()?));
    let long = |at: usize| Some(u32::from_be_bytes(woff.get(at..at + 4)?.try_into().ok()?) as usize);
    let count = usize::from(short(12)?);
    let mut out = woff.get(4..8)?.to_vec();
    out.extend((count as u16).to_be_bytes());
    // Hints for a faster search, which our reader does not use.
    out.extend([0; 6]);
    let mut tables = Vec::new();
    for entry in (0..count).map(|i| 44 + 20 * i) {
        let (start, packed, size) = (long(entry + 4)?, long(entry + 8)?, long(entry + 12)?);
        let data = woff.get(start..start + packed)?;
        out.extend(woff.get(entry..entry + 4)?);
        out.extend(woff.get(entry + 16..entry + 20)?);
        out.extend(((12 + 16 * count + tables.len()) as u32).to_be_bytes());
        out.extend((size as u32).to_be_bytes());
        if packed < size {
            flate2::read::ZlibDecoder::new(data).take(size as u64).read_to_end(&mut tables).ok()?;
        } else {
            tables.extend(data);
        }
        tables.resize(tables.len().next_multiple_of(4), 0);
    }
    out.extend(tables);
    Some(out)
}

impl Fonts {
    pub fn load(unifont: &Rc<Unifont>) -> Result<Self, String> {
        let face = |file: &[u8]| {
            let data = unpack(file).ok_or("a font of Frost is broken")?;
            FontVec::try_from_vec(data).map_err(|e| e.to_string())
        };
        let [display, body, strong] = FILES;
        let faces = [face(display)?, face(body)?, face(strong)?];
        Ok(Self { unifont: Rc::clone(unifont), faces, letters: HashMap::new(), generation: 0 })
    }

    /// `size` in pixels of the screen for one em.
    fn scale(font: &FontVec, size: f32) -> PxScale {
        let em = font.units_per_em().unwrap_or(1000.0);
        PxScale::from(size * font.height_unscaled() / em)
    }

    fn id(font: &FontVec, letter: char) -> GlyphId {
        match font.glyph_id(letter) {
            GlyphId(0) => font.glyph_id('?'),
            id => id,
        }
    }

    /// A letter that the font does not have, but Unifont does.
    fn foreign(&self, font: &FontVec, letter: char) -> Option<&Drawn> {
        self.unifont.get(letter).filter(|_| font.glyph_id(letter) == GlyphId(0))
    }

    pub fn width(&self, face: Face, size: f32, text: &str) -> f32 {
        let font = &self.faces[face as usize];
        let scaled = font.as_scaled(Self::scale(font, size.round()));
        let foreign = |c| Some(f32::from(self.foreign(font, c)?.width + 2) * size.round() / 16.0);
        crate::bidi::line(text).chars().map(|c| foreign(c).unwrap_or_else(|| scaled.h_advance(Self::id(font, c)))).sum()
    }

    /// Gives `out` each letter's place on the screen and its picture. The pen starts at `x` on the line `y`.
    pub fn draw(
        &mut self,
        atlas: &mut Atlas,
        (face, size): (Face, f32),
        text: &str,
        [mut x, y]: [f32; 2],
        mut out: impl FnMut([f32; 4], Rect),
    ) {
        if self.generation != atlas.generation {
            self.letters.clear();
            self.generation = atlas.generation;
        }
        let size = size.round();
        for letter in crate::bidi::line(text).chars() {
            let key = (face, size as u16, letter);
            if !self.letters.contains_key(&key)
                && let Some(drawn) = self.foreign(&self.faces[face as usize], letter)
            {
                let (scale, width) = (size / 16.0, f32::from(drawn.width));
                let picture = atlas.get(&format!("unifont {letter}"), || Some(drawn.image()));
                // Its letters stand on the 14th row.
                let shown = [[width * scale, size], [0.0, -14.0 * scale]].map(|p| p.map(f32::round));
                let advance = (width + 2.0) * scale;
                self.letters.insert(key, Letter { picture, size: shown[0], offset: shown[1], advance });
            }
            let known = self.letters.entry(key).or_insert_with(|| {
                let font = &self.faces[face as usize];
                let scale = Self::scale(font, size);
                let id = Self::id(font, letter);
                let advance = font.as_scaled(scale).h_advance(id);
                let Some(outline) = font.outline_glyph(id.with_scale(scale)) else {
                    return Letter { picture: None, size: [0.0; 2], offset: [0.0; 2], advance };
                };
                let bounds = outline.px_bounds();
                let picture = atlas.get(&format!("letter/{face:?}/{size}/{letter}"), || {
                    let (width, height) = (bounds.width() as usize, bounds.height() as usize);
                    let mut image = Image { width, height, rgba: vec![[255, 255, 255, 0]; width * height] };
                    outline.draw(|x, y, cover| {
                        if let Some(pixel) = image.rgba.get_mut(y as usize * width + x as usize) {
                            pixel[3] = (cover.clamp(0.0, 1.0) * 255.0) as u8;
                        }
                    });
                    Some(image)
                });
                Letter { picture, size: [bounds.width(), bounds.height()], offset: [bounds.min.x, bounds.min.y], advance }
            });
            if let Some(picture) = known.picture {
                let place = [x.round() + known.offset[0], y.round() + known.offset[1]];
                out([place[0], place[1], known.size[0], known.size[1]], picture);
            }
            x += known.advance;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fonts_unpack_and_measure() {
        let fonts = Fonts::load(&Rc::default()).unwrap();
        for face in [Face::Display, Face::Body, Face::Strong] {
            let one = fonts.width(face, 16.0, "n");
            assert!((6.0..14.0).contains(&one), "{face:?} {one}");
            assert!((fonts.width(face, 16.0, "nn") - 2.0 * one).abs() < 0.01);
        }
        assert!(unpack(&FILES[0][..100]).is_none());
    }
}

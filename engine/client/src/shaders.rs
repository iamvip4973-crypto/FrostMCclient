//! Shader packs in Frost's folder, the kind made for OptiFine and Iris, and what the player has set in them.

use std::path::{Path, PathBuf};

use frost_render::Moment;
use frost_shaders::ShaderPack;
use glam::{DVec3, Vec4};
use serde::{Deserialize, Serialize};

use crate::facts::Facts;
use crate::game::Game;
use crate::settings;
use frost_net::Item;
use frost_world::Fluid;

const FOLDER: &str = "shaderpacks";
const CHOICE: &str = "shader-pack.json";
/// The version of Minecraft as packs ask for it: 26.4.1 is 260401.
fn number(version: &str) -> u32 {
    let mut parts = version.split('.').map(|p| p.parse().unwrap_or(0));
    [10_000, 100, 1].into_iter().map(|size: u32| size * parts.next().unwrap_or(0)).sum()
}

/// The pack that is on, and what the player has set in it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Worn {
    pub name: String,
    pub choices: String,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
struct Chosen {
    on: Option<String>,
    /// The one that was on before, for the key that turns it on again.
    last: Option<String>,
    light: Option<Light>,
    /// Those that the player wants to use although they are slow.
    heavy: Vec<String>,
}

/// Light mode is on: what the player had before.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Light {
    pub name: String,
    pub choices: String,
    pub resolution: f32,
}

/// The one that is on, if it is still there.
pub fn worn(folder: &Path) -> Option<Worn> {
    let name = settings::load::<Chosen>(folder, CHOICE).on?;
    let there = list(folder).contains(&name);
    there.then(|| Worn { choices: choices(folder, &name), name })
}

/// Puts another one on, or none.
pub fn wear(folder: &Path, name: Option<&str>) -> Result<(), String> {
    change(folder, |c| {
        let before = std::mem::replace(&mut c.on, name.map(str::to_owned));
        c.last = before.or(c.last.take());
    })
}

fn change(folder: &Path, how: impl FnOnce(&mut Chosen)) -> Result<(), String> {
    let mut chosen = settings::load::<Chosen>(folder, CHOICE);
    how(&mut chosen);
    settings::save(folder, CHOICE, &chosen)
}

/// Turns the one that is on off, or the last one on again. Gives the one that is on then.
pub fn switch(folder: &Path) -> Result<Option<String>, String> {
    let names = list(folder);
    let last = settings::load::<Chosen>(folder, CHOICE).last.filter(|l| names.contains(l));
    let next = if worn(folder).is_some() { None } else { last.or(names.first().cloned()) };
    wear(folder, next.as_deref())?;
    Ok(next)
}

pub fn light(folder: &Path) -> Option<Light> {
    settings::load::<Chosen>(folder, CHOICE).light
}

pub fn keep_light(folder: &Path, light: Option<Light>) -> Result<(), String> {
    change(folder, |c| c.light = light)
}

/// Whether the player knows that this one is slow.
pub fn is_heavy(folder: &Path, name: &str) -> bool {
    settings::load::<Chosen>(folder, CHOICE).heavy.iter().any(|h| h == name)
}

pub fn keep_heavy(folder: &Path, name: String) -> Result<(), String> {
    change(folder, |c| {
        c.heavy.retain(|h| *h != name);
        c.heavy.push(name);
    })
}

/// An update gave files new names. The one that is on stays on, and all keep what the player set.
pub fn rename(folder: &Path, names: &[(&String, &String)]) -> Result<(), String> {
    for (old, new) in names {
        // Without the old choices the new pack is as its author wants it.
        let _ = std::fs::rename(choices_file(folder, old), choices_file(folder, new));
    }
    change(folder, |c| {
        let kept = c.on.iter_mut().chain(&mut c.last).chain(c.light.as_mut().map(|l| &mut l.name)).chain(&mut c.heavy);
        for kept in kept {
            if let Some((_, new)) = names.iter().find(|(old, _)| *old == kept) {
                kept.clone_from(new);
            }
        }
    })
}

/// Shows the folder, so that the player can put packs into it.
pub fn open_folder(folder: &Path) -> Result<(), String> {
    let folder = folder.join(FOLDER);
    std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    crate::system::open_folder(&folder)
}

/// Names of all that are there.
pub fn list(folder: &Path) -> Vec<String> {
    let files = std::fs::read_dir(folder.join(FOLDER)).into_iter().flatten().flatten().map(|e| e.path());
    let fits = |p: &PathBuf| p.join("shaders").is_dir() || p.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"));
    let mut names: Vec<_> = files.filter(fits).filter_map(|p| Some(p.file_name()?.to_str()?.to_owned())).collect();
    names.sort_by_key(|n| n.to_lowercase());
    names
}

fn choices_file(folder: &Path, name: &str) -> PathBuf {
    folder.join(FOLDER).join(format!("{name}.txt"))
}

/// What the player has set, in the form that OptiFine and Iris use too.
fn choices(folder: &Path, name: &str) -> String {
    std::fs::read_to_string(choices_file(folder, name)).unwrap_or_default()
}

pub fn keep_choices(folder: &Path, name: &str, choices: &str) -> Result<(), String> {
    let file = choices_file(folder, name);
    std::fs::write(&file, choices).map_err(|e| format!("{}: {e}", file.display()))
}

pub fn open(folder: &Path, name: &str) -> Result<ShaderPack, String> {
    // The name is from the player's own file, which may have been changed by hand.
    if Path::new(name).file_name().is_none_or(|f| f != name) {
        return Err("its name is not that of a file".into());
    }
    let mut pack = ShaderPack::open(&folder.join(FOLDER).join(name), frost_render::macros(number(&frost_net::version().name)))?;
    pack.choose(&choices(folder, name));
    Ok(pack)
}

/// The name of an item, and how much light it gives as a block.
fn held(game: &Game, item: Option<&Item>) -> (String, u8) {
    let Some(item) = item else { return Default::default() };
    let facts: &Facts = &game.facts;
    let name = facts.name("item", item.id);
    let table = &game.look.table;
    let light = table.find(name).map_or(0, |state| table.state(state).light);
    let light = if name == "lava_bucket" { 15 } else { light };
    (format!("minecraft:{name}"), light)
}

impl Game {
    /// What a shader pack may ask about.
    pub fn moment(&self, eyes: DVec3, partial: f32) -> Moment {
        let clock = self.seen_clock();
        let head = eyes.floor().as_ivec3().to_array();
        let [sky, block] = self.map.light(head);
        let [rain, thunder] = self.seen_rain();
        let has = |name: &str| if self.effect(name) > 0 { 1.0 } else { 0.0 };
        let biome = self.biome_at(eyes).and_then(|b| self.registry("worldgen/biome").get(b));
        let air = |key: &str| biome.and_then(|(_, b)| b.get(key)).and_then(frost_net::Nbt::float).unwrap_or(0.5) as f32;
        Moment {
            time: clock.rem_euclid(24000) as f32 + partial,
            day: clock.div_euclid(24000),
            sun: self.visual("visual/sun_angle", eyes, Vec4::ZERO, partial).x / 360.0,
            moon_phase: clock.div_euclid(24000).rem_euclid(8) as u8,
            rain,
            thunder,
            eye_light: [block, sky].map(|l| f32::from(l) * 16.0),
            eyes_in: match self.eyes_in(eyes) {
                Fluid::Water => 1,
                Fluid::Lava => 2,
                Fluid::None => {
                    let name = &self.look.table.block(self.map.block(head).unwrap_or(0)).name;
                    if name == "powder_snow" { 3 } else { 0 }
                }
            },
            night_vision: has("night_vision"),
            blindness: has("blindness"),
            darkness: has("darkness"),
            held: [held(self, self.raised[0].item.as_ref()), held(self, self.raised[1].item.as_ref())],
            hides_interface: self.hide_interface,
            sneaking: self.player.body.pose == frost_physics::Pose::Sneaking,
            sprinting: self.player.body.sprinting,
            burning: self.me.number(0) & 1 != 0,
            hurt: self.me.hurt > 0,
            on_ground: self.player.body.on_ground,
            biome: biome.map_or_else(String::new, |(name, _)| name.clone()),
            temperature: air("temperature"),
            downfall: air("downfall"),
            distance: (self.view_distance * 16) as f32,
            brightness: 0.5,
            dimension: self.spawn.dimension.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pack_stays_on_under_its_new_name() {
        let folder = std::env::temp_dir().join(format!("frost-shader-packs-{}", std::process::id()));
        let packs = folder.join(FOLDER);
        for name in ["b", "a"] {
            std::fs::create_dir_all(packs.join(name).join("shaders")).unwrap();
        }
        std::fs::write(packs.join("notes.txt"), "").unwrap();
        assert_eq!((list(&folder), worn(&folder)), (vec!["a".to_owned(), "b".to_owned()], None));
        wear(&folder, Some("a")).unwrap();
        keep_choices(&folder, "a", "X=1\n").unwrap();
        std::fs::rename(packs.join("a"), packs.join("c")).unwrap();
        assert_eq!(worn(&folder), None);
        rename(&folder, &[(&"a".into(), &"c".into())]).unwrap();
        assert_eq!(worn(&folder), Some(Worn { name: "c".into(), choices: "X=1\n".into() }));
        assert!(open(&folder, "../c").is_err());
        assert_eq!([switch(&folder), switch(&folder)], [Ok(None), Ok(Some("c".into()))]);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}

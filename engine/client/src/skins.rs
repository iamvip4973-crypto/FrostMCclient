//! What players wear by themselves: skins, capes and wings from Minecraft's servers, and the standard skins.

use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use frost_assets::Image;
use frost_net::Nbt;
use serde_json::Value;

use crate::facts::local;
use crate::server_packs::{agent, tidy};

/// The only place that skins come from. Servers name an address, of which only the last part is used.
const SOURCE: &str = "https://textures.minecraft.net/texture/";
/// Skins have about 3 KB.
const MOST: u64 = 1 << 20;
/// Pictures that are kept on the disk.
const KEPT: usize = 2000;

/// Takes names of pictures, gives them back with the picture.
type Work = (Sender<String>, Receiver<(String, Option<Image>)>);

/// Pictures below `textures/`, or those that [`Skins::picture`] knows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Skin {
    pub texture: String,
    pub slim: bool,
    pub cape: Option<String>,
    pub wings: Option<String>,
}

/// shortcut: everything stays in memory until Frost is closed, 16 KB for each skin.
#[derive(Default)]
pub struct Skins {
    folder: PathBuf,
    /// By what the server sent.
    known: HashMap<String, Skin>,
    /// Those that could not be had are empty.
    pictures: HashMap<String, Option<Image>>,
    work: Option<Work>,
}

impl Skins {
    pub fn new(folder: PathBuf) -> Self {
        Self { folder, ..Self::default() }
    }

    /// The skin that belongs to a profile's `textures`, as far as its pictures are here. Asks for the others.
    pub fn of(&mut self, textures: Option<&str>, uuid: &[u8; 16]) -> Skin {
        let (slim, name) = default_skin(uuid);
        let mut skin =
            Skin { texture: format!("entity/player/{}/{name}", if slim { "slim" } else { "wide" }), slim, ..Skin::default() };
        let Some(textures) = textures else { return skin };
        if !self.known.contains_key(textures) {
            self.known.insert(textures.to_owned(), read(textures).unwrap_or_default());
        }
        let own = self.known[textures].clone();
        if self.is_here(&own.texture) {
            (skin.texture, skin.slim) = (own.texture, own.slim);
        }
        skin.cape = own.cape.filter(|c| self.is_here(c));
        skin.wings = own.wings.filter(|w| self.is_here(w));
        skin
    }

    /// The skin of a mannequin or of a head.
    // shortcut: a profile that is only a name has a standard skin. Asking Minecraft's servers about names comes with the sign-in.
    pub fn of_profile(&mut self, profile: &Nbt) -> Skin {
        let (uuid, textures) = match profile {
            Nbt::Compound(_) => {
                let properties = profile.get("properties").map_or(&[][..], Nbt::list);
                let own = properties.iter().find(|p| p.get("name").and_then(Nbt::str) == Some("textures"));
                (profile.get("id"), own.and_then(|p| p.get("value")).and_then(Nbt::str))
            }
            _ => {
                let known = profile.list().first().map_or(&[][..], Nbt::list);
                let own = known.last().map_or(&[][..], Nbt::list).iter().map(Nbt::list);
                let own = own.into_iter().find(|p| p.first().and_then(Nbt::str) == Some("textures"));
                (known.iter().take(2).find(|v| v.list().len() == 16), own.and_then(|p| p.get(1)).and_then(Nbt::str))
            }
        };
        let uuid: Vec<u8> = match uuid {
            Some(Nbt::Ints(words)) => words.iter().flat_map(|w| w.to_be_bytes()).collect(),
            other => other.map_or(&[][..], Nbt::list).iter().map(|b| b.int().unwrap_or(0) as u8).collect(),
        };
        let mut skin = self.of(textures, &uuid.try_into().unwrap_or(STEVE));
        // Pictures of resource packs that take the place of the player's own.
        let other = |name: &str, place: usize| match profile {
            Nbt::Compound(_) => profile.get(name).and_then(Nbt::str),
            _ => profile.list().get(place).and_then(Nbt::str),
        };
        let below = |name: Option<&str>| name.map(|n| local(n).to_owned());
        if let Some(texture) = below(other("texture", 1)) {
            skin.texture = texture;
            skin.slim = match profile.get("model").and_then(Nbt::str) {
                Some(model) => model == "slim",
                None => profile.list().get(4).and_then(Nbt::int) == Some(1),
            };
        }
        skin.cape = below(other("cape", 2)).or(skin.cape);
        skin.wings = below(other("elytra", 3)).or(skin.wings);
        skin
    }

    pub fn picture(&self, name: &str) -> Option<Image> {
        self.pictures.get(name)?.clone()
    }

    fn is_here(&mut self, name: &str) -> bool {
        if name.is_empty() {
            return false;
        }
        let folder = &self.folder;
        let (wishes, finished) = self.work.get_or_insert_with(|| work(folder.clone()));
        self.pictures.extend(finished.try_iter());
        if !self.pictures.contains_key(name) {
            self.pictures.insert(name.to_owned(), None);
            let _ = wishes.send(name.to_owned());
        }
        self.pictures[name].is_some()
    }
}

/// Gives the wide Steve, for heads without an owner.
const STEVE: [u8; 16] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 15];

fn default_skin(uuid: &[u8; 16]) -> (bool, &'static str) {
    const NAMES: [&str; 9] = ["alex", "ari", "efe", "kai", "makena", "noor", "steve", "sunny", "zuri"];
    let words = uuid.as_chunks::<4>().0.iter().map(|b| i32::from_be_bytes(*b)).fold(0, |a, b| a ^ b);
    let which = words.rem_euclid(18) as usize;
    (which < 9, NAMES[which % 9])
}

/// The names of the pictures in what a server sent about a player.
fn read(textures: &str) -> Option<Skin> {
    let all: Value = serde_json::from_slice(&BASE64_STANDARD.decode(textures).ok()?).ok()?;
    let all = &all["textures"];
    let name = |kind: &str| {
        let hash = all[kind]["url"].as_str()?.rsplit('/').next()?;
        let fine = (1..=64).contains(&hash.len()) && hash.bytes().all(|b| b.is_ascii_hexdigit());
        fine.then(|| format!("{}/{hash}", if kind == "SKIN" { "skin" } else { "cape" }))
    };
    let slim = all["SKIN"]["metadata"]["model"] == "slim";
    Some(Skin { texture: name("SKIN").unwrap_or_default(), slim, cape: name("CAPE"), wings: name("ELYTRA") })
}

/// Gets one picture after the other, until nobody can ask any more.
fn work(folder: PathBuf) -> Work {
    let ((wish, wishes), (done, finished)) = (channel::<String>(), channel());
    std::thread::spawn(move || {
        tidy(&folder, "png", KEPT);
        let agent = agent(20);
        for name in wishes {
            let (kind, hash) = name.split_once('/').unwrap_or_default();
            let image = get(&agent, SOURCE, &folder, hash).and_then(|png| Image::decode(&png));
            let image = image.and_then(|i| if kind == "skin" { complete(i) } else { Some(i) });
            if done.send((name, image)).is_err() {
                break;
            }
        }
    });
    (wish, finished)
}

/// From the disk, or else from the network.
fn get(agent: &ureq::Agent, source: &str, folder: &Path, hash: &str) -> Option<Vec<u8>> {
    let file = folder.join(format!("{hash}.png"));
    if let Ok(png) = fs::read(&file) {
        return Some(png);
    }
    let mut png = Vec::new();
    let answer = agent.get(format!("{source}{hash}")).call().ok()?;
    answer.into_body().into_with_config().limit(MOST).reader().read_to_end(&mut png).ok()?;
    Image::decode(&png)?;
    // Not being able to keep it is no reason to go without.
    let _ = fs::create_dir_all(folder).and_then(|()| fs::write(file, &png));
    Some(png)
}

/// Skins from before 2014 have half the height and one picture for both arms and both legs. Only the outer layer may have holes.
fn complete(mut skin: Image) -> Option<Image> {
    let old = (skin.width, skin.height) == (64, 32);
    if !old && (skin.width, skin.height) != (64, 64) {
        return None;
    }
    skin.rgba.resize(64 * 64, [0; 4]);
    skin.height = 64;
    if old {
        for (from, to) in [([0, 16], [16, 48]), ([40, 16], [32, 48])] {
            for (x, y) in (0..16).flat_map(|x| (0..16).map(move |y| (x, y))) {
                let mirrored = match (x, y) {
                    (0..4 | 12..16, 0..4) => continue,
                    (8..12, 0..4) => 19 - x,
                    (12..16, _) => 27 - x,
                    _ => 11 - x,
                };
                skin.rgba[(to[1] + y) * 64 + to[0] + x] = skin.rgba[(from[1] + y) * 64 + from[0] + mirrored];
            }
        }
        // Old programs filled what was not used.
        let hat = |i: &usize| i % 64 >= 32 && i / 64 < 16;
        if (0..64 * 16).filter(hat).all(|i| skin.rgba[i][3] >= 128) {
            (0..64 * 16).filter(hat).for_each(|i| skin.rgba[i][3] = 0);
        }
    }
    for (i, pixel) in skin.rgba.iter_mut().enumerate() {
        if matches!((i % 64, i / 64), (0..32, 0..16) | (_, 16..32) | (16..48, 48..)) {
            pixel[3] = 255;
        }
    }
    Some(skin)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sent(json: &str) -> String {
        BASE64_STANDARD.encode(json)
    }

    #[test]
    fn only_the_last_part_of_an_address_is_used() {
        let json = r#"{"textures":{"SKIN":{"url":"http://evil.example/texture/ab12","metadata":{"model":"slim"}},"CAPE":{"url":"http://x/../cd"}}}"#;
        let skin = Skin { texture: "skin/ab12".into(), slim: true, cape: Some("cape/cd".into()), wings: None };
        assert_eq!(read(&sent(json)), Some(skin));
        for bad in ["http://x/..", "http://x/a?b", "http://x/", "c:\\a"] {
            let json = serde_json::json!({"textures": {"SKIN": {"url": bad}}}).to_string();
            assert_eq!(read(&sent(&json)).unwrap().texture, "", "{bad}");
        }
        assert_eq!(read("no base64"), None);
    }

    #[test]
    fn old_skins_get_a_second_arm() {
        let mut old = Image { width: 64, height: 32, rgba: vec![[9, 9, 9, 255]; 64 * 32] };
        // The outer side of the right arm, at the front edge, and the front next to it.
        old.rgba[20 * 64 + 43] = [1, 0, 0, 255];
        old.rgba[20 * 64 + 44] = [2, 0, 0, 0];
        let new = complete(old).unwrap();
        // On the left arm the outer side is the fourth part, right of the front.
        assert_eq!(new.at(32 + 8, 52), [1, 0, 0, 255]);
        assert_eq!(new.at(32 + 7, 52), [2, 0, 0, 255], "arms have no holes");
        assert_eq!(new.at(40, 8)[3], 0, "a hat that covers everything is none");
        assert!(complete(Image { width: 128, height: 128, rgba: vec![[0; 4]; 128 * 128] }).is_none());
    }

    #[test]
    fn pictures_come_from_the_disk_the_second_time() {
        let folder = std::env::temp_dir().join(format!("frost-skins-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let mut png = Vec::new();
        let mut encoder = png::Encoder::new(&mut png, 64, 64);
        encoder.set_color(png::ColorType::Rgba);
        encoder.write_header().unwrap().write_image_data(&[7; 64 * 64 * 4]).unwrap();
        let source = crate::server_packs::tests::serve(png.clone(), 1).replace("pack.zip", "");
        let agent = agent(5);
        assert_eq!(get(&agent, &source, &folder, "ab"), Some(png.clone()));
        assert_eq!(get(&agent, "http://127.0.0.1:1/", &folder, "ab"), Some(png));
        assert_eq!(get(&agent, "http://127.0.0.1:1/", &folder, "cd"), None);

        let mut skins = Skins::new(folder.clone());
        let textures = sent(r#"{"textures":{"SKIN":{"url":"http://textures.minecraft.net/texture/ab"}}}"#);
        assert_eq!(skins.of(Some(&textures), &[0; 16]).texture, "entity/player/slim/alex", "until it is here");
        for _ in 0..500 {
            if skins.of(Some(&textures), &[0; 16]).texture == "skin/ab" {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(skins.of(Some(&textures), &[0; 16]), Skin { texture: "skin/ab".into(), ..Skin::default() });
        assert!(skins.picture("skin/ab").is_some());
        fs::remove_dir_all(folder).unwrap();
    }
}

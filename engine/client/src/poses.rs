//! What creatures do besides walking: sitting, sleeping, rearing, casting spells. Minecraft has whole animations for its newer creatures, which
//! `FrostPrepare` reads: `moves` says which of them run. For the others the numbers are Frost's own, made to look like the game.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use frost_net::Nbt;
use glam::{Mat4, Vec3};

use crate::entities::Entity;

/// Ticks from one stance to the next.
const CHANGE: f32 = 6.0;

/// What it does now. Empty for nothing special.
pub fn stance(e: &Entity) -> &'static str {
    if !e.is_living() {
        return "";
    }
    let (has, on) = (|index, bits| e.number(index) & bits != 0, |index| e.number(index) != 0);
    match (e.kind.as_str(), e.number(6)) {
        (_, 2) if !matches!(e.kind.as_str(), "fox" | "cat") => "sleeps",
        ("cat", _) if on(21) => "lies",
        ("wolf" | "cat", _) if has(18, 1) => "sits",
        ("fox", _) if has(19, 32) => "lies",
        ("fox", _) if has(19, 1) => "sits",
        ("fox", _) if has(19, 4) => "crouches",
        ("fox", _) if has(19, 64) => "digs",
        ("camel" | "camel_husk", 10) => "lies",
        ("panda", _) if has(23, 16) => "back",
        ("panda", _) if has(23, 8) => "sits",
        ("panda", _) if has(23, 4) => "rolls",
        ("armadillo", _) => ["", "rolls up", "rolled", "unrolls"][e.number(18).clamp(0, 3) as usize],
        ("bat", _) if has(16, 1) => "hangs",
        ("horse" | "donkey" | "mule" | "skeleton_horse" | "zombie_horse", _) if has(18, 32) => "rears",
        ("horse" | "donkey" | "mule" | "skeleton_horse" | "zombie_horse", _) if has(18, 16) => "eats",
        ("polar_bear", _) if on(18) => "rears",
        ("axolotl", _) if on(19) => "lies",
        ("allay", _) if on(16) => "dances",
        ("piglin", _) if on(19) => "dances",
        ("evoker" | "illusioner", _) if on(17) => "casts",
        ("pillager" | "vindicator" | "evoker" | "illusioner", _) if on(16) => "cheers",
        ("enderman", _) if on(17) => "screams",
        ("vex", _) if has(16, 1) => "attacks",
        ("frog", 8) => "croaks",
        ("frog" | "goat", 6) => "leaps",
        ("frog", 9) => "licks",
        ("breeze", 6) => "leaps",
        ("breeze", 15) => "slides",
        ("breeze", 16) => "shoots",
        ("breeze", 17) => "inhales",
        ("copper_golem", _) => ["", "gets", "finds nothing", "puts", "keeps"][e.number(17).clamp(0, 4) as usize],
        ("creaking", _) if on(18) => "falls apart",
        ("warden", 11) => "roars",
        ("warden", 12) => "sniffs",
        ("warden", 13) => "emerges",
        ("warden", 14) => "sinks",
        ("sniffer", _) => ["", "is happy", "scents", "sniffs", "searches", "digs", "rises"][e.number(18).clamp(0, 6) as usize],
        _ => "",
    }
}

/// One of Minecraft's animations.
pub struct Move {
    pub name: &'static str,
    pub seconds: f32,
    pub repeats: bool,
    /// How much of it is to be seen, 0 to 1.
    pub weight: f32,
}

/// Whether Minecraft's animations are all that moves it, apart from the look of the head.
pub fn is_animated(e: &Entity) -> bool {
    match e.kind.as_str() {
        "armadillo" | "bat" | "breeze" | "camel" | "camel_husk" | "copper_golem" | "creaking" | "frog" | "rabbit" | "sniffer" => {
            true
        }
        "axolotl" => e.is_baby(),
        "fox" => e.is_baby() && e.stance[0].is_empty(),
        _ => false,
    }
}

/// Which animations run. `walk` is how far the legs have gone, `stride` how much they swing.
pub fn moves(e: &Entity, walk: f32, stride: f32, partial: f32) -> Vec<Move> {
    let baby = e.is_baby();
    let pick = |grown, young| if baby { young } else { grown };
    let age = (e.age as f32 + partial) / 20.0;
    let stance_age = (e.stance_age as f32 + partial) / 20.0;
    let since = |status, ticks| e.since(status).filter(|t| *t < ticks).map(|t| (t as f32 + partial) / 20.0);
    let mut all = Vec::new();
    let mut add = |name, seconds, repeats, weight| all.push(Move { name, seconds, repeats, weight });
    // As fast as the feet go over the ground.
    let step = (stride * 2.5).min(1.0);
    // Now and then, at other times for each of them.
    let idle = |length: f32, pause: f32| {
        let t = (age + e.id as f32 * 1.7).rem_euclid(length + pause);
        (t < length && stride < 0.05).then_some(t)
    };
    let [now, before] = e.stance;
    match e.kind.as_str() {
        "armadillo" => match now {
            "rolls up" => {
                add(pick("Armadillo/ARMADILLO_ROLL_UP", "BabyArmadillo/ARMADILLO_BABY_ROLL_UP"), stance_age, false, 1.0)
            }
            "rolled" => {
                let peeks = since(64, 50).unwrap_or(9.0);
                add(pick("Armadillo/ARMADILLO_PEEK", "BabyArmadillo/ARMADILLO_BABY_PEEK"), peeks, false, 1.0);
            }
            "unrolls" => {
                add(pick("Armadillo/ARMADILLO_ROLL_OUT", "BabyArmadillo/ARMADILLO_BABY_ROLL_OUT"), stance_age, false, 1.0)
            }
            _ => add(pick("Armadillo/ARMADILLO_WALK", "BabyArmadillo/ARMADILLO_BABY_WALK"), walk * 0.6, true, step),
        },
        "axolotl" if baby => {
            let moving = stride > 0.05;
            let (name, seconds) = match (now, e.wet, e.on_ground) {
                ("lies", ..) => ("BabyAxolotl/BABY_AXOLOTL_PLAY_DEAD", 0.0),
                (_, true, false) if moving => ("BabyAxolotl/BABY_AXOLOTL_SWIM", age),
                (_, true, false) => ("BabyAxolotl/IDLE_UNDERWATER", age),
                (_, true, true) if moving => ("BabyAxolotl/WALK_FLOOR_UNDERWATER", walk),
                (_, true, true) => ("BabyAxolotl/IDLE_FLOOR_UNDERWATER", age),
                _ if moving => ("BabyAxolotl/AXOLOTL_WALK_FLOOR", walk),
                _ => ("BabyAxolotl/BABY_AXOLOTL_IDLE_FLOOR", age),
            };
            add(name, seconds, true, 1.0);
        }
        "bat" => add(if now == "hangs" { "Bat/BAT_RESTING" } else { "Bat/BAT_FLYING" }, age, true, 1.0),
        "breeze" => {
            add("Breeze/IDLE", age, true, 1.0);
            match (now, before) {
                ("leaps", _) => add("Breeze/JUMP", stance_age, false, 1.0),
                ("slides", _) => add("Breeze/SLIDE", stance_age, false, 1.0),
                ("shoots", _) => add("Breeze/SHOOT", stance_age, false, 1.0),
                ("inhales", _) => add("Breeze/INHALE", stance_age, false, 1.0),
                (_, "slides") if stance_age < 0.1 => add("Breeze/SLIDE_BACK", stance_age, false, 1.0),
                _ => {}
            }
        }
        "camel" | "camel_husk" => {
            if now == "lies" {
                add(pick("Camel/CAMEL_SIT", "CamelBaby/CAMEL_BABY_SIT"), stance_age, false, 1.0);
            } else if before == "lies" && stance_age < 2.6 {
                add(pick("Camel/CAMEL_STANDUP", "CamelBaby/CAMEL_BABY_STANDUP"), stance_age, false, 1.0);
            } else if e.number(19) != 0 {
                add(pick("Camel/CAMEL_DASH", "CamelBaby/CAMEL_BABY_DASH"), age, true, 1.0);
            } else {
                add(pick("Camel/CAMEL_WALK", "CamelBaby/CAMEL_BABY_WALK"), walk * if baby { 0.3 } else { 0.18 }, true, step);
            }
            if let Some(t) = idle(4.0, 3.0) {
                add(pick("Camel/CAMEL_IDLE", "CamelBaby/CAMEL_BABY_IDLE"), t, false, 1.0);
            }
        }
        "copper_golem" => {
            let held = e.equipment[..2].iter().any(Option::is_some);
            let work = match now {
                "gets" => "CopperGolem/COPPER_GOLEM_CHEST_INTERACTION_NOITEM_GET",
                "finds nothing" => "CopperGolem/COPPER_GOLEM_CHEST_INTERACTION_NOITEM_NOGET",
                "puts" => "CopperGolem/COPPER_GOLEM_CHEST_INTERACTION_ITEM_DROP",
                "keeps" => "CopperGolem/COPPER_GOLEM_CHEST_INTERACTION_ITEM_NODROP",
                _ => "",
            };
            if !work.is_empty() {
                add(work, stance_age, false, 1.0);
            } else if held {
                // The arms hold it out, even while it stands.
                add("CopperGolem/COPPER_GOLEM_WALK_ITEM", walk * 0.19, true, 1.0);
            } else {
                add("CopperGolem/COPPER_GOLEM_WALK", walk * 0.19, true, step);
                if let Some(t) = idle(3.5, 8.0) {
                    add("CopperGolem/COPPER_GOLEM_IDLE", t, false, 1.0);
                }
            }
        }
        "creaking" => {
            add("Creaking/CREAKING_WALK", walk * 0.06, true, step);
            if now == "falls apart" {
                add("Creaking/CREAKING_DEATH", stance_age, false, 1.0);
            } else if let Some(t) = since(4, 14) {
                add("Creaking/CREAKING_ATTACK", t, false, 1.0);
            } else if let Some(t) = since(66, 6) {
                add("Creaking/CREAKING_INVULNERABLE", t, false, 1.0);
            }
        }
        "fox" if is_animated(e) => add("FoxBaby/FOX_BABY_WALK", walk * 0.35, true, step),
        "frog" => match now {
            "croaks" => add("Frog/FROG_CROAK", stance_age, false, 1.0),
            "leaps" => add("Frog/FROG_JUMP", stance_age, false, 1.0),
            "licks" => add("Frog/FROG_TONGUE", stance_age, false, 1.0),
            _ if e.wet && stride > 0.05 => add("Frog/FROG_SWIM", age, true, step),
            _ if e.wet => add("Frog/FROG_IDLE_WATER", age, true, 1.0),
            _ => add("Frog/FROG_WALK", walk * 0.35, true, step),
        },
        "nautilus" | "zombie_nautilus" => add("Nautilus/SWIMMING", age, true, 1.0),
        "rabbit" => {
            if let Some(t) = since(1, 15) {
                add(pick("Rabbit/HOP", "BabyRabbit/HOP"), t, false, 1.0);
            } else if let Some(t) = idle(4.0, 11.0) {
                add(pick("Rabbit/IDLE_HEAD_TILT", "BabyRabbit/IDLE_HEAD_TILT"), t, false, 1.0);
            }
        }
        "sniffer" => {
            match now {
                "digs" => add("Sniffer/SNIFFER_DIG", stance_age, false, 1.0),
                "rises" => add("Sniffer/SNIFFER_STAND_UP", stance_age, false, 1.0),
                "searches" => add("Sniffer/SNIFFER_SNIFF_SEARCH", walk * 0.26, true, step),
                _ => add("Sniffer/SNIFFER_WALK", walk * 0.26, true, step),
            }
            match now {
                "is happy" => add("Sniffer/SNIFFER_HAPPY", stance_age, true, 1.0),
                "scents" => add("Sniffer/SNIFFER_SNIFFSNIFF", stance_age, true, 1.0),
                "sniffs" => add("Sniffer/SNIFFER_LONGSNIFF", stance_age, false, 1.0),
                _ => {}
            }
            if baby {
                add("Sniffer/BABY_TRANSFORM", 0.0, false, 1.0);
            }
        }
        "warden" => {
            match now {
                "roars" => add("Warden/WARDEN_ROAR", stance_age, false, 1.0),
                "sniffs" => add("Warden/WARDEN_SNIFF", stance_age, false, 1.0),
                "emerges" => add("Warden/WARDEN_EMERGE", stance_age, false, 1.0),
                "sinks" => add("Warden/WARDEN_DIG", stance_age, false, 1.0),
                _ => {}
            }
            if let Some(t) = since(4, 7) {
                add("Warden/WARDEN_ATTACK", t, false, 1.0);
            }
            if let Some(t) = since(62, 60) {
                add("Warden/WARDEN_SONIC_BOOM", t, false, 1.0);
            }
        }
        _ => {}
    }
    all
}

/// What it does, or did just now, and how much of it is to be seen.
fn doing(e: &Entity, partial: f32) -> (&'static str, f32) {
    let t = ((e.stance_age as f32 + partial) / CHANGE).min(1.0);
    let t = t * t * (3.0 - 2.0 * t);
    if e.stance[0].is_empty() { (e.stance[1], 1.0 - t) } else { (e.stance[0], t) }
}

/// Moves the whole creature. Here y points up and it looks along -z.
pub fn whole(e: &Entity, partial: f32) -> Mat4 {
    let (stance, w) = doing(e, partial);
    let age = e.stance_age as f32 + partial;
    let tilt = |angle: f32, height: f32, z: f32| {
        let around = Vec3::new(0.0, height, z);
        Mat4::from_translation(around) * Mat4::from_rotation_x(angle * w) * Mat4::from_translation(-around)
    };
    match (stance, e.kind.as_str()) {
        ("rears", "polar_bear") => tilt(1.0, 0.6, 0.4),
        ("rears", _) => tilt(0.75, 0.65, 0.5),
        ("back", _) => tilt(PI, 0.55, 0.0),
        ("rolls", _) => {
            let around = Vec3::new(0.0, 0.7, 0.0);
            let turn = Mat4::from_rotation_x(-age / 32.0 * TAU);
            Mat4::from_translation(around) * turn * Mat4::from_translation(-around)
        }
        ("lies", "axolotl") => Mat4::from_rotation_z(0.25 * w),
        ("dances", "allay") => {
            Mat4::from_rotation_y((age * 0.4).sin() * 0.6 * w) * Mat4::from_rotation_z((age * 0.4).cos() * 0.25 * w)
        }
        _ => Mat4::IDENTITY,
    }
}

/// How much more than its size a creeper that is about to explode has, across and up, and how white it is.
pub fn swell(e: &Entity, partial: f32) -> ([f32; 2], f32) {
    let t = ((e.swell[0] as f32 + (e.swell[1] as f32 - e.swell[0] as f32) * partial) / 28.0).clamp(0.0, 1.0);
    let shake = 1.0 + (t * 90.0).sin() * t * 0.01;
    (
        [(1.0 + t.powi(4) * 0.4) * shake, (1.0 + t.powi(4) * 0.1) / shake],
        if (t * 10.0) as i32 % 2 == 1 { 0.3 + t * 0.4 } else { 0.0 },
    )
}

/// Moves one bone after the walk has. `p` is place, turn and size, with y down and -z ahead.
pub fn bone(e: &Entity, name: &str, partial: f32, p: &mut [f32; 9]) {
    let kind = e.kind.as_str();
    let (stance, w) = doing(e, partial);
    let age = e.age as f32 + partial;
    let left = name.starts_with("left");
    // Of the left limbs, x and the sideways turns are mirrored.
    let side = if left { -1.0 } else { 1.0 };
    let since = |status| e.since(status).map(|t| t as f32 + partial);
    if w > 0.0 && !stance.is_empty() {
        let limb = name.trim_start_matches("left_").trim_start_matches("right_");
        // Turn around x and the rest of the way that a leg takes when it is folded under a body that has sunk.
        let folded = |down: f32, ahead: f32| [0.0, down, 0.0, ahead, 0.0, 0.0];
        let d: [f32; 6] = match (stance, kind, limb) {
            ("sits", "wolf", "body") => [0.0, 4.0, -2.0, -0.785, 0.0, 0.0],
            ("sits", "wolf", "upper_body") => [0.0, 2.0, 0.0, -0.35, 0.0, 0.0],
            ("sits", "wolf", "tail") => [0.0, 9.0, -2.0, 0.6, 0.0, 0.0],
            ("sits", "wolf", "hind_leg") => folded(6.8, -FRAC_PI_2),
            ("sits", "cat", "body") => [0.0, -1.5, 4.5, -0.75, 0.0, 0.0],
            ("sits", "cat", "head") => [0.0, -3.3, 1.0, 0.0, 0.0, 0.0],
            ("sits", "cat", "front_leg") => [0.0, 0.0, 1.0, 0.0, 0.0, 0.0],
            ("sits", "cat", "hind_leg") => folded(5.0, -FRAC_PI_2),
            ("sits", "cat", "tail1") => [0.0, 8.0, -2.0, 0.65, 0.0, 0.0],
            ("sits", "cat", "tail2") => [0.0, 3.0, -0.6, 1.5, 0.0, 0.0],
            ("sits", "fox", "body") => [0.0, -2.5, 3.5, -0.8, 0.0, 0.0],
            ("sits", "fox", "tail") => [0.0, 2.0, -1.0, 1.0, 0.0, 0.0],
            ("sits", "fox", "head") => [0.0, -5.0, 1.0, 0.0, 0.0, 0.0],
            ("sits", "fox", "hind_leg") => folded(5.0, -FRAC_PI_2),
            ("sits", "panda", "body") => [0.0, 1.0, 2.0, -1.15, 0.0, 0.0],
            ("sits", "panda", "head") => [0.0, -11.0, 11.0, 0.0, 0.0, 0.0],
            ("sits", "panda", "front_leg") => [0.0, -9.0, 4.0, -0.9, 0.0, 0.0],
            ("sits", "panda", "hind_leg") => [0.0, 6.0, -3.0, -1.4, -side * 0.3, 0.0],
            ("back", _, "front_leg" | "hind_leg") => [0.0, 0.0, 0.0, 0.35 * (age * 0.25).sin() * side, 0.0, side * 0.3],
            // Bodies sink until they lie on the ground, and legs stretch ahead of them.
            ("lies", "cat", "front_leg") => folded(8.9, -FRAC_PI_2),
            ("lies", "cat", "hind_leg") => folded(5.0, -FRAC_PI_2),
            ("lies", "cat", _) => [0.0, 5.0, 0.0, 0.0, 0.0, 0.0],
            ("lies", "fox", "front_leg" | "hind_leg") => folded(5.0, -FRAC_PI_2),
            ("lies", "fox", "head") => [0.0, 4.0, 0.0, 0.1, 0.5, 0.0],
            ("lies", "fox", "tail") => [0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            ("lies", "fox", "body") => [0.0, 5.0, 0.0, 0.0, 0.0, 0.0],
            ("crouches", _, "body" | "head") => [0.0, 2.0, 0.0, 0.0, 0.0, 0.0],
            ("digs", "fox", "head") => [0.0, 4.0, 0.0, 0.9, 0.0, 0.0],
            ("rears", "polar_bear", "head") => [0.0, 0.0, 0.0, -0.8, 0.0, 0.0],
            ("rears", "polar_bear", "hind_leg") => [0.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            ("rears", "polar_bear", "front_leg") => [0.0, 0.0, 0.0, 0.2, 0.0, 0.0],
            ("rears", _, "head_parts") => [0.0, 0.0, 0.0, -0.35, 0.0, 0.0],
            ("rears", _, "hind_leg") => [0.0, 0.0, 0.0, 0.75, 0.0, 0.0],
            ("rears", _, "front_leg") => [0.0, 0.0, 0.0, -0.6 + 0.6 * (age * 0.6 + side).sin(), 0.0, 0.0],
            ("eats", _, "head_parts") => [0.0, 7.0, 0.0, 1.65 + 0.05 * (age * 0.7).sin(), 0.0, 0.0],
            ("casts", _, "arm") => [0.0, 0.0, 0.0, 0.25 * (age * 0.66).cos(), 0.0, side * 2.36],
            ("cheers", _, "arm") => [0.0, 0.0, 0.0, 0.1 * (age * 0.66).cos(), 0.0, side * 2.5],
            ("cheers", _, "leg") => [0.0, 0.0, 0.0, 0.2 * (age * 0.6).sin() * side, 0.0, 0.0],
            ("dances", "piglin", "arm") => [0.0, 0.0, 0.0, 0.0, 0.0, side * (1.2 + 0.15 * (age * 0.5).sin())],
            ("dances", "piglin", "head") => [(age * 0.5).sin(), 0.4 * (age * 0.5).cos(), 0.0, 0.0, 0.0, 0.1 * (age * 0.5).sin()],
            ("dances", "piglin", "body") => [0.0, 0.35 * (age * 0.5).cos(), 0.0, 0.0, 0.0, 0.0],
            ("screams", _, "head") => [0.0, -5.0, 0.0, 0.0, 0.0, 0.0],
            ("screams", _, "hat") => [0.0, 5.0, 0.0, 0.0, 0.0, 0.0],
            ("attacks", _, "arm") => [0.0, 0.0, 0.0, -1.3, 0.0, 0.0],
            ("leaps", _, "leg" | "hind_leg") => [0.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            ("leaps", _, "arm" | "front_leg") => [0.0, 0.0, 0.0, -0.8, 0.0, 0.0],
            _ => [0.0; 6],
        };
        // The legs of a fox lie under another place than its body.
        for (value, change) in p.iter_mut().zip(d) {
            *value += change * w;
        }
    }
    // What the server announces once.
    match (kind, name) {
        ("sheep", "head") => {
            if let Some(t) = since(10).filter(|t| *t < 40.0) {
                let low = (t / 4.0).min((40.0 - t) / 4.0).min(1.0);
                p[1] += 9.0 * low;
                p[3] += (0.7 + 0.2 * (t * 1.5).sin()) * low;
            }
        }
        // Water flies off from the head to the tail.
        ("wolf", "real_head" | "body" | "upper_body" | "real_tail") => {
            let start = [("real_head", 0.0), ("upper_body", 2.0), ("body", 4.0), ("real_tail", 6.0)];
            let start = start.iter().find(|s| s.0 == name).map_or(0.0, |s| s.1);
            let stopped = since(56).unwrap_or(f32::MAX);
            if let Some(t) = since(8).map(|t| t - start).filter(|t| (0.0..32.0).contains(t) && stopped > *t) {
                let turn = (t * 1.7).sin() * (t / 32.0 * PI).sin() * 0.5;
                p[if matches!(name, "body" | "upper_body") { 4 } else { 5 }] += turn;
            }
        }
        ("iron_golem", "right_arm") if e.flower() => p[3] = -0.8 + 0.05 * (age * 0.1).sin(),
        ("ravager", "head" | "neck") => {
            if let Some(t) = since(39).filter(|t| *t < 40.0) {
                p[4] += (t * 0.5).sin() * 0.25 * (1.0 - t / 40.0);
            }
            if let Some(t) = since(4).filter(|t| *t < 10.0) {
                p[3] += (t / 10.0 * PI).sin() * if name == "neck" { 0.5 } else { -0.4 };
            }
        }
        ("hoglin" | "zoglin", "head") => {
            if let Some(t) = since(4).filter(|t| *t < 10.0) {
                p[3] -= (t / 10.0 * PI).sin() * 1.2;
            }
        }
        ("goat", "head") => {
            let [lowered, raised] = [58, 59].map(|s| since(s).unwrap_or(f32::MAX));
            let low = if lowered < raised { (lowered / 20.0).min(1.0) } else { (1.0 - raised / 20.0).max(0.0) };
            p[3] += low * 0.7;
        }
        ("warden", "left_tendril" | "right_tendril") => {
            let shaken = since(61).map_or(0.0, |t| (1.0 - t / 10.0).max(0.0));
            p[3] += (0.1 + shaken * 0.5) * (age * (0.1 + if shaken > 0.0 { 2.0 } else { 0.0 })).cos() * side;
        }
        ("guardian" | "elder_guardian", _) if name.starts_with("spike") => {
            // From the middle of the body. They come out while it rests.
            let out = 1.0 - e.spikes[0] - (e.spikes[1] - e.spikes[0]) * partial;
            let shake = 1.0 + (age * 1.5 + name.len() as f32).cos() * 0.01;
            let way = [p[0], p[1] - 16.0, p[2]].map(|v| v * (0.45 + 0.55 * out) * shake);
            (p[0], p[1], p[2]) = (way[0], 16.0 + way[1], way[2]);
        }
        ("evoker_fangs", _) => {
            let t = since(4).unwrap_or(0.0) / 20.0;
            match name {
                "base" => p[1] += 14.0 * (1.0 - (t * 5.0).min(1.0)).max(((t - 0.8) * 5.0).clamp(0.0, 1.0)),
                // Open while they come out, and then they shut.
                "upper_jaw" => p[5] = PI - 1.1 * jaw(t),
                "lower_jaw" => p[5] = PI + 1.1 * jaw(t),
                _ => {}
            }
        }
        _ => {}
    }
}

fn jaw(t: f32) -> f32 {
    (1.0 - ((t - 0.35) * 8.0).clamp(0.0, 1.0)) * (t * 6.0).min(1.0)
}

/// Whether a part of a model belongs to what the creature has or does now.
pub fn has(e: &Entity, bone: &str) -> bool {
    // Servers do not mention what is usual: that they have both.
    let horn = |index| e.value(index).and_then(Nbt::int) != Some(0);
    match (e.kind.as_str(), bone) {
        // Crossed arms, or two free ones.
        ("pillager" | "vindicator" | "evoker" | "illusioner", "arms") => !free_arms(e),
        ("pillager" | "vindicator" | "evoker" | "illusioner", "left_arm" | "right_arm") => free_arms(e),
        ("pillager" | "vindicator" | "evoker", "hat") => false,
        ("armadillo", "cube") => in_shell(e),
        ("armadillo", "body" | "left_hind_leg" | "right_hind_leg" | "tail") => !in_shell(e),
        ("frog", "croaking_body") => e.stance[0] == "croaks",
        ("frog", "tongue") => e.stance[0] == "licks",
        ("goat", "left_horn") => horn(19),
        ("goat", "right_horn") => horn(20),
        ("turtle", "egg_belly") => e.number(18) != 0,
        ("bee", "stinger") => e.number(18) & 4 == 0,
        ("donkey" | "mule" | "llama" | "trader_llama", "left_chest" | "right_chest") => e.number(19) != 0,
        ("evoker_fangs", _) => e.since(4).is_some_and(|t| t < 22),
        _ => true,
    }
}

fn in_shell(e: &Entity) -> bool {
    match e.stance[0] {
        "rolls up" => e.stance_age > 5,
        "rolled" => true,
        "unrolls" => e.stance_age < 25,
        _ => false,
    }
}

fn free_arms(e: &Entity) -> bool {
    e.kind == "pillager" || e.number(15) & 4 != 0 || matches!(e.stance[0], "casts" | "cheers")
}

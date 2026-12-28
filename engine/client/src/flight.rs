//! Flies along lines and writes down how long each frame took, for `experiments/horizon-bench`. The same steps, and the
//! same words in the file, as the driver that this benchmark uses for Minecraft.

use std::fs::File;
use std::io::Write;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use frost_render::Renderer;
use glam::DVec3;
use serde_json::{Value, json};

use crate::game::Game;
use crate::shell::Shell;

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Title,
    World,
    Load,
    Settle,
    Fly,
}

pub struct Flight {
    script: Value,
    out: File,
    phase: Phase,
    since: Instant,
    scene: usize,
    /// How many chunks there were, and since when nothing has changed.
    still: (usize, Instant),
    last: Instant,
    looked: Instant,
    frames: Vec<f64>,
    /// How many the renderer had drawn at the last look, and how many steps were none.
    drawn: u64,
    skipped: u32,
    /// How many sections in view waited for a worker, one number for each frame.
    waiting: Vec<usize>,
}

fn point(json: &Value) -> DVec3 {
    DVec3::from_array(std::array::from_fn(|i| json[i].as_f64().unwrap_or(0.0)))
}

impl Flight {
    /// To try a script without disturbing anybody. Its times say nothing.
    pub fn is_hidden(&self) -> bool {
        self.script["hidden"] == true
    }

    /// The script is JSON: `out`, `seconds`, `settle`, `timeout` and `scenes` with `name`, `from`, `to` and `pitch`.
    pub fn new(file: &std::path::Path) -> Result<Self, String> {
        let script: Value = serde_json::from_str(&crate::facts::read(file)?).map_err(|e| e.to_string())?;
        let out = File::create(script["out"].as_str().ok_or("no out")?).map_err(|e| e.to_string())?;
        let now = Instant::now();
        Ok(Self {
            script,
            out,
            phase: Phase::Title,
            since: now,
            scene: 0,
            still: (0, now),
            last: now,
            looked: now,
            frames: Vec::new(),
            drawn: 0,
            skipped: 0,
            waiting: Vec::new(),
        })
    }

    fn tell(&mut self, event: &str, mut more: Value) {
        more["event"] = event.into();
        more["epoch_ms"] = (SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64).into();
        // Without it the benchmark says that the run failed.
        let _ = writeln!(self.out, "{more}");
    }

    fn enter(&mut self, phase: Phase, now: Instant) {
        (self.phase, self.since, self.still) = (phase, now, (0, now));
    }

    /// Everything around is there and drawn, and has been for a second.
    fn is_ready(&mut self, game: &Game, renderer: &Renderer, at: Option<DVec3>, now: Instant) -> bool {
        // As often as the driver for Minecraft looks.
        if (now - self.looked).as_millis() < 10 {
            return false;
        }
        self.looked = now;
        let r = game.view_distance.max(2) - 1;
        let place = game.player.body.position;
        let [x, z] = [place.x, place.z].map(|v| (v / 16.0).floor() as i32);
        let around = || {
            let mut all = (-r..=r).flat_map(|dx| (-r..=r).map(move |dz| [dx, dz]));
            all.all(|[dx, dz]| dx * dx + dz * dz > r * r || game.map.chunk([x + dx, z + dz]).is_some())
        };
        let near = at.is_none_or(|at| at.distance_squared(place) <= 4.0);
        let chunks = game.map.len();
        if !game.ready || !near || chunks != self.still.0 || renderer.terrain.is_busy() || !around() {
            self.still = (chunks, now);
        }
        (now - self.still.1).as_secs_f64() >= 1.0
    }

    /// Puts the player on the line of the scene.
    fn place(&self, game: &mut Game, part: f64) {
        let scene = &self.script["scenes"][self.scene];
        let (from, to) = (point(&scene["from"]), point(&scene["to"]));
        game.player.place(from.lerp(to, part));
        game.player.body.velocity = DVec3::ZERO;
        game.player.yaw = (-(to.x - from.x)).atan2(to.z - from.z).to_degrees() as f32;
        game.player.pitch = scene["pitch"].as_f64().unwrap_or(0.0) as f32;
        game.player.flying = true;
    }

    /// To the next scene, if there is one.
    fn start(&mut self, game: &mut Game, now: Instant) -> bool {
        let scene = self.script["scenes"][self.scene].clone();
        if scene.is_null() {
            self.tell("done", json!({}));
            return false;
        }
        let from = point(&scene["from"]);
        game.say("/time set 6000");
        game.say(&format!("/tp @s {:.3} {:.3} {:.3}", from.x, from.y, from.z));
        self.tell("teleport", json!({ "scene": scene["name"] }));
        self.enter(Phase::Load, now);
        true
    }

    /// Before each frame. `false` at the end.
    pub fn step(&mut self, shell: &mut Shell, renderer: &Renderer) -> bool {
        let now = Instant::now();
        // A frame that was not drawn is none: its time belongs to the next one.
        let drawn = renderer.frames != std::mem::replace(&mut self.drawn, renderer.frames);
        let took = (now - self.last).as_secs_f64() * 1000.0;
        if drawn {
            self.last = now;
        }
        let elapsed = (now - self.since).as_secs_f64();
        if self.phase == Phase::Title {
            let [width, height] = shell.input.screen_size;
            let distance = shell.settings.view_distance;
            self.tell(
                "title",
                json!({ "gpu": renderer.description(), "vendor": "", "backend": "wgpu", "driver": "",
                "size": [width, height], "render_distance": distance, "simulation_distance": 12 }),
            );
            self.enter(Phase::World, now);
        }
        let waits = matches!(self.phase, Phase::World | Phase::Load);
        let Some(game) = shell.game.as_mut().filter(|_| !waits || elapsed < self.script["timeout"].as_f64().unwrap_or(300.0))
        else {
            // Before the world begins there is no game yet.
            if self.phase == Phase::World && elapsed < 60.0 && !shell.menu.asks() {
                return true;
            }
            self.tell("timeout", json!({ "phase": shell.menu.message() }));
            return false;
        };
        let scene = self.script["scenes"][self.scene].clone();
        if scene.is_null() {
            // One more frame may come after the end.
            return false;
        }
        let name = &scene["name"];
        match self.phase {
            Phase::Title => {}
            Phase::World => {
                if self.is_ready(game, renderer, None, now) {
                    let ready = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64 - 1000;
                    self.tell("world", json!({ "ready_epoch_ms": ready, "chunks": self.still.0 }));
                    game.say("/weather clear");
                    return self.start(game, now);
                }
            }
            Phase::Load => {
                let from = point(&scene["from"]);
                if game.player.body.position.distance_squared(from) < 1024.0 {
                    self.place(game, 0.0);
                }
                if self.is_ready(game, renderer, Some(from), now) {
                    let load = (self.still.1 - self.since).as_secs_f64() * 1000.0;
                    self.tell("loaded", json!({ "scene": name, "load_ms": load, "chunks": self.still.0 }));
                    self.enter(Phase::Settle, now);
                }
            }
            Phase::Settle => {
                self.place(game, 0.0);
                if elapsed >= self.script["settle"].as_f64().unwrap_or(2.0) {
                    self.frames.clear();
                    self.waiting.clear();
                    self.skipped = 0;
                    self.tell("fly", json!({ "scene": name }));
                    self.enter(Phase::Fly, now);
                }
            }
            Phase::Fly => {
                if drawn {
                    self.frames.push(took);
                    self.waiting.push(renderer.terrain.stats.waiting);
                } else {
                    self.skipped += 1;
                }
                let part = (elapsed / self.script["seconds"].as_f64().unwrap_or(12.0)).min(1.0);
                self.place(game, part);
                if part >= 1.0 {
                    let mut entities = std::collections::BTreeMap::from([("all", game.crowd.all.len())]);
                    game.crowd.all.values().for_each(|e| *entities.entry(e.kind.as_str()).or_default() += 1);
                    let frames = std::mem::take(&mut self.frames);
                    let mut waiting = std::mem::take(&mut self.waiting);
                    waiting.sort_unstable();
                    let at = |part: usize| waiting.get((waiting.len() * part / 100).min(waiting.len().max(1) - 1));
                    let waiting = json!({ "skipped": self.skipped, "waiting_p50": at(50), "waiting_p95": at(95), "waiting_max": at(100),
                        "sections": renderer.terrain.stats.sections, "drawn": renderer.terrain.stats.drawn });
                    println!("{name} {waiting}");
                    self.tell(
                        "flown",
                        json!({ "scene": name, "frame_ms": frames, "entities": entities, "chunks": game.map.len() }),
                    );
                    self.scene += 1;
                    return self.start(game, now);
                }
            }
        }
        true
    }
}

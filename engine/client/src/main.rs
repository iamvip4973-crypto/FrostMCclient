//! Frost Client: the window, input and the loop.
// No black window next to the game. What is written still reaches whoever redirects it.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod account;
mod advancements;
mod art;
mod audio;
mod backdrop;
mod bidi;
mod blocks;
mod board;
mod bodies;
mod border;
mod chat;
mod contents;
mod dialogs;
mod entities;
mod facts;
mod files;
mod flight;
mod font;
mod forms;
mod game;
mod guest;
mod hand;
mod hints;
mod home;
mod hotbars;
mod hud;
mod input;
mod interact;
mod inventory;
mod java_mods;
mod keys;
mod layout;
mod lighter;
mod loaders;
mod maps;
mod market;
mod menu;
mod modules;
mod overlay;
mod packs;
mod panels;
mod particles;
mod pistons;
mod poses;
mod recipes;
mod ride;
mod screen;
mod script;
mod server_packs;
mod servers;
mod settings;
mod shaders;
mod shell;
mod shot;
mod skins;
mod sky;
mod sounds;
mod spectate;
mod statistics;
mod system;
mod text;
mod ui;
mod watch;
mod ways;
mod weather;
mod worlds;

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use audio::Audio;
use contents::Contents;
use files::{Files, Unifont};
use frost_assets::Sprites;
use frost_core_poc::{TICKS_PER_SECOND, clock::FixedStep};
use frost_render::{Look, Renderer};
use game::Controls;
use home::Home;
use keys::Bind;
use screen::Press;
use script::{Script, Wish};
use settings::Settings;
use shell::Shell;
use watch::{Ending, Watch};
use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, DeviceId, ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::PhysicalKey;
use winit::window::{CursorGrabMode, Fullscreen, Window, WindowId};
use worlds::Tools;

const USAGE: &str = "frost-client [--minecraft <Minecraft's folder>] [--version <such as 26.1.2>] [--jar <Minecraft client.jar, otherwise the installed Minecraft is used>] \
[--data <folder written by FrostPrepare>] [--folder <for settings and servers>] [--server <host:port>] --account (reads from the input who plays; the Frost Launcher writes it) [--banner <scene:number>] [--distance <chunks>] [--size <width>x<height>] \
[--java <Java 25> --libraries <Minecraft's libraries folder> [--fabric <folder with Fabric Loader's jars>]] [--loaders <folder of a launcher with NeoForge, Forge or Quilt>] [--memory <megabytes for each Java program>] [--keeps <file of a mod that Frost must not change>] [--no-vsync] [--assets <Minecraft's assets folder>] [--asset-index <id>] [--volume <0 to 1>] [--script <file>] [--flight <file for the benchmark>] [--safe]";

struct Arguments {
    /// Minecraft's folder, or the library of Frost's launcher.
    minecraft: Option<PathBuf>,
    /// Without both, Frost looks for the player's Minecraft.
    jar: Option<PathBuf>,
    /// Without it, Frost reads it out of Minecraft once.
    data: Option<PathBuf>,
    /// Frost's own files.
    folder: Option<PathBuf>,
    /// The launcher says on the input who plays.
    account: bool,
    /// Joins this one at once.
    server: Option<String>,
    size: [u32; 2],
    /// Minecraft's folder with the sounds.
    assets: Option<PathBuf>,
    /// Runs the worlds on this computer.
    java: Option<PathBuf>,
    memory: Option<u32>,
    keeps: Vec<String>,
    libraries: Option<PathBuf>,
    /// Fabric Loader and its libraries, for Java mods.
    fabric: Option<PathBuf>,
    /// A folder of a launcher with other loaders.
    loaders: Option<PathBuf>,
    /// Number of the list of assets.
    index: String,
    /// Which Minecraft, if it is not the usual one.
    version: Option<String>,
    /// Without the player's resource packs and Java mods.
    safe: bool,
    /// Plays these orders without a window.
    script: Option<PathBuf>,
    /// Flies and measures, see `flight.rs`.
    flight: Option<PathBuf>,
    /// What is different from the kept settings.
    changes: Vec<Change>,
}

type Change = Box<dyn Fn(&mut Settings)>;

fn arguments() -> Option<Arguments> {
    let mut out = Arguments {
        minecraft: None,
        jar: None,
        data: None,
        folder: None,
        account: false,
        server: None,
        size: [1280, 720],
        assets: None,
        java: None,
        memory: None,
        keeps: Vec::new(),
        libraries: None,
        fabric: None,
        loaders: None,
        index: "36".into(),
        version: None,
        safe: false,
        script: None,
        flight: None,
        changes: Vec::new(),
    };
    let mut args = std::env::args().skip(1);
    while let Some(key) = args.next() {
        if key == "--no-vsync" {
            out.changes.push(Box::new(|s| s.vsync = false));
            continue;
        }
        if key == "--account" {
            out.account = true;
            continue;
        }
        if key == "--safe" {
            out.safe = true;
            continue;
        }
        let value = args.next()?;
        match key.as_str() {
            "--minecraft" => out.minecraft = Some(value.into()),
            "--jar" => out.jar = Some(value.into()),
            "--data" => out.data = Some(value.into()),
            "--folder" => out.folder = Some(value.into()),
            "--assets" => out.assets = Some(value.into()),
            "--java" => out.java = Some(value.into()),
            // A mod that the launcher looks after.
            "--keeps" => out.keeps.push(value),
            "--memory" => out.memory = Some(value.parse().ok().filter(|m| *m >= 512)?),
            "--libraries" => out.libraries = Some(value.into()),
            "--fabric" => out.fabric = Some(value.into()),
            "--loaders" => out.loaders = Some(value.into()),
            "--asset-index" => out.index = value,
            "--version" => out.version = Some(value),
            "--volume" => {
                let volume = value.parse().ok().filter(|v| (0.0..=1.0).contains(v))?;
                out.changes.push(Box::new(move |s| s.volumes[0] = volume));
            }
            "--banner" => out.changes.push(Box::new(move |s| s.offer_banner(&value))),
            "--distance" => {
                let distance = value.parse().ok().filter(|d| (2..=32).contains(d))?;
                out.changes.push(Box::new(move |s| s.view_distance = distance));
            }
            "--server" => out.server = Some(value),
            "--size" => {
                let (width, height) = value.split_once('x')?;
                out.size = [width.parse().ok()?, height.parse().ok()?];
            }
            "--script" => out.script = Some(value.into()),
            "--flight" => out.flight = Some(value.into()),
            _ => return None,
        }
    }
    Some(out)
}

fn main() {
    let Some(arguments) = arguments() else {
        system::tell(USAGE);
        std::process::exit(2);
    };
    let quiet = arguments.script.is_some();
    if let Err(error) = run(arguments) {
        if quiet {
            eprintln!("{error}")
        } else {
            system::tell(&error)
        }
        std::process::exit(1);
    }
}

fn run(arguments: Arguments) -> Result<(), String> {
    let start = Instant::now();
    // A script neither depends on the player's settings nor changes them.
    let folder = arguments.folder.clone().unwrap_or_else(|| match arguments.script {
        Some(_) => std::env::temp_dir().join("frost-script"),
        None => settings::usual_folder(),
    });
    watch::report_to(&folder, arguments.script.is_none());
    let (watch, ending) = Watch::begin(&folder);
    run_in(folder, arguments, ending, start)?;
    watch.into_iter().for_each(Watch::end);
    Ok(())
}

fn run_in(folder: PathBuf, arguments: Arguments, ending: Ending, start: Instant) -> Result<(), String> {
    let login = arguments.account.then(account::Login::read).transpose()?;
    // Only the launcher knows whether somebody owns Minecraft. Nobody can play in a script or a measured flight.
    if login.is_none() && arguments.script.is_none() && arguments.flight.is_none() {
        return Err("Start Frost from the Frost Launcher. You sign in with Microsoft there.".into());
    }
    // Before anything looks at the mods and packs.
    let recovered = frost_discover::recover(&folder);
    let safe = arguments.safe || ending != Ending::Proper;
    let packs = if safe { Vec::new() } else { packs::chosen(&folder) };
    let mut settings = if arguments.script.is_some() && arguments.folder.is_none() {
        Settings::default()
    } else {
        settings::load(&folder, Settings::FILE)
    };
    if let Some(login) = &login {
        settings.player.clone_from(&login.name);
    }
    arguments.changes.iter().for_each(|change| change(&mut settings));
    let settings = settings.checked();
    let home = match &arguments.jar {
        Some(jar) => {
            let (java, libraries, fabric) = (arguments.java.clone(), &arguments.libraries, &arguments.fabric);
            let tools = Tools::find(java, jar, libraries.as_deref(), fabric.as_deref());
            Home { jar: jar.clone(), assets: arguments.assets.clone().unwrap_or_default(), index: arguments.index.clone(), tools }
        }
        None => {
            let mut home = home::find(arguments.minecraft.as_deref(), arguments.version.as_deref().unwrap_or(home::USUAL))?;
            home.tools.java = arguments.java.clone().unwrap_or(home.tools.java);
            home
        }
    };
    let mut home = home;
    frost_net::play(home::version(&home.jar)?)?;
    // Those of the player's own launcher too.
    let place = home.jar.ancestors().nth(3).filter(|_| arguments.jar.is_none());
    let extra = arguments.loaders.as_deref().into_iter().chain(place).collect::<Vec<_>>();
    let extra = loaders::find(&extra, &folder);
    home.tools.loaders.extend(extra);
    let data = arguments.data.clone().unwrap_or_else(|| contents::plain_facts(&folder, &home.jar));
    let files = Some(&home.assets).filter(|a| !a.as_os_str().is_empty()).and_then(|assets| {
        let files = Files::open(assets, &home.index);
        files.inspect_err(|e| eprintln!("no sound, no languages, few letters: {e}")).ok()
    });
    let audio = Audio::open(files.as_ref(), settings.volumes);
    let letters = Rc::new(Unifont::new(files));
    let (contents, sprites) = Contents::load(&home.jar, &[], &packs, &data, &letters, &settings.language, None)?;
    println!("loaded in {:?}", start.elapsed());
    let look = Arc::clone(&contents.look);
    if !packs.is_empty() {
        audio.send(audio::Order::Wear { jar: home.jar.clone(), mods: Vec::new(), packs: packs.clone() });
    }
    let skins = skins::Skins::new(folder.join("skins"));
    let mut shell = Shell::new(contents, [home.jar, data], audio, settings, folder);
    shell.art.skins = skins;
    shell.login = login;
    shell.packs = packs;
    shell.tools = home.tools;
    shell.tools.memory = arguments.memory.unwrap_or(shell.tools.memory);
    shell.menu.ending = ending;
    shell.menu.shop.market.fixed.clone_from(&arguments.keeps);
    shell.menu.shop.said = match recovered {
        Ok(true) => Some("Frost ended while it changed your mods. The change was taken back.".into()),
        Ok(false) => None,
        Err(problem) => Some(problem.to_string()),
    };
    if safe {
        shell.enter_safe_mode();
    }
    shell.menu.saves_in = home::saves(arguments.minecraft.as_deref());
    shell.menu.loaders = shell.tools.kinds();
    if let Some(server) = &arguments.server {
        shell.join(server.clone());
    }

    if let Some(script) = &arguments.script {
        let script = Script::new(&facts::read(script)?)?;
        return play(&arguments, shell, &look, sprites, script);
    }
    let event_loop = EventLoop::new().map_err(|e| e.to_string())?;
    system::go_first();
    system::take_time();
    let flight = arguments.flight.as_deref().map(flight::Flight::new).transpose()?;
    let mut app = App {
        flight,
        size: arguments.size,
        look,
        sprites: Some(sprites),
        shell,
        screen: None,
        clock: FixedStep::new(TICKS_PER_SECOND),
        last_frame: Instant::now(),
        captured: false,
        focused: true,
        error: None,
    };
    event_loop.run_app(&mut app).map_err(|e| e.to_string())?;
    app.error.map_or(Ok(()), Err)
}

/// Plays a script without a window. With a server it starts when the player stands in the world, otherwise in the menu.
fn play(arguments: &Arguments, mut shell: Shell, look: &Arc<Look>, sprites: Sprites, mut script: Script) -> Result<(), String> {
    let mut renderer = Renderer::new(None::<Arc<Window>>, arguments.size, false, look, sprites)?;
    println!("{}", renderer.description());
    let mut last = Instant::now();
    let mut clock = FixedStep::new(TICKS_PER_SECOND);
    shell.input.screen_size = arguments.size;
    let mut entering = false;
    let mut inviting = false;
    let mut down = Vec::new();
    loop {
        let now = Instant::now();
        let ticks = clock.advance((now - last).mul_f32(shell.speed()));
        last = now;
        for _ in 0..ticks {
            shell.receive(&mut renderer);
            let keys = loop {
                if let (Some(_), true) = (&arguments.server, shell.menu.is_open() && !script.started) {
                    if let Some(reason) = shell.menu.message() {
                        return Err(reason);
                    }
                    break Controls::default();
                }
                if let Some(text) = shell.menu.message().filter(|_| entering) {
                    return Err(text);
                }
                entering &= shell.game.as_ref().is_none_or(|g| !g.ready);
                inviting &= !shell.mods_are_here();
                let asked = shell.menu.asks();
                if entering || inviting || shell.game.as_ref().is_some_and(|g| !g.ready && !asked) {
                    break Controls::default();
                }
                let (mut turned, mut slot) = shell.game.as_ref().map_or(([0.0; 2], 0), |g| {
                    let own = [g.player.yaw, g.player.pitch];
                    (g.freelook.map_or(own, |f| f.0), g.player.slot)
                });
                let answer = script.tick(&mut turned, &mut slot);
                if let Some(game) = &mut shell.game {
                    game.player.slot = slot;
                    match &mut game.freelook {
                        Some((camera, _)) => *camera = turned,
                        None => [game.player.yaw, game.player.pitch] = turned,
                    }
                }
                match answer {
                    Ok(keys) => break keys,
                    Err(Wish::Done) => return Ok(()),
                    Err(Wish::Enter) => entering = true,
                    Err(Wish::Mods) => inviting = true,
                    Err(Wish::Where) => println!("{}", shell.game.as_ref().map_or("in the menu".into(), |g| g.describe())),
                    Err(Wish::Crash) => panic!("the script wants it"),
                    Err(Wish::Sounds) => shell.audio.report().iter().for_each(|line| println!("  {line}")),
                    Err(Wish::Say(text)) => shell.game.iter_mut().for_each(|g| g.say(&text)),
                    Err(Wish::Press(presses)) => {
                        for press in &presses {
                            match press {
                                Press::Key(key) => shell.hold(Bind::Key(*key), true, false),
                                Press::Down(button) => shell.hold(Bind::Mouse(*button), true, false),
                                Press::Up(button) => shell.hold(Bind::Mouse(*button), false, false),
                                other => shell.press(other),
                            }
                        }
                        down.extend(presses.iter().filter_map(|p| if let Press::Key(key) = p { Some(*key) } else { None }));
                        if shell.quit {
                            return Ok(());
                        }
                    }
                    Err(Wish::Mouse(place)) => {
                        let scale = if shell.menu.is_open() { menu::scale(arguments.size) } else { ui::scale(arguments.size, 0) };
                        shell.input.mouse = place.map(|v| v * scale);
                        shell.press(&Press::Moved);
                    }
                    Err(Wish::Shift(down)) => shell.input.held.shift = down,
                    Err(Wish::Picture(file)) => {
                        shell.draw(&mut renderer, 1.0);
                        shot::save(&file, &renderer.picture().ok_or("no picture")?)?;
                    }
                }
            };
            shell.tick(&mut renderer, Some(keys));
            // Nobody lets go of a key sooner.
            down.drain(..).for_each(|key| shell.hold(Bind::Key(key), false, false));
        }
        shell.draw(&mut renderer, clock.alpha() as f32);
        std::thread::sleep(Duration::from_millis(5));
    }
}

struct App {
    flight: Option<flight::Flight>,
    size: [u32; 2],
    look: Arc<Look>,
    sprites: Option<Sprites>,
    shell: Shell,
    screen: Option<(Arc<Window>, Renderer)>,
    clock: FixedStep,
    last_frame: Instant,
    /// The mouse turns the view.
    captured: bool,
    focused: bool,
    error: Option<String>,
}

/// Frames in a second while nobody needs more: on Frost's pages, and behind other windows.
const PAGE_FRAMES: u32 = 60;
const BACKGROUND_FRAMES: u32 = 30;

impl App {
    fn capture(&mut self, capture: bool) {
        let Some((window, _)) = &self.screen else {
            return;
        };
        let grabbed = if capture {
            window.set_cursor_grab(CursorGrabMode::Locked).or_else(|_| window.set_cursor_grab(CursorGrabMode::Confined))
        } else {
            window.set_cursor_grab(CursorGrabMode::None)
        };
        window.set_cursor_visible(!capture);
        self.captured = capture && grabbed.is_ok();
        self.shell.input.release_all();
    }

    /// When the next frame may start.
    fn next_frame(&self) -> Option<Instant> {
        // Drawing without a limit takes the processor from the server that makes the terrain.
        let loading = self.shell.is_loading(self.flight.is_some());
        let own = self.shell.settings.most_frames;
        if self.flight.is_some() && !loading {
            return None;
        }
        let most = if !self.focused && self.flight.is_none() {
            BACKGROUND_FRAMES
        } else if self.shell.menu.is_open() || loading {
            PAGE_FRAMES
        } else {
            own
        };
        let most = if own > 0 { most.min(own) } else { most };
        (most > 0).then(|| self.last_frame + Duration::from_secs(1) / most)
    }

    fn step(&mut self, event_loop: &ActiveEventLoop) {
        if self.shell.quit {
            return event_loop.exit();
        }
        if self.captured == self.shell.has_pages() && self.flight.is_none() {
            self.capture(!self.captured);
        }
        let Some((window, renderer)) = &mut self.screen else {
            return;
        };
        if window.fullscreen().is_some() != self.shell.settings.fullscreen {
            window.set_fullscreen(self.shell.settings.fullscreen.then_some(Fullscreen::Borderless(None)));
        }
        let now = Instant::now();
        let elapsed = now - self.last_frame;
        self.last_frame = now;
        self.shell.receive(renderer);
        for _ in 0..self.clock.advance(elapsed.mul_f32(self.shell.speed())) {
            self.shell.tick(renderer, None);
        }
        if self.flight.as_mut().is_some_and(|f| !f.step(&mut self.shell, renderer)) {
            return event_loop.exit();
        }
        self.shell.draw(renderer, self.clock.alpha() as f32);
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let Some(sprites) = self.sprites.take() else {
            return;
        };
        let [width, height] = self.size;
        let hidden = self.flight.as_ref().is_some_and(flight::Flight::is_hidden);
        let attributes = Window::default_attributes()
            .with_visible(!hidden)
            .with_active(!hidden)
            .with_title("Frost")
            .with_inner_size(winit::dpi::PhysicalSize::new(width, height));
        let screen = event_loop.create_window(attributes).map_err(|e| e.to_string()).and_then(|window| {
            let window = Arc::new(window);
            let size = window.inner_size();
            let renderer = Renderer::new(
                Some(Arc::clone(&window)),
                [size.width, size.height],
                self.shell.settings.vsync,
                &self.look,
                sprites,
            )?;
            println!("{}", renderer.description());
            Ok((window, renderer))
        });
        match screen {
            Ok(screen) => self.screen = Some(screen),
            Err(error) => {
                self.error = Some(error);
                event_loop.exit();
            }
        }
        if let Some((window, _)) = &self.screen {
            self.shell.input.screen_size = window.inner_size().into();
        }
        self.last_frame = Instant::now();
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some((_, renderer)) = &mut self.screen {
                    renderer.resize([size.width, size.height]);
                }
                self.shell.input.screen_size = [size.width, size.height];
            }
            WindowEvent::Focused(focused) => {
                (self.focused, self.shell.focused) = (focused, focused);
                if !focused && self.flight.is_none() {
                    self.shell.pause();
                    self.shell.input.release_all();
                }
            }
            WindowEvent::ModifiersChanged(keys) => {
                self.shell.input.held = screen::Held {
                    shift: keys.state().shift_key(),
                    control: keys.state().control_key(),
                    alt: keys.state().alt_key(),
                };
            }
            WindowEvent::CursorMoved { position, .. } if !self.captured => {
                self.shell.input.mouse = [position.x as f32, position.y as f32];
                self.shell.press(&Press::Moved);
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let number = match button {
                    MouseButton::Left => 0,
                    MouseButton::Right => 1,
                    MouseButton::Middle => 2,
                    MouseButton::Back => 3,
                    MouseButton::Forward => 4,
                    MouseButton::Other(n) => 5 + n.min(200) as u8,
                };
                self.shell.hold(Bind::Mouse(number), state == ElementState::Pressed, false);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let up = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32,
                };
                if up != 0.0 {
                    self.shell.press(&Press::Wheel(up));
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let PhysicalKey::Code(key) = event.physical_key else {
                    return;
                };
                // The key that opens the chat is not typed into it.
                let typing = self.shell.has_pages();
                self.shell.hold(Bind::Key(key), event.state == ElementState::Pressed, event.repeat);
                if let Some(text) = event.text.filter(|_| typing && event.state == ElementState::Pressed) {
                    self.shell.press(&Press::Text(text.to_string()));
                }
            }
            _ => {}
        }
    }

    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta: (x, y) } = event
            && self.captured
        {
            self.shell.turn([x as f32, y as f32]);
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        match self.next_frame().filter(|at| *at > Instant::now()) {
            Some(at) => event_loop.set_control_flow(ControlFlow::WaitUntil(at)),
            None => {
                event_loop.set_control_flow(ControlFlow::Poll);
                self.step(event_loop);
            }
        }
    }
}

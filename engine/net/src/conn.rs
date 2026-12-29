//! The connection: one thread reads, decodes and answers what needs no decision; anyone may send.

use std::collections::HashMap;
use std::io::{self, BufReader, Read, Write};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use flate2::Compression;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;

use crate::buf::{Bad, Reader, Writer};
use crate::commands::Commands;
use crate::event::{self, Closed, Event, Spawn};
use crate::fabric::{Fabric, Heard};
use crate::loaders;
use crate::nbt::Nbt;
use crate::packs::{self, PackOffer};
use crate::relay::Relay;
use crate::secure::{self, Account, Chat, Lock, Locks, Unlock, hold};
use crate::version::{self, V26_2, V26_4, before, version};

/// The protocol's own limits.
const MAX_FRAME: usize = (1 << 21) - 1;
const MAX_PACKET: usize = 1 << 23;
/// Events that wait for the game before the reader waits too, so a stalled game does not fill the memory.
const QUEUE: usize = 4096;

#[derive(Debug)]
pub struct Options {
    pub host: String,
    pub port: u16,
    pub name: String,
    pub view_distance: u8,
    /// Code of the language, for servers that speak several.
    pub language: String,
    /// Hears everything that the server says after the login.
    pub relays: Vec<Relay>,
    /// Another server has sent the player here.
    pub transferred: bool,
    /// It is the server of a world on this computer.
    pub own: bool,
    /// The first of the relays answers the server before the game, because both have a loader that Frost does not speak
    /// for. The text is what its client adds to the name of the server.
    pub guided: Option<&'static str>,
    pub cookies: Cookies,
    pub account: Option<Account>,
}

/// What servers have asked to keep, for the one that they send the player to.
pub type Cookies = Arc<Mutex<HashMap<String, Vec<u8>>>>;

pub struct Output {
    pub stream: TcpStream,
    /// Packets of at least this size are compressed. Negative: none are.
    pub threshold: i32,
    /// Towards the server of a game, whose packets may be those of an older version.
    pub playing: bool,
    pub(crate) cipher: Option<Lock>,
}

impl Output {
    pub fn new(stream: TcpStream) -> Self {
        Self { stream, threshold: -1, playing: false, cipher: None }
    }
}

pub struct Connection {
    pub events: Receiver<Event>,
    output: Arc<Mutex<Output>>,
    chat: Arc<Mutex<Chat>>,
}

impl Drop for Connection {
    fn drop(&mut self) {
        // Ends the reading thread too.
        let _ = lock(&self.output).stream.shutdown(Shutdown::Both);
    }
}

impl Connection {
    /// Returns at once. The outcome arrives as an event.
    pub fn open(mut options: Options) -> io::Result<Self> {
        let (sender, events) = sync_channel(QUEUE);
        let address = (options.host.as_str(), options.port).to_socket_addrs()?.next().ok_or(io::ErrorKind::AddrNotAvailable)?;
        let stream = TcpStream::connect_timeout(&address, Duration::from_secs(10))?;
        stream.set_nodelay(true)?;
        // The server sends something at least every 15 seconds.
        stream.set_read_timeout(Some(Duration::from_secs(30)))?;
        stream.set_write_timeout(Some(Duration::from_secs(10)))?;
        let output = Arc::new(Mutex::new(Output::new(stream.try_clone()?)));
        let chat = Arc::<Mutex<Chat>>::default();
        let session = Session {
            chat: Arc::clone(&chat),
            input: Input::new(stream),
            output: Arc::clone(&output),
            sender,
            relays: std::mem::take(&mut options.relays),
            own: options.own,
            guided: options.guided.is_some(),
            skipped: Vec::new(),
            cookies: Arc::clone(&options.cookies),
        };
        std::thread::Builder::new().name("frost-net".into()).spawn(move || session.run(&options))?;
        Ok(Self { events, output, chat })
    }

    /// A failed write is not reported here: the reading side sees the closed connection.
    pub fn send(&self, packet: &Writer) {
        let _ = send(&self.output, packet);
    }

    /// Signed if the player has a key for it.
    pub fn say(&self, text: &str, unix_ms: i64) {
        // Held until it is sent: the server wants the messages in their order.
        let mut chat = hold(&self.chat);
        self.send(&chat.say(text, unix_ms));
    }

    /// A command without its slash. What the player says in it is signed.
    pub fn command(&self, text: &str, known: &Commands, unix_ms: i64) {
        let mut chat = hold(&self.chat);
        self.send(&chat.command(text, known.said(text), unix_ms));
    }
}

pub(crate) fn lock(output: &Mutex<Output>) -> std::sync::MutexGuard<'_, Output> {
    output.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn send(output: &Mutex<Output>, packet: &Writer) -> io::Result<()> {
    let mut output = lock(output);
    let older = if output.playing { version::outgoing(&packet.0).ok() } else { None };
    let data = older.as_ref().unwrap_or(&packet.0);
    let body = match usize::try_from(output.threshold) {
        Err(_) => data.clone(),
        Ok(threshold) if data.len() < threshold => Writer::packet(0).raw(data).0,
        Ok(_) => {
            let mut encoder = ZlibEncoder::new(Writer::packet(data.len() as i32).0, Compression::fast());
            encoder.write_all(data)?;
            encoder.finish()?
        }
    };
    let mut frame = Writer::packet(body.len() as i32).raw(&body).0;
    if let Some(cipher) = &mut output.cipher {
        secure::lock(cipher, &mut frame);
    }
    output.stream.write_all(&frame)
}

#[derive(Debug)]
pub enum Stop {
    Io(io::Error),
    Bad(Bad),
    Server(Nbt),
    /// Nobody listens any more.
    Dropped,
}

impl From<io::Error> for Stop {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<Bad> for Stop {
    fn from(e: Bad) -> Self {
        Self::Bad(e)
    }
}

/// One direction of a connection, as packets.
pub struct Input {
    stream: BufReader<TcpStream>,
    cipher: Option<Unlock>,
    pub compressed: bool,
    frame: Vec<u8>,
    pub packet: Vec<u8>,
}

struct Session {
    input: Input,
    output: Arc<Mutex<Output>>,
    sender: SyncSender<Event>,
    /// Once the login is over.
    relays: Vec<Relay>,
    own: bool,
    guided: bool,
    /// Kinds of packets that could not be read.
    skipped: Vec<i32>,
    cookies: Cookies,
    chat: Arc<Mutex<Chat>>,
}

impl Input {
    pub fn new(stream: TcpStream) -> Self {
        Self {
            stream: BufReader::with_capacity(1 << 16, stream),
            cipher: None,
            compressed: false,
            frame: Vec::new(),
            packet: Vec::new(),
        }
    }

    /// Reads the next packet into `self.packet` and gives its id. The fields start at the returned place.
    pub fn read(&mut self) -> Result<(i32, usize), Stop> {
        let mut len = 0;
        for i in 0.. {
            let mut byte = [0];
            self.stream.read_exact(&mut byte)?;
            if let Some(cipher) = &mut self.cipher {
                secure::unlock(cipher, &mut byte);
            }
            len |= usize::from(byte[0] & 0x7F) << (7 * i);
            if byte[0] & 0x80 == 0 {
                break;
            }
            if i == 2 {
                return Err(Bad::from("packet too long").into());
            }
        }
        debug_assert!(len <= MAX_FRAME);
        self.frame.resize(len, 0);
        self.stream.read_exact(&mut self.frame)?;
        if let Some(cipher) = &mut self.cipher {
            secure::unlock(cipher, &mut self.frame);
        }
        let mut r = Reader::new(&self.frame);
        let size = if self.compressed { r.var()? } else { 0 };
        self.packet.clear();
        if size == 0 {
            self.packet.extend_from_slice(r.data);
        } else {
            let size = usize::try_from(size).ok().filter(|&s| s <= MAX_PACKET).ok_or_else(|| Bad::from("packet too long"))?;
            // One more byte than announced shows a packet that lies about its size.
            ZlibDecoder::new(r.data).take(size as u64 + 1).read_to_end(&mut self.packet)?;
            if self.packet.len() != size {
                return Err(Bad::from("packet of a wrong size").into());
            }
        }
        let mut r = Reader::new(&self.packet);
        let id = r.var()?;
        Ok((id, self.packet.len() - r.data.len()))
    }
}

impl Session {
    fn run(mut self, options: &Options) {
        let closed = match self.play(options) {
            Ok(never) => match never {},
            Err(Stop::Dropped) => return,
            Err(Stop::Server(text)) => Closed::ByServer(text),
            Err(Stop::Io(e)) => Closed::Failed(e.to_string()),
            Err(Stop::Bad(e)) => Closed::Failed(e.0),
        };
        let _ = self.sender.send(Event::Closed(closed));
    }

    fn send(&self, packet: &Writer) -> Result<(), Stop> {
        Ok(send(&self.output, packet)?)
    }

    fn tell(&self, event: Event) -> Result<(), Stop> {
        self.sender.send(event).map_err(|_| Stop::Dropped)
    }

    fn play(&mut self, options: &Options) -> Result<std::convert::Infallible, Stop> {
        let port = options.port.to_be_bytes();
        self.send(
            &Writer::packet(0)
                .var(version().protocol)
                .string(&format!("{}{}", options.host, options.guided.unwrap_or_default()))
                .raw(&port)
                .var(if options.transferred { 3 } else { 2 }),
        )?;
        self.send(&Writer::packet(0).string(&options.name).raw(&options.account.as_ref().map_or([0; 16], |a| a.id)))?;
        self.log_in(options)?;
        self.send(&client_information(0, options.view_distance, &options.language))?;
        let mut registries = Registries::default();
        self.configure(&mut registries)?;
        self.game(options, registries)
    }

    /// What the server has announced starts in both directions around our `answer`.
    fn apply(&mut self, options: u8, threshold: i32, locks: &mut Option<Locks>, answer: &Writer) -> Result<(), Stop> {
        self.send(answer)?;
        if options & 1 != 0 {
            self.encrypt(locks.take().ok_or_else(|| Bad::from("the server encrypts without a key"))?);
        }
        if options & 2 != 0 {
            lock(&self.output).threshold = threshold;
            self.input.compressed = threshold >= 0;
        }
        Ok(())
    }

    fn encrypt(&mut self, (to, from): Locks) {
        lock(&self.output).cipher = Some(to);
        self.input.cipher = Some(from);
    }

    /// The answer to a question for a cookie.
    fn cookie(&self, packet: i32, key: &str) -> Writer {
        let cookies = self.cookies.lock().unwrap_or_else(PoisonError::into_inner);
        let answer = Writer::packet(packet).string(key);
        match cookies.get(key) {
            Some(cookie) => answer.bool(true).var(cookie.len() as i32).raw(cookie),
            None => answer.bool(false),
        }
    }

    fn keep(&self, r: &mut Reader) -> Result<(), Stop> {
        let (key, cookie) = (r.string()?, r.bytes()?);
        let mut cookies = self.cookies.lock().unwrap_or_else(PoisonError::into_inner);
        // The protocol's own limit for one, and enough of them.
        if cookie.len() <= 5120 && (cookies.len() < 256 || cookies.contains_key(&key)) {
            cookies.insert(key, cookie.to_vec());
        }
        Ok(())
    }

    fn log_in(&mut self, options: &Options) -> Result<(), Stop> {
        let (mut threshold, mut locks) = (-1, None);
        loop {
            let (id, start) = self.input.read()?;
            let mut r = Reader::new(&self.input.packet[start..]);
            match id {
                // JSON here, unlike anywhere else.
                0 => return Err(Stop::Server(Nbt::String(r.string()?))),
                1 => {
                    let (answer, agreed) = secure::agree(&mut r, &options.name, options.account.as_ref())?;
                    self.send(&answer)?;
                    if before(V26_4) {
                        self.encrypt(agreed);
                    } else {
                        locks = Some(agreed);
                    }
                }
                2 => {
                    let id = r.take(16)?.try_into().map_err(|_| Bad::from("no id"))?;
                    let name = r.string()?;
                    r.list(|r| Ok((r.string()?, r.string()?, r.option(Reader::string)?)))?;
                    if !before(V26_2) {
                        r.take(16)?; // The session.
                    }
                    if before(V26_4) {
                        self.send(&Writer::packet(3))?;
                    } else {
                        let options = r.u8()?;
                        self.apply(options, threshold, &mut locks, &Writer::packet(3))?;
                    }
                    for (i, relay) in self.relays.iter_mut().enumerate() {
                        relay.begin(id, name.clone(), Arc::clone(&self.output), self.guided && i == 0);
                    }
                    return Ok(());
                }
                3 => {
                    threshold = r.var()?;
                    // It begins at once.
                    if before(V26_4) {
                        lock(&self.output).threshold = threshold;
                        self.input.compressed = threshold >= 0;
                    }
                }
                4 => {
                    // A question from a server mod: we know none of them.
                    let question = r.var()?;
                    self.send(&Writer::packet(2).var(question).bool(false))?;
                }
                5 => self.send(&self.cookie(4, &r.string()?))?,
                6 => {
                    let options = r.u8()?;
                    self.apply(options, threshold, &mut locks, &Writer::packet(5))?;
                }
                _ => {
                    return Err(Bad::from(format!("unexpected packet {id} while logging in")).into());
                }
            }
        }
    }

    fn configure(&mut self, registries: &mut Registries) -> Result<(), Stop> {
        let mut fabric = Fabric { own: self.own, split: None };
        loop {
            let (id, start) = self.input.read()?;
            let id = version::configuration(id);
            // Frost alone says that it is still there, and answers questions for resource packs.
            if ![4, 9, 20].contains(&id) {
                self.relays.iter_mut().for_each(|r| r.pass(&self.input.packet));
            }
            let mut r = Reader::new(&self.input.packet[start..]);
            match id {
                0 => self.send(&self.cookie(1, &r.string()?))?,
                1 if self.guided => {
                    if let Some(numbers) = loaders::numbers(&mut r)? {
                        self.tell(Event::Numbers(vec![numbers]))?;
                    }
                }
                // The guest does it, after what it has to say.
                5 if self.guided => {}
                3 if self.guided => return Ok(()),
                1 => match fabric.hear(&mut r)? {
                    Heard::Nothing => {}
                    Heard::Answer(answer) => self.send(&answer)?,
                    Heard::Numbers(numbers, answer) => {
                        self.tell(Event::Numbers(numbers))?;
                        self.send(&answer)?;
                    }
                },
                2 => return Err(Stop::Server(r.nbt()?)),
                3 => {
                    self.send(&Writer::packet(3))?;
                    return Ok(());
                }
                4 => {
                    let id = r.i64()?;
                    self.send(&Writer::packet(4).i64(id))?;
                }
                5 => {
                    let id = r.take(4)?;
                    self.send(&Writer::packet(5).raw(id))?;
                }
                7 => {
                    let registry = r.string()?;
                    let entries = r.list(|r| Ok((r.string()?, r.option(Reader::nbt)?.unwrap_or(Nbt::End))))?;
                    match registry.trim_start_matches("minecraft:") {
                        "dimension_type" => registries.dimensions = entries.clone(),
                        "worldgen/biome" => registries.biomes = entries.len(),
                        _ => {}
                    }
                    self.tell(Event::Registry { id: registry, entries })?;
                }
                8 => self.tell(Event::PackOver(packs::over(&mut r)?))?,
                9 => self.tell(Event::Pack(PackOffer::read(&mut r, false)?))?,
                11 => self.keep(&mut r)?,
                12 => self.tell(event::transfer(&mut r)?)?,
                14 => {
                    let tags = event::tags(&mut r)?;
                    self.tell(Event::Tags(tags))?;
                }
                // Knowing no pack makes the server send all of its data.
                15 => self.send(&Writer::packet(7).var(0))?,
                17 => self.tell(event::links(&mut r)?)?,
                18 => self.tell(Event::DialogOver)?,
                19 => self.tell(Event::Dialog { shown: r.nbt()?, playing: false })?,
                20 => self.tell(Event::Rules(r.string()?))?,
                _ => {}
            }
        }
    }

    fn game(&mut self, options: &Options, mut registries: Registries) -> Result<std::convert::Infallible, Stop> {
        let mut spawn = Spawn::default();
        let mut batch = Instant::now();
        lock(&self.output).playing = true;
        loop {
            let (id, start) = self.input.read()?;
            let id = version::game(id);
            // The same, and how fast chunks may come. Minecraft would answer the last two before it is ready to speak.
            if ![83, 12, 46].contains(&id) {
                self.relays.iter_mut().for_each(|r| r.pass(&self.input.packet));
            }
            let mut r = Reader::new(&self.input.packet[start..]);
            if id == 67 {
                let mut chat = hold(&self.chat);
                if let Some(answer) = chat.heard(&mut Reader::new(r.data))? {
                    self.send(&answer)?;
                }
            }
            match id {
                12 => {
                    let chunks = r.var()?.max(1) as f32;
                    // As many as we can decode in half a tick.
                    let rate = (chunks * 0.025 / batch.elapsed().as_secs_f32().max(1e-6)).clamp(1.0, 64.0);
                    self.send(&Writer::packet(11).f32(rate))?;
                }
                13 => batch = Instant::now(),
                22 => self.send(&self.cookie(21, &r.string()?))?,
                123 => self.keep(&mut r)?,
                46 => {
                    let id = r.i64()?;
                    self.send(&Writer::packet(28).i64(id))?;
                }
                63 => {
                    let id = r.take(4)?;
                    self.send(&Writer::packet(45).raw(id))?;
                }
                82 => self.tell(Event::PackOver(packs::over(&mut r)?))?,
                83 => self.tell(Event::Pack(PackOffer::read(&mut r, true)?))?,
                121 => {
                    self.send(&Writer::packet(16))?;
                    lock(&self.output).playing = false;
                    self.send(&client_information(0, options.view_distance, &options.language))?;
                    self.configure(&mut registries)?;
                    lock(&self.output).playing = true;
                }
                _ => match event::read(id, &mut r, &spawn, &registries.dimensions, registries.biomes) {
                    Ok(None) => {}
                    Ok(Some(Event::Closed(Closed::ByServer(text)))) => {
                        return Err(Stop::Server(text));
                    }
                    Ok(Some(event)) => {
                        if let Event::Joined { spawn: new, .. } | Event::Respawned(new) = &event {
                            spawn = new.clone();
                        }
                        if matches!(event, Event::Joined { .. }) {
                            let mut chat = hold(&self.chat);
                            if let Some(key) = chat.begin(options.account.as_ref())? {
                                self.send(&key)?;
                            }
                        }
                        self.tell(event)?;
                    }
                    // Without these there is no world. Anything else can be missed, and servers with mods do send odd packets.
                    Err(e) if matches!(id, 47 | 51 | 74 | 85) => return Err(Bad(format!("packet {id}: {}", e.0)).into()),
                    Err(e) => {
                        if !self.skipped.contains(&id) {
                            eprintln!("skipping packets {id}: {}", e.0);
                            self.skipped.push(id);
                        }
                    }
                },
            }
        }
    }
}

#[derive(Default)]
struct Registries {
    dimensions: Vec<(String, Nbt)>,
    biomes: usize,
}

pub(crate) fn client_information(id: i32, view_distance: u8, language: &str) -> Writer {
    let packet = Writer::packet(id).string(language).u8(view_distance);
    // All chat, with colours, every part of the skin, right-handed, no text filter, listed, all particles.
    packet.var(0).bool(true).u8(0x7F).var(1).bool(false).bool(true).var(0)
}

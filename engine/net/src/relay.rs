//! Lets Minecraft's own client listen in: it gets what the server says to Frost, and only few of its answers go out.

use std::io;
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::buf::{Reader, Writer};
use crate::conn::{Input, Output, Stop, lock, send};
use crate::fabric::{SYNCED, begins_numbers};
use crate::version::{V26_2, V26_4, before, own_game};

/// Packets that may wait for a listener, in bytes. It starts later than Frost and then catches up.
const MOST: usize = 512 << 20;
/// Packets of at least this size are compressed, only because longer ones do not fit into a frame.
const COMPRESSED: i32 = 1 << 20;

/// What a listener may say to the server: commands, what is done in the windows of mods, and the packets of mods. Frost is
/// the one who plays.
const ANSWERS: [i32; 6] = [7, 17, CLICK, CLOSED, 22, 39];
const CLICK: i32 = 18;
const CLOSED: i32 = 19;

#[derive(Debug)]
pub struct Relay {
    listener: Option<TcpListener>,
    packets: Option<Sender<Vec<u8>>>,
    waiting: Arc<AtomicUsize>,
    /// Whether it compares the numbers of Fabric's mods.
    compares: bool,
}

impl Relay {
    /// Also gives the port where the listener is awaited. Only a listener with Fabric or Quilt compares numbers.
    pub fn open(compares: bool) -> io::Result<(Self, u16)> {
        // shortcut: whoever on this computer connects first is taken for the listener. A secret in the handshake would close that.
        let listener = TcpListener::bind("127.0.0.1:0")?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        Ok((Self { listener: Some(listener), packets: None, waiting: Arc::default(), compares }, port))
    }

    /// The login is over: from now on packets can be passed on. With `guides` the listener answers the server until the game
    /// begins, and without it there is no game.
    pub(crate) fn begin(&mut self, id: [u8; 16], name: String, server: Arc<Mutex<Output>>, guides: bool) {
        let Some(listener) = self.listener.take() else { return };
        let (sender, packets) = channel();
        self.packets = Some(sender);
        let (waiting, compares) = (Arc::clone(&self.waiting), self.compares);
        std::thread::spawn(move || {
            let Some(stream) = accept(&listener, &waiting) else { return };
            drop(listener);
            if let Err(e) = serve(stream, id, &name, &packets, (&waiting, compares, guides), Arc::clone(&server)) {
                eprintln!("the listener has gone: {e}");
                if guides {
                    let _ = lock(&server).stream.shutdown(Shutdown::Both);
                }
            }
        });
    }

    pub(crate) fn pass(&mut self, packet: &[u8]) {
        let Some(packets) = &self.packets else { return };
        let waiting = self.waiting.fetch_add(packet.len(), Ordering::Relaxed);
        if waiting > MOST || packets.send(packet.to_vec()).is_err() {
            self.packets = None;
        }
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        // For a listener that has not come yet.
        self.waiting.store(usize::MAX, Ordering::Relaxed);
    }
}

fn accept(listener: &TcpListener, waiting: &AtomicUsize) -> Option<TcpStream> {
    while waiting.load(Ordering::Relaxed) <= MOST {
        match listener.accept() {
            Ok((stream, _)) => return Some(stream),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(50)),
            Err(_) => return None,
        }
    }
    None
}

fn serve(
    stream: TcpStream,
    id: [u8; 16],
    name: &str,
    packets: &Receiver<Vec<u8>>,
    (waiting, can_compare, guides): (&AtomicUsize, bool, bool),
    server: Arc<Mutex<Output>>,
) -> io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(Duration::from_secs(30)))?;
    let output = Mutex::new(Output::new(stream.try_clone()?));
    let mut input = Input::new(stream.try_clone()?);
    let bad = |_: Stop| io::Error::from(io::ErrorKind::InvalidData);
    // Its handshake and its name, which Frost knows already.
    input.read().map_err(bad)?;
    input.read().map_err(bad)?;
    send(&output, &Writer::packet(3).var(COMPRESSED))?;
    let known = Writer::packet(2).raw(&id).string(name).var(0);
    // No session.
    let known = if before(V26_2) { known } else { known.raw(&[0; 16]) };
    if before(V26_4) {
        lock(&output).threshold = COMPRESSED;
        input.compressed = true;
        send(&output, &known)?;
        input.read().map_err(bad)?;
    } else {
        // The compression begins.
        send(&output, &known.u8(2))?;
        input.read().map_err(bad)?;
        input.compressed = true;
        lock(&output).threshold = COMPRESSED;
    }
    // It says nothing for long while it loads.
    stream.set_read_timeout(None)?;
    let (agreed, agreements) = channel();
    // The server has said everything before the game.
    let over = Arc::new(AtomicBool::new(!guides));
    let is_over = Arc::clone(&over);
    std::thread::spawn(move || {
        let _ = answers(&mut input, &server, &agreed, &is_over);
    });
    let mut result = Ok(());
    let mut playing = false;
    let mut compares = false;
    while let Ok(packet) = packets.recv() {
        waiting.fetch_sub(packet.len(), Ordering::Relaxed);
        // The end of the configuration, and the beginning of another one.
        let turns = packet.first() == Some(&if playing { own_game(121) as u8 } else { 3 });
        compares |= can_compare && !playing && begins_numbers(&packet);
        // Fabric compares the numbers in its own time, and can only answer before the end of the configuration.
        if turns && std::mem::take(&mut compares) && agreements.recv_timeout(Duration::from_secs(20)).is_err() {
            eprintln!("the listener has not compared the numbers of the mods");
        }
        if turns {
            over.store(true, Ordering::Relaxed);
        }
        result = send(&output, &Writer(packet));
        if result.is_err() {
            break;
        }
        // It cannot read what follows before it has agreed. A server waits for that, but it has waited for Frost.
        if turns {
            playing = !playing;
            if agreements.recv().is_err() {
                break;
            }
        }
    }
    // Ends the reading thread too.
    let _ = stream.shutdown(Shutdown::Both);
    result
}

/// Passes on what a listener may say.
fn answers(input: &mut Input, server: &Mutex<Output>, agreed: &Sender<()>, is_over: &AtomicBool) -> Result<(), Stop> {
    let mut playing = false;
    // A listener that guides is the one who ends the talk before the game.
    let mut guides = !is_over.load(Ordering::Relaxed);
    loop {
        let (id, start) = input.read()?;
        match (playing, id) {
            (false, 3) | (true, 16) => {
                if std::mem::take(&mut guides) {
                    send(server, &Writer::packet(3))?;
                }
                playing = !playing;
                let _ = agreed.send(());
            }
            // What it says after the end would come too late for a server that has got the end from it.
            (false, 2 | 5) if guides && !is_over.load(Ordering::Relaxed) => {
                if id == 5 || Reader::new(&input.packet[start..]).string()? != "minecraft:brand" {
                    send(server, &Writer(input.packet.clone()))?;
                }
            }
            (false, 2) if Reader::new(&input.packet[start..]).string()? == SYNCED => drop(agreed.send(())),
            (true, id) if ANSWERS.contains(&id) => {
                // Frost has already said what client this is.
                let brand = id == 22 && Reader::new(&input.packet[start..]).string()? == "minecraft:brand";
                if id == CLICK {
                    // As if it knew an old state: then the server says everything anew, and Frost hears it too.
                    let mut r = Reader::new(&input.packet[start..]);
                    let container = r.var()?;
                    r.var()?;
                    send(server, &Writer::packet(CLICK).var(container).var(-1).raw(r.data))?;
                } else if !brand {
                    send(server, &Writer(input.packet.clone()))?;
                }
                if id == CLOSED {
                    send(server, &crate::send::ask_for_inventory())?;
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair() -> (TcpStream, TcpStream) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let one = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        (one, listener.accept().unwrap().0)
    }

    #[test]
    fn a_listener_that_comes_late_hears_everything_and_may_say_little() {
        let (to_server, server) = pair();
        let (mut relay, port) = Relay::open(true).unwrap();
        relay.begin([7; 16], "Frost".into(), Arc::new(Mutex::new(Output::new(to_server))), false);
        let long: Vec<u8> =
            std::iter::once(9).chain((0..3 << 20).map(|i: u32| (i.wrapping_mul(2_654_435_761) >> 24) as u8)).collect();
        relay.pass(&[8, 1, 2]);
        relay.pass(&Writer::packet(1).string("fabric:registry/sync").0);
        relay.pass(&[3]);
        relay.pass(&long);

        let stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let out = Mutex::new(Output::new(stream.try_clone().unwrap()));
        let mut heard = Input::new(stream);
        send(&out, &Writer::packet(0)).unwrap();
        send(&out, &Writer::packet(0)).unwrap();
        assert_eq!(heard.read().unwrap().0, 3);
        assert_eq!(heard.read().unwrap().0, 2);
        send(&out, &Writer::packet(3)).unwrap();
        (heard.compressed, lock(&out).threshold) = (true, COMPRESSED);
        heard.read().unwrap();
        assert_eq!(heard.packet, [8, 1, 2]);
        heard.read().unwrap();
        assert!(begins_numbers(&heard.packet));
        // The configuration ends only when it has compared.
        lock(&out).stream.set_read_timeout(Some(Duration::from_millis(100))).unwrap();
        assert!(lock(&out).stream.peek(&mut [0]).is_err());
        lock(&out).stream.set_read_timeout(None).unwrap();
        send(&out, &Writer::packet(2).string(SYNCED)).unwrap();
        heard.read().unwrap();
        assert_eq!(heard.packet, [3]);

        // Not before it plays, not where it walks, not its name.
        let mod_packet = Writer::packet(22).string("a:b").u8(5);
        send(&out, &mod_packet).unwrap();
        // The world comes when it is ready for that.
        send(&out, &Writer::packet(3)).unwrap();
        heard.read().unwrap();
        assert!(heard.packet == long);
        for packet in [&Writer::packet(29), &Writer::packet(22).string("minecraft:brand"), &mod_packet] {
            send(&out, packet).unwrap();
        }
        send(&out, &Writer::packet(7).string("home")).unwrap();
        send(&out, &Writer::packet(CLICK).var(3).var(200).i16(5)).unwrap();
        send(&out, &Writer::packet(CLOSED).var(3)).unwrap();
        let mut said = Input::new(server);
        said.read().unwrap();
        assert_eq!(said.packet, mod_packet.0);
        said.read().unwrap();
        assert_eq!(said.packet, Writer::packet(7).string("home").0);
        let window =
            [Writer::packet(CLICK).var(3).var(-1).i16(5), Writer::packet(CLOSED).var(3), crate::send::ask_for_inventory()];
        for expected in window {
            said.read().unwrap();
            assert_eq!(said.packet, expected.0);
        }

        // The end of the connection to the server is the end here.
        drop(relay);
        assert!(heard.read().is_err());
    }

    #[test]
    fn a_guide_answers_until_the_game_begins() {
        let (to_server, server) = pair();
        let (mut relay, port) = Relay::open(false).unwrap();
        relay.begin([7; 16], "Frost".into(), Arc::new(Mutex::new(Output::new(to_server))), true);
        let stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let out = Mutex::new(Output::new(stream.try_clone().unwrap()));
        let mut heard = Input::new(stream);
        for packet in [&Writer::packet(0), &Writer::packet(0), &Writer::packet(3)] {
            send(&out, packet).unwrap();
        }
        lock(&out).threshold = COMPRESSED;
        heard.read().unwrap();
        heard.read().unwrap();
        heard.compressed = true;

        let answer = Writer::packet(2).string("a:b").u8(5);
        let pong = Writer::packet(5).raw(&[0; 4]);
        for packet in [&Writer::packet(2).string("minecraft:brand"), &answer, &pong] {
            send(&out, packet).unwrap();
        }
        let mut said = Input::new(server);
        for expected in [&answer, &pong] {
            said.read().unwrap();
            assert_eq!(said.packet, expected.0);
        }
        // The server has said everything, so only the end is answered.
        relay.pass(&[3]);
        heard.read().unwrap();
        send(&out, &answer).unwrap();
        send(&out, &Writer::packet(3)).unwrap();
        said.read().unwrap();
        assert_eq!(said.packet, [3]);
        // Then it is a listener like others.
        send(&out, &Writer::packet(22).string("a:b")).unwrap();
        said.read().unwrap();
        assert_eq!(said.packet, Writer::packet(22).string("a:b").0);
        // Without it the stay ends.
        lock(&out).stream.shutdown(Shutdown::Both).unwrap();
        for _ in 0..200 {
            relay.pass(&[1, 2]);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(said.read().is_err());
    }
}

//! Resource packs of servers: asking the player, getting them, and telling the server how it went.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use frost_assets::Pack;
use frost_net::{Event, PackNews, PackOffer};
use sha1::{Digest, Sha1};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

use crate::game::Game;
use crate::menu::{Menu, Page};

const FOLDER: &str = "server-packs";
/// Minecraft takes no larger ones.
const MOST: u64 = 250 << 20;
/// Packs that are kept for the next visit.
const KEPT: usize = 10;

type Failure = (PackNews, String);

enum State {
    Asking,
    Getting(Receiver<Result<PathBuf, Failure>>, Arc<AtomicU64>),
    /// It is here, and the server does not know yet whether it can be used.
    Ready(PathBuf),
    Worn(PathBuf),
}

/// The packs of the server where the player is. Later ones lie above earlier ones.
#[derive(Default)]
pub struct Sent(Vec<(PackOffer, State)>);

impl Sent {
    /// Takes in what is new, and does the next step for each pack.
    pub fn hear(&mut self, game: Option<&mut Game>, menu: &mut Menu, address: &str, folder: &Path) {
        menu.note = None;
        let Some(game) = game else { return self.0.clear() };
        for event in std::mem::take(&mut game.packs) {
            match event {
                Event::PackOver(id) => self.0.retain(|(o, _)| id.is_some_and(|id| id != o.id)),
                Event::Pack(offer) => {
                    self.0.retain(|(o, _)| o.id != offer.id);
                    if source(&offer.url).is_some() {
                        self.0.push((offer, State::Asking));
                    } else {
                        game.send(&offer.answer(PackNews::BadAddress));
                    }
                }
                _ => {}
            }
        }
        let allowed = menu.allows_packs(address);
        self.0.retain_mut(|(offer, state)| {
            let next = match state {
                State::Asking => match allowed {
                    Some(true) => {
                        game.send(&offer.answer(PackNews::Accepted));
                        let (sender, answer) = channel();
                        let progress = Arc::new(AtomicU64::new(0));
                        let (folder, wanted, read) = (folder.join(FOLDER), offer.clone(), Arc::clone(&progress));
                        std::thread::spawn(move || drop(sender.send(get(&folder, &wanted, &read))));
                        State::Getting(answer, progress)
                    }
                    Some(false) => {
                        game.send(&offer.answer(PackNews::Declined));
                        return false;
                    }
                    None => {
                        if !menu.asks() {
                            menu.show_above(Page::ServerPacks {
                                address: address.to_owned(),
                                source: source(&offer.url).unwrap_or_default().to_owned(),
                                forced: offer.forced,
                                prompt: offer.prompt.as_ref().map_or_else(Vec::new, |p| game.words.spans(p)),
                            });
                        }
                        return true;
                    }
                },
                State::Getting(answer, progress) => {
                    let failure = match answer.try_recv() {
                        Ok(Ok(file)) => {
                            game.send(&offer.answer(PackNews::Downloaded));
                            *state = State::Ready(file);
                            return true;
                        }
                        Err(TryRecvError::Empty) => {
                            let read = progress.load(Ordering::Relaxed) as f32 / (1 << 20) as f32;
                            menu.note = Some(format!("Getting the server's resource pack: {read:.1} MB"));
                            return true;
                        }
                        Ok(Err(failure)) => failure,
                        Err(TryRecvError::Disconnected) => (PackNews::NoDownload, "it has stopped".into()),
                    };
                    game.send(&offer.answer(failure.0));
                    let line = format!("The server's resource pack is not used: {}", failure.1);
                    game.chat.add(game.ticks, crate::text::colored(line, [255, 170, 0]));
                    return false;
                }
                _ => return true,
            };
            *state = next;
            true
        });
    }

    /// Those that are here, once no other one is on its way: loading everything takes a second.
    pub fn files(&self) -> Vec<PathBuf> {
        let waiting = self.0.iter().any(|(_, s)| matches!(s, State::Getting(..)));
        let file = |(_, state): &(_, State)| match state {
            State::Ready(file) if !waiting => Some(file.clone()),
            State::Worn(file) => Some(file.clone()),
            _ => None,
        };
        self.0.iter().filter_map(file).collect()
    }

    /// Says to the server that the packs of [`Self::files`] are in use now, or that they cannot be.
    pub fn worn(&mut self, game: Option<&Game>, good: bool) {
        let (Some(game), false) = (game, self.0.iter().any(|(_, s)| matches!(s, State::Getting(..)))) else { return };
        self.0.retain_mut(|(offer, state)| {
            let State::Ready(file) = state else { return true };
            game.send(&offer.answer(if good { PackNews::Loaded } else { PackNews::Unusable }));
            *state = State::Worn(std::mem::take(file));
            good
        });
    }
}

/// The computer that a pack comes from. `None` for addresses that are not for the web.
fn source(url: &str) -> Option<&str> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let host = rest.split(['/', '?', '#']).next()?;
    let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
    (!host.is_empty()).then_some(host)
}

fn text(hash: Sha1) -> String {
    hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn hash_of(file: &Path) -> std::io::Result<String> {
    let mut hash = Sha1::new();
    let (mut file, mut piece) = (File::open(file)?, vec![0; 1 << 16]);
    loop {
        match file.read(&mut piece)? {
            0 => return Ok(text(hash)),
            read => hash.update(&piece[..read]),
        }
    }
}

/// Finds the pack among those from earlier, or downloads it.
fn get(folder: &Path, offer: &PackOffer, progress: &AtomicU64) -> Result<PathBuf, Failure> {
    let lost = |e: String| (PackNews::NoDownload, e);
    let wanted = offer.hash.to_ascii_lowercase();
    // It becomes part of a path, so it must be nothing else.
    let wanted = Some(wanted).filter(|h| h.len() == 40 && h.bytes().all(|c| c.is_ascii_hexdigit()));
    let known = wanted.as_ref().map(|h| folder.join(format!("{h}.zip")));
    if let Some(file) = known.filter(|f| hash_of(f).ok() == wanted) {
        // It counts as new again when old ones are removed.
        let _ = File::options().append(true).open(&file).and_then(|f| f.set_modified(std::time::SystemTime::now()));
        return Ok(file);
    }
    fs::create_dir_all(folder).map_err(|e| lost(e.to_string()))?;
    let part = folder.join(format!("{}.part", offer.id.map(|b| format!("{b:02x}")).concat()));
    let done = download(&offer.url, &part, progress).map_err(lost).and_then(|made| {
        if wanted.is_some_and(|w| w != made) {
            return Err(lost("it is not the file that the server means".into()));
        }
        Pack::default().put_on(&part).map_err(|_| (PackNews::Unusable, "it is not a resource pack".to_owned()))?;
        let file = folder.join(format!("{made}.zip"));
        fs::rename(&part, &file).map_err(|e| lost(e.to_string()))?;
        Ok(file)
    });
    if done.is_err() {
        let _ = fs::remove_file(&part);
    }
    tidy(folder, "zip", KEPT);
    done
}

/// Returns the hash of what came.
/// For downloads that take at most so many seconds.
pub fn agent(seconds: u64) -> ureq::Agent {
    let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_global(Some(Duration::from_secs(seconds)))
        .build()
        .new_agent()
}

fn download(url: &str, to: &Path, progress: &AtomicU64) -> Result<String, String> {
    let answer = agent(900).get(url).call().map_err(|e| e.to_string())?;
    let mut body = answer.into_body().into_with_config().limit(MOST).reader();
    let mut file = File::create(to).map_err(|e| e.to_string())?;
    let (mut hash, mut piece) = (Sha1::new(), vec![0; 1 << 16]);
    loop {
        let read = body.read(&mut piece).map_err(|e| e.to_string())?;
        if read == 0 {
            return Ok(text(hash));
        }
        hash.update(&piece[..read]);
        file.write_all(&piece[..read]).map_err(|e| e.to_string())?;
        progress.fetch_add(read as u64, Ordering::Relaxed);
    }
}

/// Removes downloads that were not used for long. They can be downloaded again.
pub fn tidy(folder: &Path, ending: &str, kept: usize) {
    let files = fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path());
    let mut files: Vec<_> = files.filter(|p| p.extension().is_some_and(|e| e == ending)).collect();
    files.sort_by_key(|p| std::cmp::Reverse(p.metadata().and_then(|m| m.modified()).ok()));
    files.iter().skip(kept).for_each(|p| drop(fs::remove_file(p)));
}

#[cfg(test)]
pub mod tests {
    use std::io::{BufRead, BufReader, Cursor};
    use std::net::TcpListener;

    use super::*;

    /// Answers `times` requests with these bytes.
    pub fn serve(bytes: Vec<u8>, times: usize) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/pack.zip", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming().take(times) {
                let mut stream = stream.unwrap();
                let lines = BufReader::new(stream.try_clone().unwrap()).lines();
                lines.map_while(Result::ok).take_while(|l| !l.is_empty()).for_each(drop);
                let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", bytes.len());
                stream.write_all(head.as_bytes()).unwrap();
                stream.write_all(&bytes).unwrap();
            }
        });
        url
    }

    fn offer(url: String, hash: &str) -> PackOffer {
        // As it comes from a server.
        let mut bytes = vec![7; 16];
        for text in [url.as_str(), hash] {
            bytes.push(text.len() as u8);
            bytes.extend(text.as_bytes());
        }
        bytes.extend([0, 0]);
        PackOffer::read(&mut frost_net::Reader::new(&bytes), true).unwrap()
    }

    #[test]
    fn a_pack_is_checked_and_kept() {
        let folder = std::env::temp_dir().join(format!("frost-server-packs-{}", std::process::id()));
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file("pack.mcmeta", zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(br#"{"pack": {"pack_format": 1, "description": ""}}"#).unwrap();
        let bytes = zip.finish().unwrap().into_inner();
        let hash = text(Sha1::new_with_prefix(&bytes));
        let get = |offer: &PackOffer| get(&folder, offer, &AtomicU64::new(0));

        let url = serve(bytes, 2);
        assert_eq!(get(&offer(url.clone(), &"0".repeat(40))).unwrap_err().0, PackNews::NoDownload, "another file");
        let file = get(&offer(url.clone(), &hash.to_uppercase())).unwrap();
        assert_eq!(file, folder.join(format!("{hash}.zip")));
        // The server does not answer a third time.
        assert_eq!(get(&offer(url, &hash)).unwrap(), file);
        assert_eq!(get(&offer(serve(b"no zip".to_vec(), 1), "")).unwrap_err().0, PackNews::Unusable);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1, "nothing half done is left");
        fs::remove_dir_all(&folder).unwrap();
    }

    /// Needs the internet.
    #[test]
    #[ignore = "asks a public server"]
    fn a_download_can_be_encrypted() {
        let file = std::env::temp_dir().join(format!("frost-download-{}", std::process::id()));
        let made = download("https://index.crates.io/config.json", &file, &AtomicU64::new(0)).unwrap();
        assert_eq!(hash_of(&file).unwrap(), made);
        assert!(fs::read_to_string(&file).unwrap().contains("crates.io"));
        fs::remove_file(&file).unwrap();
    }

    #[test]
    fn packs_come_from_the_web_only() {
        assert_eq!(source("https://user@example.org:8080/a?b"), Some("example.org:8080"));
        for bad in ["file:///C:/secret.zip", "level://world/resources.zip", "https:///a", ""] {
            assert_eq!(source(bad), None);
        }
    }
}

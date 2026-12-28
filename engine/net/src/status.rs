//! What a server says about itself before anyone joins: its text, its players and how far away it is.

use std::io::{self, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

use crate::buf::{Reader, Writer};
use crate::version::version;

/// The answer is JSON with a picture in it.
const MAX_ANSWER: usize = 1 << 18;

#[derive(Debug)]
pub struct Status {
    /// `description`, `players`, `version` and `favicon`.
    pub json: String,
    pub ping: Duration,
}

fn send(stream: &mut TcpStream, packet: &Writer) -> io::Result<()> {
    stream.write_all(&Writer::packet(packet.0.len() as i32).raw(&packet.0).0)
}

fn receive(stream: &mut TcpStream) -> io::Result<Vec<u8>> {
    let mut length = 0;
    for i in 0..3 {
        let mut byte = [0];
        stream.read_exact(&mut byte)?;
        length |= usize::from(byte[0] & 0x7F) << (7 * i);
        if byte[0] & 0x80 == 0 {
            break;
        }
    }
    if length > MAX_ANSWER {
        return Err(io::Error::other("the answer is too long"));
    }
    let mut packet = vec![0; length];
    stream.read_exact(&mut packet)?;
    Ok(packet)
}

/// Waits for the server, so call it on a thread of its own.
pub fn status(host: &str, port: u16) -> io::Result<Status> {
    let limit = Duration::from_secs(5);
    let address = (host, port).to_socket_addrs()?.next().ok_or(io::ErrorKind::AddrNotAvailable)?;
    let mut stream = TcpStream::connect_timeout(&address, limit)?;
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(limit))?;
    stream.set_write_timeout(Some(limit))?;
    send(&mut stream, &Writer::packet(0).var(version().protocol).string(host).raw(&port.to_be_bytes()).var(1))?;
    send(&mut stream, &Writer::packet(0))?;
    let bad = |_| io::Error::other("not an answer of a Minecraft server");
    let packet = receive(&mut stream)?;
    let mut reader = Reader::new(&packet);
    reader.var().map_err(bad)?;
    let json = reader.string().map_err(bad)?;
    let start = Instant::now();
    send(&mut stream, &Writer::packet(1).i64(0))?;
    receive(&mut stream)?;
    Ok(Status { json, ping: start.elapsed() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_a_server_and_measures_the_way() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let hello = receive(&mut stream).unwrap();
            assert_eq!(receive(&mut stream).unwrap(), [0]);
            send(&mut stream, &Writer::packet(0).string("{}")).unwrap();
            let ping = receive(&mut stream).unwrap();
            stream.write_all(&[9]).unwrap();
            stream.write_all(&ping).unwrap();
            hello
        });
        let status = status("127.0.0.1", port).unwrap();
        assert_eq!(status.json, "{}");
        assert_eq!(server.join().unwrap().last(), Some(&1));
    }
}

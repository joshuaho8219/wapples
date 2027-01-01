//! Just enough HTTP to talk to a server on this very computer.
//!
//! The language model's server answers in pieces of whatever size, for as long as the model takes. Nothing
//! here ever goes out on a network.

use std::io::{Error, ErrorKind, Read, Result, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Takes an answer apart as it arrives.
#[derive(Default)]
struct Reader {
    held: Vec<u8>,
    status: u16,
    begun: bool,
    /// The body comes in pieces that say how long they are, or is this long, or goes on until the end.
    pieces: bool,
    left: Option<u64>,
    /// The rest of a piece that is being read.
    piece: u64,
    /// After a piece there is an empty line.
    gap: bool,
    done: bool,
}

/// No server here has more to say about itself than that.
const LONGEST_HEAD: usize = 64 * 1024;

impl Reader {
    /// Take in what has arrived, and pass on what belongs to the body.
    fn take(&mut self, bytes: &[u8], to: &mut dyn FnMut(&[u8])) -> Result<()> {
        if self.done {
            return Ok(());
        }
        let bad = |what: &str| Error::new(ErrorKind::InvalidData, what.to_string());
        self.held.extend_from_slice(bytes);
        if !self.begun {
            let Some(end) = self.held.windows(4).position(|w| w == b"\r\n\r\n") else {
                return if self.held.len() > LONGEST_HEAD { Err(bad("no end to the head")) } else { Ok(()) };
            };
            let head = String::from_utf8_lossy(&self.held[..end]).to_string();
            self.held.drain(..end + 4);
            let mut lines = head.split("\r\n");
            self.status = lines.next().and_then(|l| l.split(' ').nth(1)).and_then(|s| s.parse().ok()).ok_or_else(|| bad("no status"))?;
            for (k, v) in lines.filter_map(|l| l.split_once(':')).map(|(k, v)| (k.to_lowercase(), v.trim())) {
                match k.as_str() {
                    "transfer-encoding" => self.pieces = v.to_lowercase().contains("chunked"),
                    "content-length" => self.left = v.parse().ok(),
                    _ => {}
                }
            }
            self.begun = true;
        }
        if !self.pieces {
            let n = self.left.map_or(self.held.len() as u64, |l| l.min(self.held.len() as u64)) as usize;
            if n > 0 {
                to(&self.held[..n]);
            }
            self.held.clear();
            self.left = self.left.map(|l| l - n as u64);
            self.done = self.left == Some(0);
            return Ok(());
        }
        loop {
            if self.piece > 0 {
                let n = self.piece.min(self.held.len() as u64) as usize;
                if n == 0 {
                    return Ok(());
                }
                to(&self.held[..n]);
                self.held.drain(..n);
                self.piece -= n as u64;
                self.gap = self.piece == 0;
                continue;
            }
            let Some(end) = self.held.windows(2).position(|w| w == b"\r\n") else { return Ok(()) };
            let line = String::from_utf8_lossy(&self.held[..end]).to_string();
            self.held.drain(..end + 2);
            if std::mem::take(&mut self.gap) {
                continue;
            }
            self.piece = u64::from_str_radix(line.split(';').next().unwrap_or("").trim(), 16).map_err(|_| bad("no size"))?;
            if self.piece == 0 {
                self.done = true;
                return Ok(());
            }
        }
    }
}

/// Ask the server at this port, and pass its answer on as it arrives. Returns the status, or an error if
/// `stop` was set in the meantime. Hanging up is how the server learns that nobody wants the rest.
pub fn ask(port: u16, key: &str, path: &str, body: Option<&str>, stop: &AtomicBool, to: &mut dyn FnMut(&[u8])) -> Result<u16> {
    talk(port, key, path, body.map(|b| ("application/json", b.as_bytes())), stop, to)
}

/// The same with something else than JSON.
pub fn send(port: u16, key: &str, path: &str, kind: &str, body: &[u8], stop: &AtomicBool, to: &mut dyn FnMut(&[u8])) -> Result<u16> {
    talk(port, key, path, Some((kind, body)), stop, to)
}

/// What a form with a file in it looks like on the way: its kind, and the form itself.
pub fn form(fields: &[(&str, &str)], file: (&str, &str, &[u8])) -> (String, Vec<u8>) {
    const EDGE: &str = "----------wapples-7d1c4b0e9a";
    let mut out = vec![];
    for (k, v) in fields {
        out.extend_from_slice(format!("--{EDGE}\r\nContent-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}\r\n").as_bytes());
    }
    let (k, name, data) = file;
    let head = format!("--{EDGE}\r\nContent-Disposition: form-data; name=\"{k}\"; filename=\"{name}\"\r\nContent-Type: audio/wav\r\n\r\n");
    out.extend_from_slice(head.as_bytes());
    out.extend_from_slice(data);
    out.extend_from_slice(format!("\r\n--{EDGE}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={EDGE}"), out)
}

fn talk(port: u16, key: &str, path: &str, body: Option<(&str, &[u8])>, stop: &AtomicBool, to: &mut dyn FnMut(&[u8])) -> Result<u16> {
    let at = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut s = TcpStream::connect_timeout(&at, Duration::from_secs(3))?;
    s.set_nodelay(true)?;
    let (method, kind, body) = if let Some((k, b)) = body { ("POST", k, b) } else { ("GET", "application/json", &[][..]) };
    let head = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {key}\r\nContent-Type: {kind}\r\n\
Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    s.write_all(head.as_bytes())?;
    s.write_all(body)?;
    // After a time limit, Windows makes no promises about a connection any more. So nobody waits in it, and it is
    // looked at again and again: soon after there was something, and less often the longer there is nothing.
    s.set_nonblocking(true)?;
    let (mut r, mut buf, mut last) = (Reader::default(), [0u8; 8192], Instant::now());
    while !r.done {
        if stop.load(Ordering::Relaxed) {
            return Err(Error::new(ErrorKind::Interrupted, "nobody wants to know any more"));
        }
        match s.read(&mut buf) {
            // A body that did not say how long it is ends like this.
            Ok(0) if r.begun && !r.pieces && r.left.is_none() => break,
            Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
            Ok(n) => {
                last = Instant::now();
                r.take(&buf[..n], to)?;
            }
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => {
                // Reading a long text can take a slow computer minutes before there is a word.
                if last.elapsed() > Duration::from_secs(300) {
                    return Err(ErrorKind::TimedOut.into());
                }
                std::thread::sleep((last.elapsed() / 8).clamp(Duration::from_millis(2), Duration::from_millis(25)));
            }
            Err(e) => return Err(e),
        }
    }
    Ok(r.status)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn read(raw: &[u8], size: usize) -> (u16, String, bool) {
        let (mut r, mut all) = (Reader::default(), vec![]);
        for c in raw.chunks(size) {
            r.take(c, &mut |b| all.extend_from_slice(b)).unwrap();
        }
        (r.status, String::from_utf8(all).unwrap(), r.done)
    }

    #[test]
    fn bodies_of_every_kind_in_any_pieces() {
        let pieces = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nHallo\r\n8;x=y\r\n, Wörld\r\n0\r\n\r\n".as_bytes();
        let whole = b"HTTP/1.1 404 Not Found\r\nContent-Length: 5\r\nX: y\r\n\r\nsorry";
        let open = b"HTTP/1.0 200 OK\r\n\r\nuntil the end";
        for size in [1, 2, 3, 5, 11, 400] {
            assert_eq!(read(pieces, size), (200, "Hallo, Wörld".into(), true));
            assert_eq!(read(whole, size), (404, "sorry".into(), true));
            assert_eq!(read(open, size), (200, "until the end".into(), false));
        }
    }

    #[test]
    fn nonsense_is_an_error() {
        let mut r = Reader::default();
        assert!(r.take(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\n", &mut |_| {}).is_err());
        assert!(Reader::default().take(b"hello there\r\n\r\n", &mut |_| {}).is_err());
    }

    #[test]
    fn a_question_is_answered_and_can_be_taken_back() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut c, _) = l.accept().unwrap();
            let mut got = vec![0u8; 4096];
            let n = c.read(&mut got).unwrap();
            c.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok").unwrap();
            let asked = String::from_utf8_lossy(&got[..n]).to_string();
            // The second one is never answered to the end.
            let (mut c, _) = l.accept().unwrap();
            let _ = c.read(&mut got);
            c.write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n1\r\na\r\n").unwrap();
            // Until the other side hangs up.
            c.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
            let _ = c.read(&mut got);
            asked
        });
        let (stop, mut all) = (AtomicBool::new(false), vec![]);
        assert_eq!(ask(port, "k1", "/v1/x", Some("{}"), &stop, &mut |b| all.extend_from_slice(b)).unwrap(), 200);
        assert_eq!(all, b"ok");
        let t = Instant::now();
        let r = ask(port, "k1", "/v1/x", Some("{}"), &stop, &mut |_| stop.store(true, Ordering::Relaxed));
        assert!(r.is_err() && t.elapsed() < Duration::from_secs(10), "{r:?}");
        let asked = server.join().unwrap();
        assert!(asked.starts_with("POST /v1/x HTTP/1.1\r\n") && asked.contains("Authorization: Bearer k1\r\n"), "{asked}");
    }
}

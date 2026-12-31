//! As much of HTTP as LocalSend needs. Each connection carries one request.

use std::io::{self, BufRead, BufReader, Error, ErrorKind, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::time::{Duration, Instant};

use rustls::{ClientConnection, ServerConnection, StreamOwned};

/// Of the first line and all headers.
const MAX_HEAD: u64 = 16 * 1024;

pub enum Wire {
    Plain(TcpStream),
    Client(Box<StreamOwned<ClientConnection, TcpStream>>),
    Server(Box<StreamOwned<ServerConnection, TcpStream>>),
}

impl Wire {
    pub fn socket(&self) -> &TcpStream {
        match self {
            Self::Plain(socket) => socket,
            Self::Client(stream) => &stream.sock,
            Self::Server(stream) => &stream.sock,
        }
    }

    /// Say goodbye, and wait a little until the other side has read everything. Without that, what it still sends
    /// would take our answer away from it.
    pub fn close(mut self) {
        match &mut self {
            Self::Plain(_) => {}
            Self::Client(stream) => stream.conn.send_close_notify(),
            Self::Server(stream) => stream.conn.send_close_notify(),
        }
        let _ = self.flush();
        let mut socket = self.socket();
        let _ = socket.shutdown(Shutdown::Write);
        let _ = socket.set_read_timeout(Some(Duration::from_millis(500)));
        let (end, mut rest) = (Instant::now() + Duration::from_secs(2), [0; 16 * 1024]);
        while Instant::now() < end && socket.read(&mut rest).is_ok_and(|read| read > 0) {}
    }
}

impl Read for Wire {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Plain(socket) => socket.read(buffer),
            Self::Client(stream) => stream.read(buffer),
            Self::Server(stream) => stream.read(buffer),
        }
    }
}

impl Write for Wire {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        match self {
            Self::Plain(socket) => socket.write(bytes),
            Self::Client(stream) => stream.write(bytes),
            Self::Server(stream) => stream.write(bytes),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Plain(socket) => socket.flush(),
            Self::Client(stream) => stream.flush(),
            Self::Server(stream) => stream.flush(),
        }
    }
}

/// The first line of a request or an answer, and what matters of the rest.
#[derive(Debug)]
pub struct Head {
    pub first: String,
    length: Option<u64>,
    is_chunked: bool,
    /// The other side waits until it hears that its body is wanted.
    waits: bool,
}

pub fn read_head(from: &mut impl BufRead) -> io::Result<Head> {
    let invalid = || Error::from(ErrorKind::InvalidData);
    let mut from = from.take(MAX_HEAD);
    let mut line = || {
        let mut line = Vec::new();
        from.read_until(b'\n', &mut line)?;
        if line.pop() != Some(b'\n') {
            return Err(Error::from(ErrorKind::UnexpectedEof));
        }
        line.pop_if(|last| *last == b'\r');
        String::from_utf8(line).map_err(|_| invalid())
    };
    let mut head = Head { first: line()?, length: None, is_chunked: false, waits: false };
    loop {
        let line = line()?;
        if line.is_empty() {
            return Ok(head);
        }
        let (name, value) = line.split_once(':').ok_or_else(invalid)?;
        let value = value.trim();
        match name.to_ascii_lowercase().as_str() {
            "content-length" => {
                // Two lengths, or a sign, may mean something else to others.
                let is_number = !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit());
                if head.length.is_some() || !is_number {
                    return Err(invalid());
                }
                head.length = Some(value.parse().map_err(|_| invalid())?);
            }
            "transfer-encoding" if value.eq_ignore_ascii_case("chunked") => head.is_chunked = true,
            "transfer-encoding" => return Err(invalid()),
            "expect" => head.waits = value.eq_ignore_ascii_case("100-continue"),
            _ => {}
        }
    }
}

/// What comes after the head.
pub struct Body<'a> {
    from: &'a mut BufReader<Wire>,
    /// How much is left of all, or of this part.
    left: u64,
    is_chunked: bool,
    /// Whether a part was read before this one, which ends with a line of its own.
    has_part: bool,
}

impl<'a> Body<'a> {
    /// An answer without a length is as long as the connection, which nobody here needs to know.
    pub fn of(head: &Head, from: &'a mut BufReader<Wire>) -> io::Result<Self> {
        if head.waits {
            from.get_mut().write_all(b"HTTP/1.1 100 Continue\r\n\r\n")?;
            from.get_mut().flush()?;
        }
        let left = if head.is_chunked { 0 } else { head.length.unwrap_or(0) };
        Ok(Self { from, left, is_chunked: head.is_chunked, has_part: false })
    }

    fn next_part(&mut self) -> io::Result<()> {
        let invalid = || Error::from(ErrorKind::InvalidData);
        let mut line = || {
            let mut line = Vec::new();
            (&mut *self.from).take(MAX_HEAD).read_until(b'\n', &mut line)?;
            if line.pop() != Some(b'\n') {
                return Err(Error::from(ErrorKind::UnexpectedEof));
            }
            String::from_utf8(line).map_err(|_| invalid())
        };
        if self.has_part && !line()?.trim().is_empty() {
            return Err(invalid());
        }
        let size = line()?;
        let size = size.split(';').next().unwrap_or_default().trim();
        if size.is_empty() || !size.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(invalid());
        }
        self.left = u64::from_str_radix(size, 16).map_err(|_| invalid())?;
        self.has_part = true;
        if self.left == 0 {
            while !line()?.trim().is_empty() {} // after the last part there may be more headers
            self.is_chunked = false;
        }
        Ok(())
    }

    /// All of it, if it isn't longer than this.
    pub fn text(mut self, most: u64) -> io::Result<Vec<u8>> {
        let mut text = Vec::new();
        (&mut self).take(most + 1).read_to_end(&mut text)?;
        if text.len() as u64 > most { Err(ErrorKind::InvalidData.into()) } else { Ok(text) }
    }
}

impl Read for Body<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.left == 0 && self.is_chunked {
            self.next_part()?;
        }
        if self.left == 0 || buffer.is_empty() {
            return Ok(0);
        }
        let most = buffer.len().min(usize::try_from(self.left).unwrap_or(usize::MAX));
        let read = self.from.read(&mut buffer[..most])?;
        if read == 0 {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        self.left -= read as u64;
        Ok(read)
    }
}

/// The names and values after the `?` of an address.
pub type Fields = Vec<(String, String)>;

/// The method, the path, and what is behind the question mark.
pub fn target(first: &str) -> Option<(&str, &str, Fields)> {
    let mut words = first.split(' ');
    let (method, address) = (words.next()?, words.next()?);
    let (path, query) = address.split_once('?').unwrap_or((address, ""));
    let query = query.split('&').filter_map(|pair| pair.split_once('='));
    Some((method, path, query.map(|(name, value)| (decode(name), decode(value))).collect()))
}

/// The number of an answer.
pub fn status(first: &str) -> Option<u16> {
    first.strip_prefix("HTTP/1.")?.split(' ').nth(1)?.parse().ok()
}

fn decode(text: &str) -> String {
    let mut bytes = Vec::new();
    let mut rest = text.as_bytes();
    while let Some((&byte, after)) = rest.split_first() {
        rest = after;
        let hex = |digits| u8::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok();
        match (byte, after.split_at_checked(2).and_then(|(digits, after)| Some((hex(digits)?, after)))) {
            (b'%', Some((byte, after))) => {
                bytes.push(byte);
                rest = after;
            }
            (b'+', _) => bytes.push(b' '),
            _ => bytes.push(byte),
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// For behind the question mark.
pub fn encode(text: &str) -> String {
    let encoded = text.bytes().map(|byte| match byte {
        b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => char::from(byte).to_string(),
        _ => format!("%{byte:02X}"),
    });
    encoded.collect()
}

/// Answer a request, which ends the connection.
pub fn answer(mut to: Wire, status: u16, body: &str) {
    let reason = match status {
        200 => "OK",
        204 => "No Content",
        _ => "Error", // nobody reads that
    };
    let length = if status == 204 { String::new() } else { format!("Content-Length: {}\r\n", body.len()) };
    let answer = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\n{length}Connection: close\r\n\r\n{body}"
    );
    if to.write_all(answer.as_bytes()).and_then(|()| to.flush()).is_ok() {
        to.close();
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;
    use std::thread;

    use super::*;

    /// What is read when this is sent.
    fn sent(bytes: &str) -> io::Result<(String, Vec<u8>)> {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut socket = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let bytes = bytes.to_string();
        let writer = thread::spawn(move || {
            let _ = socket.write_all(bytes.as_bytes());
        });
        let mut from = BufReader::new(Wire::Plain(listener.accept().unwrap().0));
        let result = read_head(&mut from).and_then(|head| {
            let body = Body::of(&head, &mut from)?.text(100)?;
            Ok((head.first, body))
        });
        writer.join().unwrap();
        result
    }

    #[test]
    fn both_kinds_of_bodies_are_read() {
        let (first, body) = sent("POST /a HTTP/1.1\r\nContent-Length: 5\r\n\r\nhello, not this").unwrap();
        assert_eq!((first.as_str(), body.as_slice()), ("POST /a HTTP/1.1", &b"hello"[..]));
        let parts = "POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n3;x=y\r\nhel\r\n2\r\nlo\r\n0\r\nA: b\r\n\r\n";
        assert_eq!(sent(parts).unwrap().1, b"hello");
        assert_eq!(sent("GET / HTTP/1.1\r\n\r\n").unwrap().1, b"");
    }

    #[test]
    fn half_or_strange_requests_fail() {
        for request in [
            "",
            "GET / HTTP/1.1\r\n",
            "POST / HTTP/1.1\r\nContent-Length: 5\r\n\r\nhel",
            "POST / HTTP/1.1\r\nContent-Length: 5\r\nContent-Length: 6\r\n\r\nhello",
            "POST / HTTP/1.1\r\nContent-Length: -5\r\n\r\nhello",
            "POST / HTTP/1.1\r\nTransfer-Encoding: gzip\r\n\r\nhello",
            "POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhel",
            "POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n-1\r\nhello\r\n0\r\n\r\n",
            "POST / HTTP/1.1\r\nContent-Length: 101\r\n\r\n",
        ] {
            assert!(sent(request).is_err(), "{request:?}");
        }
        assert!(sent(&format!("GET / HTTP/1.1\r\nA: {}\r\n\r\n", "a".repeat(20_000))).is_err());
        assert!(sent(&format!("POST / HTTP/1.1\r\nContent-Length: 101\r\n\r\n{}", "a".repeat(101))).is_err());
    }

    #[test]
    fn addresses_are_taken_apart() {
        let (method, path, query) = target("POST /a/b?x=1%202&token=a+b%2 HTTP/1.1").unwrap();
        assert_eq!((method, path), ("POST", "/a/b"));
        assert_eq!(query, [("x".into(), "1 2".into()), ("token".into(), "a b%2".into())]);
        assert_eq!(decode(&encode("a &=é%")), "a &=é%");
        assert_eq!((status("HTTP/1.1 204 No Content"), status("nothing")), (Some(204), None));
    }
}

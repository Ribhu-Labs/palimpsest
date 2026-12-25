//! A server that speaks the chat API as far as a test needs it. It has no thread: the test takes
//! each request itself, and answers it when it wants to, or never.

use std::{
    collections::BTreeMap,
    io::{BufRead, BufReader, ErrorKind, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    thread,
    time::{Duration, Instant},
};

use serde_json::{Value, json};

/// How long a test waits for what has to come. After that it fails.
pub const LIMIT: Duration = Duration::from_secs(30);

pub struct Server(TcpListener);

impl Server {
    pub fn start() -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        Self(listener)
    }

    pub fn address(&self) -> SocketAddr {
        self.0.local_addr().unwrap()
    }

    pub fn endpoint(&self) -> String {
        format!("http://{}/v1", self.address())
    }

    /// The next request.
    pub fn next(&self) -> Exchange {
        self.within(LIMIT).expect("no request came")
    }

    /// The next request, if one comes in this time.
    pub fn within(&self, time: Duration) -> Option<Exchange> {
        let start = Instant::now();
        loop {
            match self.0.accept() {
                Ok((stream, _)) => return Some(Exchange::read(stream)),
                Err(error) if error.kind() == ErrorKind::WouldBlock => {}
                Err(error) => panic!("{error}"),
            }
            if start.elapsed() >= time {
                return None;
            }
            thread::sleep(Duration::from_millis(1));
        }
    }
}

/// A request that came, and the connection for its answer. Without one the connection stays open
/// until this is dropped.
pub struct Exchange {
    pub method: String,
    pub path: String,
    /// By name in lower case.
    pub headers: BTreeMap<String, String>,
    pub body: String,
    stream: TcpStream,
}

impl Exchange {
    fn read(stream: TcpStream) -> Self {
        stream.set_nonblocking(false).unwrap();
        stream.set_read_timeout(Some(LIMIT)).unwrap();
        let mut reader = BufReader::new(&stream);
        let mut line = || {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            line.trim_end().to_owned()
        };
        let first = line();
        let mut words = first.split(' ').map(str::to_owned);
        let (method, path) = (words.next().unwrap(), words.next().unwrap());
        let mut headers = BTreeMap::new();
        loop {
            let line = line();
            let Some((name, value)) = line.split_once(':') else {
                break;
            };
            headers.insert(name.to_lowercase(), value.trim().to_owned());
        }
        let length = headers.get("content-length");
        let length = length.map_or(0, |length| length.parse().unwrap());
        let mut body = vec![0; length];
        reader.read_exact(&mut body).unwrap();
        Self {
            method,
            path,
            headers,
            body: String::from_utf8(body).unwrap(),
            stream,
        }
    }

    pub fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap()
    }

    pub fn answer(self, status: u16, body: &str) {
        let length = body.len();
        self.send(&format!(
            "HTTP/1.1 {status} Test\r\ncontent-type: application/json\r\n\
             content-length: {length}\r\nconnection: close\r\n\r\n{body}"
        ));
    }

    /// Sends this as it is. The provider can stop reading before the end.
    pub fn send(&self, text: &str) {
        _ = (&self.stream).write_all(text.as_bytes());
    }
}

/// The body of an answer in which the model says this.
pub fn completion(content: &str) -> String {
    json!({
        "id": "chatcmpl-1",
        "object": "chat.completion",
        "model": "local",
        "choices": [{
            "index": 0,
            "message": {"role": "assistant", "content": content},
            "finish_reason": "stop",
        }],
    })
    .to_string()
}

/// An endpoint that refuses each connection, as long as the stream lives: its port is taken by a
/// connection, so nothing can listen there.
pub fn refusing() -> (TcpStream, String) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let stream = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let endpoint = format!("http://{}/v1", stream.local_addr().unwrap());
    (stream, endpoint)
}

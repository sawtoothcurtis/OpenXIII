//! UHTTPDownload (IpDrv): a package of the server fetched from the web address the server announced
//! (DLMGR), compressed or not. Host name, connection, request, answer headers, then the data, one
//! step per tick. UDownload (net_file.rs) writes and checks the file.

use crate::ipdrv::ResolveResult;
use crate::travel::{Url, TRAVEL_RELATIVE};
use std::io::{ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

/// Time allowed for the connection.
const CONNECTION_TIME: Duration = Duration::from_secs(30);
/// FetchData: bytes of one recv.
const FETCH: usize = 0x400;

/// HTTPState (+0x264).
#[derive(Debug, Default)]
pub(crate) enum State {
    /// 1: host name being resolved.
    Resolving(ResolveResult),
    /// 2 and 3: connection in progress.
    Connecting(Receiver<std::io::Result<TcpStream>>),
    /// 4: header lines.
    Headers,
    /// 5: data.
    Data,
    /// 6: finished, with or without an error.
    #[default]
    Closed,
}

/// What a tick gives to UDownload.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Event {
    /// DownloadError: localized key and its argument.
    Error(&'static str, String),
    /// ReceiveData.
    Data(Vec<u8>),
    /// DownloadDone.
    Done,
}

/// Where the bytes come from: the socket, or the case of a test.
pub(crate) trait Source {
    /// recv: 0 = closed by the other side.
    fn recv(&mut self, buffer: &mut [u8]) -> std::io::Result<usize>;
}

impl Source for Option<TcpStream> {
    fn recv(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.as_mut().map_or(Ok(0), |s| s.read(buffer))
    }
}

#[derive(Debug, Default)]
pub struct HttpDownload {
    pub(crate) state: State,
    /// ProxyServerHost, ProxyServerPort of [IpDrv.HTTPDownload].
    proxy: Option<(String, u16)>,
    /// DownloadURL (+0x290).
    pub(crate) url: Url,
    stream: Option<TcpStream>,
    /// ReceivedData (+0x2D4) and Headers (+0x2E0).
    pub(crate) received: Vec<u8>,
    pub(crate) headers: Vec<String>,
    pub(crate) compressed: bool,
}

/// DownloadURL of UHTTPDownload::ReceiveFile: Params, the file announced by the server
/// and ".uz" if compressed; port 80 unless the address gives another.
pub(crate) fn download_url(params: &str, file: &str, compressed: bool) -> Url {
    let base = Url { port: Some(80), ..Default::default() };
    Url::parse(Some(&base), &format!("{params}{file}{}", if compressed { ".uz" } else { "" }), TRAVEL_RELATIVE)
}

/// The request (Tick, state 3): the path, or the whole address for a proxy.
pub(crate) fn request(url: &Url, proxy: Option<&str>) -> String {
    let (path, host) = match proxy {
        Some(host) => (url.string(), host),
        None => (format!("/{}", url.map), url.host.as_str()),
    };
    format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: Unreal\r\nConnection: close\r\n\r\n")
}

/// What the headers (first line included) decide, at the empty line that ends them.
fn headers_error(headers: &[String], compressed: bool, file_size: i32, url: &Url) -> Option<Event> {
    // FString::InStr gives -1 without a space: Mid then starts at 0.
    let status = headers.first().map(String::as_str).unwrap_or_default();
    let at = status.find(' ').unwrap_or(0);
    if status.as_bytes().get(at..).is_none_or(|s| !s.starts_with(b" 200 ")) {
        return Some(Event::Error("InvalidUrl", url.string()));
    }
    const LENGTH: &str = "CONTENT-LENGTH: ";
    let wrong = |line: &String| {
        line.get(..LENGTH.len()).is_some_and(|k| k.eq_ignore_ascii_case(LENGTH)) && crate::config::atoi(&line[LENGTH.len()..].chars().collect::<Vec<_>>(), 0) != file_size
    };
    (!compressed && headers.iter().any(wrong)).then(|| Event::Error("NetSize", String::new()))
}

impl HttpDownload {
    /// UHTTPDownload::ReceiveFile.
    pub(crate) fn start(params: &str, file: &str, compressed: bool, proxy: Option<(String, u16)>) -> HttpDownload {
        let mut d = HttpDownload { url: download_url(params, file, compressed), proxy, compressed, ..Default::default() };
        let host = d.host().to_string();
        let address = crate::ipdrv::inet_addr(&host);
        if address == u32::MAX {
            d.state = State::Resolving(crate::ipdrv::resolve_host(&host));
        } else {
            d.connect(u32::from_be(address).to_be_bytes());
        }
        d
    }

    fn host(&self) -> &str {
        self.proxy.as_ref().map_or(self.url.host.as_str(), |(host, _)| host)
    }

    fn connect(&mut self, address: [u8; 4]) {
        let port = self.proxy.as_ref().map_or(self.url.port.unwrap_or(80) as u16, |(_, port)| *port);
        let address = SocketAddr::from((address, port));
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(TcpStream::connect_timeout(&address, CONNECTION_TIME));
        });
        self.state = State::Connecting(rx);
    }

    /// UHTTPDownload::Tick. `transferred`, `file_size`: Transfered and Info.FileSize.
    pub(crate) fn tick(&mut self, transferred: i32, file_size: i32, event: &mut dyn FnMut(Event)) {
        match &self.state {
            State::Resolving(result) => {
                let Some(found) = result.lock().ok().and_then(|mut r| r.take()) else { return };
                match found {
                    Ok(address) => self.connect(address),
                    Err(_) => {
                        event(Event::Error("InvalidUrl", self.host().to_string()));
                        self.state = State::Closed;
                    }
                }
            }
            State::Connecting(result) => {
                let connected = match result.try_recv() {
                    Err(TryRecvError::Empty) => return,
                    Ok(Ok(stream)) => Some(stream),
                    _ => None,
                };
                let request = request(&self.url, self.proxy.as_ref().map(|(host, _)| host.as_str()));
                let ready = connected.filter(|s| (&mut &*s).write_all(request.as_bytes()).is_ok() && s.set_nonblocking(true).is_ok());
                if ready.is_none() {
                    event(Event::Error("ConnectionFailed", String::new()));
                    self.state = State::Closed;
                    return;
                }
                self.stream = ready;
                self.state = State::Headers;
            }
            State::Headers | State::Data | State::Closed => {
                let mut stream = self.stream.take();
                self.step(&mut stream, transferred, file_size, event);
                self.stream = stream;
            }
        }
    }

    /// FetchData: bytes received, 0 when there is nothing to read or on the end.
    fn fetch(&mut self, source: &mut dyn Source, event: &mut dyn FnMut(Event)) -> usize {
        let mut buffer = [0u8; FETCH];
        match source.recv(&mut buffer) {
            Ok(0) => self.state = State::Closed,
            Ok(n) => {
                self.received.extend_from_slice(&buffer[..n]);
                return n;
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => {}
            Err(_) => {
                event(Event::Error("ConnectionFailed", String::new()));
                self.state = State::Closed;
            }
        }
        0
    }

    /// States 4 to 6 of Tick.
    pub(crate) fn step(&mut self, source: &mut dyn Source, mut transferred: i32, file_size: i32, event: &mut dyn FnMut(Event)) {
        if matches!(self.state, State::Closed) {
            event(Event::Done);
            return;
        }
        if matches!(self.state, State::Headers) {
            self.fetch(source, event);
            let mut i = 0;
            while i < self.received.len() {
                if !matches!(self.received[i], b'\r' | b'\n') {
                    i += 1;
                    continue;
                }
                let empty = i == 0;
                let line = &self.received[..i];
                self.headers.push(line.iter().take_while(|&&b| b != 0).map(|&b| b as char).collect());
                // Any second CR or LF goes with the first.
                let end = i + 1 + self.received.get(i + 1).is_some_and(|b| matches!(b, b'\r' | b'\n')) as usize;
                self.received.drain(..end);
                if empty {
                    self.state = match headers_error(&self.headers, self.compressed, file_size, &self.url) {
                        Some(error) => {
                            event(error);
                            State::Closed
                        }
                        None => State::Data,
                    };
                    return;
                }
                self.fetch(source, event);
                i = 0;
            }
            return;
        }
        while !self.received.is_empty() || self.fetch(source, event) != 0 {
            let mut data = std::mem::take(&mut self.received);
            let left = file_size.wrapping_sub(transferred).max(0) as usize;
            if left == 0 {
                self.state = State::Closed;
                continue;
            }
            data.truncate(left);
            transferred += data.len() as i32;
            event(Event::Data(data));
        }
    }
}

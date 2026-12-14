//! Talking to a GRBL laser: on a background thread over a serial port on the desktop, through the browser's
//! Web Serial port in the browser (`crate::laser_web`). Both speak the same `Link` protocol.

use std::collections::VecDeque;
#[cfg(not(target_arch = "wasm32"))]
use std::io::{Read, Write};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
#[cfg(not(target_arch = "wasm32"))]
use std::time::{Duration, Instant};

pub enum Cmd {
    Connect { port: String, baud: u32 },
    Disconnect,
    /// Queue lines; each waits for GRBL's "ok" before the next is sent.
    Send(Vec<String>),
    /// Real-time byte: '!' feed hold, '~' resume, '?' status, 0x18 reset.
    Realtime(u8),
    ClearQueue,
}

#[derive(Clone, Debug)]
pub enum Event {
    Connected(String),
    Disconnected(String),
    Line(String),
    /// `machine`: the position is the machine's own (MPos), not relative to a moved origin (WPos).
    Status { state: String, x: f64, y: f64, machine: bool },
    Progress { sent: usize, total: usize },
}

pub struct Laser {
    #[cfg(not(target_arch = "wasm32"))]
    tx: Sender<Cmd>,
    #[cfg(not(target_arch = "wasm32"))]
    rx: Receiver<Event>,
    pub connected: bool,
    pub state: String,
    pub pos: (f64, f64),
    pub console: VecDeque<String>,
    pub progress: (usize, usize),
    /// Home ($H) has been sent since connecting, so positions can be trusted.
    pub homed: bool,
    /// The "not homed yet" warning was shown for this connection.
    pub home_warned: bool,
    /// Where the work origin (0, 0) is on the bed: (0, 0) unless "Set origin here" moved it; None when it was
    /// moved before the position was known (not homed), so the bed check can't be exact.
    pub origin: Option<(f64, f64)>,
    /// The last position reported was the machine's own (MPos).
    pub machine_pos: bool,
}

impl Default for Laser {
    fn default() -> Self {
        Self::new()
    }
}

impl Laser {
    pub fn new() -> Laser {
        #[cfg(not(target_arch = "wasm32"))]
        let (tx, rx) = {
            let (tx, crx) = channel::<Cmd>();
            let (etx, rx) = channel::<Event>();
            std::thread::Builder::new().name("laser-io".into()).spawn(move || worker(crx, etx)).ok();
            (tx, rx)
        };
        #[cfg(target_arch = "wasm32")]
        crate::laser_web::start();
        Laser { connected: false, state: "Not connected".into(), pos: (0.0, 0.0), console: VecDeque::new(), progress: (0, 0), homed: false, home_warned: false, origin: Some((0.0, 0.0)), machine_pos: true, #[cfg(not(target_arch = "wasm32"))] tx, #[cfg(not(target_arch = "wasm32"))] rx }
    }

    pub fn send(&self, c: Cmd) {
        #[cfg(not(target_arch = "wasm32"))]
        let _ = self.tx.send(c);
        #[cfg(target_arch = "wasm32")]
        crate::laser_web::send(c);
    }

    pub fn log(&mut self, s: impl Into<String>) {
        self.console.push_back(s.into());
        while self.console.len() > 400 {
            self.console.pop_front();
        }
    }

    /// Drain events from the driver; returns true if anything changed.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        #[cfg(not(target_arch = "wasm32"))]
        while let Ok(e) = self.rx.try_recv() {
            changed = true;
            self.apply(e);
        }
        #[cfg(target_arch = "wasm32")]
        while let Some(e) = crate::laser_web::event() {
            changed = true;
            self.apply(e);
        }
        changed
    }

    fn apply(&mut self, e: Event) {
        match e {
            Event::Connected(p) => {
                self.connected = true;
                self.homed = false;
                self.home_warned = false;
                self.origin = Some((0.0, 0.0));
                self.state = "Connected".into();
                self.log(format!("Connected to {p}"));
            }
            Event::Disconnected(why) => {
                self.connected = false;
                self.state = "Not connected".into();
                self.log(why);
            }
            Event::Line(l) => self.log(l),
            Event::Status { state, x, y, machine } => {
                self.state = state;
                self.pos = (x, y);
                self.machine_pos = machine;
            }
            Event::Progress { sent, total } => self.progress = (sent, total),
        }
    }

    pub fn ports() -> Vec<String> {
        #[cfg(not(target_arch = "wasm32"))]
        return serialport::available_ports().map(|v| v.into_iter().map(|p| p.port_name).collect()).unwrap_or_default();
        #[cfg(target_arch = "wasm32")]
        Vec::new()
    }
}

/// The GRBL conversation on top of a byte pipe: a queue of lines, each waiting for `ok`, and the replies that
/// come back. The desktop thread and the browser's Web Serial driver both drive one.
pub struct Link {
    queue: VecDeque<String>,
    waiting_ok: bool,
    buf: String,
    total: usize,
    sent: usize,
}

impl Default for Link {
    fn default() -> Self {
        Self::new()
    }
}

impl Link {
    pub fn new() -> Link {
        Link { queue: VecDeque::new(), waiting_ok: false, buf: String::new(), total: 0, sent: 0 }
    }

    /// Queue lines; anything after a `;` is a comment.
    pub fn queue(&mut self, lines: Vec<String>) {
        for l in lines {
            let l = l.split(';').next().unwrap_or("").trim().to_string();
            if !l.is_empty() {
                self.queue.push_back(l);
            }
        }
        self.total = self.sent + self.queue.len();
    }

    /// The next line to write, once GRBL has acknowledged the one before; reports progress as it goes.
    pub fn next(&mut self, out: &mut dyn FnMut(Event)) -> Option<String> {
        if self.waiting_ok {
            return None;
        }
        let l = self.queue.pop_front()?;
        self.waiting_ok = true;
        self.sent += 1;
        out(Event::Progress { sent: self.sent, total: self.total });
        if self.queue.is_empty() {
            self.total = 0;
            self.sent = 0;
        }
        Some(l)
    }

    /// Bytes from the laser: `ok` / `error` release the next line, `<...>` is a status, the rest is logged.
    pub fn feed(&mut self, bytes: &[u8], out: &mut dyn FnMut(Event)) {
        self.buf.push_str(&String::from_utf8_lossy(bytes));
        while let Some(i) = self.buf.find('\n') {
            let line = self.buf[..i].trim().to_string();
            self.buf.drain(..=i);
            if line.is_empty() {
                continue;
            }
            if line == "ok" || line.starts_with("error") {
                self.waiting_ok = false;
                if line.starts_with("error") {
                    out(Event::Line(line));
                }
            } else if line.starts_with('<') {
                if let Some(ev) = parse_status(&line) {
                    out(ev);
                }
            } else {
                out(Event::Line(line));
            }
        }
    }

    /// After Disconnect, Clear queue or a soft reset (0x18): GRBL forgets what was queued.
    pub fn clear(&mut self) {
        self.queue.clear();
        self.waiting_ok = false;
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn worker(rx: Receiver<Cmd>, tx: Sender<Event>) {
    let mut port: Option<Box<dyn serialport::SerialPort>> = None;
    let mut link = Link::new();
    let mut last_status = Instant::now();
    let mut send = |e: Event| {
        let _ = tx.send(e);
    };
    loop {
        // commands
        loop {
            let msg = if port.is_some() { rx.try_recv() } else { rx.recv_timeout(Duration::from_millis(200)).map_err(|_| TryRecvError::Empty) };
            match msg {
                Ok(Cmd::Connect { port: name, baud }) => match serialport::new(&name, baud).timeout(Duration::from_millis(20)).open() {
                    Ok(mut p) => {
                        let _ = p.write_all(b"\r\n\r\n");
                        link.clear();
                        port = Some(p);
                        send(Event::Connected(name));
                    }
                    Err(e) => {
                        send(Event::Disconnected(format!("Could not open {name}: {e}")));
                    }
                },
                Ok(Cmd::Disconnect) => {
                    port = None;
                    link.clear();
                    send(Event::Disconnected("Disconnected".into()));
                }
                Ok(Cmd::Send(lines)) => link.queue(lines),
                Ok(Cmd::Realtime(b)) => {
                    if let Some(p) = port.as_mut() {
                        let _ = p.write_all(&[b]);
                    }
                    if b == 0x18 {
                        link.clear();
                    }
                }
                Ok(Cmd::ClearQueue) => link.clear(),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            }
        }
        let Some(p) = port.as_mut() else { continue };
        // send next line
        if let Some(l) = link.next(&mut send) {
            if p.write_all(format!("{l}\n").as_bytes()).is_err() {
                port = None;
                send(Event::Disconnected("Connection lost".into()));
                continue;
            }
        }
        if last_status.elapsed() > Duration::from_millis(250) {
            let _ = p.write_all(b"?");
            last_status = Instant::now();
        }
        // read replies
        let mut chunk = [0u8; 512];
        match p.read(&mut chunk) {
            Ok(n) if n > 0 => link.feed(&chunk[..n], &mut send),
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {}
            Err(_) => {
                port = None;
                send(Event::Disconnected("Connection lost".into()));
            }
        }
    }
}

/// `<Idle|MPos:1.000,2.000,0.000|FS:0,0>` → status event.
pub fn parse_status(line: &str) -> Option<Event> {
    let inner = line.trim_start_matches('<').trim_end_matches('>');
    let mut parts = inner.split('|');
    let state = parts.next()?.to_string();
    let mut x = 0.0;
    let mut y = 0.0;
    let mut machine = true;
    for p in parts {
        let (v, m) = match (p.strip_prefix("MPos:"), p.strip_prefix("WPos:")) {
            (Some(v), _) => (v, true),
            (_, Some(v)) => (v, false),
            _ => continue,
        };
        let n: Vec<f64> = v.split(',').filter_map(|s| s.parse().ok()).collect();
        if n.len() >= 2 {
            x = n[0];
            y = n[1];
            machine = m;
        }
    }
    Some(Event::Status { state, x, y, machine })
}

#[cfg(test)]
mod tests {
    #[test]
    fn status() {
        match super::parse_status("<Run|MPos:10.5,20.25,0.000|FS:500,0>") {
            Some(super::Event::Status { state, x, y, machine }) => {
                assert_eq!(state, "Run");
                assert_eq!((x, y), (10.5, 20.25));
                assert!(machine);
            }
            _ => panic!(),
        }
    }

    #[test]
    fn link_sends_one_line_per_ok() {
        use super::{Event, Link};
        let mut link = Link::new();
        let mut lines = Vec::new();
        let mut events = Vec::new();
        {
            let mut out = |e: Event| events.push(e);
            link.queue(vec!["G1 X1 ; a comment".into(), "".into(), "G1 X2".into()]);
            lines.push(link.next(&mut out));
            lines.push(link.next(&mut out));
            link.feed(b"ok\r\n", &mut out);
            lines.push(link.next(&mut out));
            link.feed(b"<Idle|MPos:1.000,2.000,0.000>\r\nerror:9\r\n", &mut out);
            lines.push(link.next(&mut out));
        }
        assert_eq!(lines.iter().map(|l| l.as_deref()).collect::<Vec<_>>(), vec![Some("G1 X1"), None, Some("G1 X2"), None]);
        match events.as_slice() {
            [Event::Progress { sent: 1, total: 2 }, Event::Progress { sent: 2, total: 2 }, Event::Status { state, .. }, Event::Line(line)] => {
                assert_eq!(state, "Idle");
                assert_eq!(line, "error:9");
            }
            other => panic!("unexpected events: {other:?}"),
        }
    }
}

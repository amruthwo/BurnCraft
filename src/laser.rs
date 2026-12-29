//! Talking to a GRBL laser: on a background thread over a serial port on the desktop, through the browser's
//! Web Serial port in the browser (`crate::laser_web`). Both speak the same `Link` protocol.

use crate::lang::{tr, tf};
use std::collections::VecDeque;
#[cfg(not(target_arch = "wasm32"))]
use std::io::{Read, Write};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
#[cfg(not(target_arch = "wasm32"))]
use std::time::{Duration, Instant};

pub enum Cmd {
    /// `marlin`: Marlin's way of talking instead of GRBL's (`Controller::is_marlin`).
    Connect { port: String, baud: u32, marlin: bool },
    Disconnect,
    /// Queue lines; each waits for GRBL's "ok" before the next is sent.
    Send(Vec<String>),
    /// Lines that go before whatever is queued, so they run in the middle of a job.
    SendNow(Vec<String>),
    /// Real-time byte: '!' feed hold, '~' resume, '?' status, 0x18 reset. Marlin has none: `Link::realtime`
    /// does the nearest thing with ordinary commands.
    Realtime(u8),
    ClearQueue,
}

#[derive(Clone, Debug)]
pub enum Event {
    Connected(String),
    Disconnected(String),
    Line(String),
    /// `machine`: the position is the machine's own (MPos), not relative to a moved origin (WPos).
    Status { state: String, x: f64, y: f64, z: f64, machine: bool },
    /// Only what the laser is doing, without a position.
    State(String),
    Progress { sent: usize, total: usize },
}

pub struct Laser {
    #[cfg(not(target_arch = "wasm32"))]
    tx: Sender<Cmd>,
    #[cfg(not(target_arch = "wasm32"))]
    rx: Receiver<Event>,
    pub connected: bool,
    pub state: String,
    /// Where the head is on the bed (`machine_pos`), or from the work origin; see `Event::Status` below.
    pub pos: (f64, f64),
    /// The position as the laser reported it, in its own numbers (shown in the Laser panel).
    pub reported: (f64, f64),
    /// The height the laser last reported.
    pub z: f64,
    /// How the laser counts (Settings → Laser → Origin), kept up to date by the app: reported positions are
    /// turned back into bed positions with it.
    pub axes: crate::gcode::Axes,
    /// "Set origin here" (G92) is in effect: the laser counts from where the head was, not from its zero.
    pub g92: bool,
    pub console: VecDeque<String>,
    pub progress: (usize, usize),
    /// Home ($H) has been sent since connecting, so positions can be trusted.
    pub homed: bool,
    /// The "not homed yet" warning was shown for this connection.
    pub home_warned: bool,
    /// Where the work origin (0, 0) is on the bed: (0, 0) unless "Set origin here" moved it; None when it was
    /// moved before the position was known (not homed), so the bed check can't be exact.
    pub origin: Option<(f64, f64)>,
    /// `pos` is a bed position (true), or (after "Set origin here") a distance from the work origin.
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
        Laser { connected: false, state: "Not connected".into(), pos: (0.0, 0.0), console: VecDeque::new(), progress: (0, 0), homed: false, home_warned: false, origin: Some((0.0, 0.0)), machine_pos: true, reported: (0.0, 0.0), z: 0.0, axes: Default::default(), g92: false, #[cfg(not(target_arch = "wasm32"))] tx, #[cfg(not(target_arch = "wasm32"))] rx }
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

    pub(crate) fn apply(&mut self, e: Event) {
        match e {
            Event::Connected(p) => {
                self.connected = true;
                self.homed = false;
                self.home_warned = false;
                self.origin = Some((0.0, 0.0));
                self.g92 = false;
                self.state = "Connected".into();
                self.log(format!("Connected to {p}"));
            }
            Event::Disconnected(why) => {
                self.connected = false;
                self.state = "Not connected".into();
                self.log(why);
            }
            Event::Line(l) => self.log(l),
            Event::State(s) => self.state = s,
            Event::Status { state, x, y, z, machine } => {
                self.state = state;
                self.z = z;
                self.reported = (x, y);
                // the machine's own position (MPos), or a work position while no G92 offset is in effect,
                // counts from the laser's zero: a bed position. After G92 it counts from the work origin.
                let p = crate::geom::p2(x, y);
                let (q, bed) = if machine || !self.g92 { (self.axes.to_bed(p), true) } else { (self.axes.from_here().to_bed(p), false) };
                self.pos = (q.x, q.y);
                self.machine_pos = bed;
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
    /// Lines that go before the queue.
    urgent: VecDeque<String>,
    waiting_ok: bool,
    buf: String,
    total: usize,
    sent: usize,
    marlin: bool,
    /// Marlin: it has answered since connecting (many boards restart when the port opens).
    ready: bool,
    /// Marlin: Pause was pressed; the queue waits here.
    paused: bool,
    /// Marlin: the laser-on command in effect (without its power) and the power last sent, to go on after a pause.
    beam: Option<String>,
    power: String,
    polls: u32,
}

impl Default for Link {
    fn default() -> Self {
        Self::new()
    }
}

impl Link {
    pub fn new() -> Link {
        Link { queue: VecDeque::new(), urgent: VecDeque::new(), waiting_ok: false, buf: String::new(), total: 0, sent: 0, marlin: false, ready: true, paused: false, beam: None, power: "0".into(), polls: 0 }
    }

    /// A new connection.
    pub fn connect(&mut self, marlin: bool) {
        *self = Link { marlin, ready: !marlin, ..Link::new() };
    }

    fn clean(lines: Vec<String>) -> impl Iterator<Item = String> {
        lines.into_iter().map(|l| l.split(';').next().unwrap_or("").trim().to_string()).filter(|l| !l.is_empty())
    }

    /// Queue lines; anything after a `;` is a comment.
    pub fn queue(&mut self, lines: Vec<String>) {
        self.queue.extend(Self::clean(lines));
        self.total = self.sent + self.queue.len();
    }

    /// Lines to send before the rest of the queue. They don't count in the job's progress.
    pub fn send_now(&mut self, lines: Vec<String>) {
        self.urgent.extend(Self::clean(lines));
    }

    /// Ask for the laser's status: what to write now, if anything. Called every 250 ms.
    pub fn poll(&mut self) -> Option<&'static str> {
        if !self.marlin {
            return Some("?");
        }
        self.polls = self.polls.wrapping_add(1);
        if !self.ready {
            // it may still be starting: ask once a second until it answers
            return (self.polls % 4 == 1).then_some("M114\n");
        }
        // Marlin takes M114 as a command like any other, so only between jobs
        let idle = !self.waiting_ok && self.urgent.is_empty() && (self.queue.is_empty() || self.paused);
        idle.then(|| {
            self.waiting_ok = true;
            "M114\n"
        })
    }

    /// Pause, resume and stop. Returns the byte to write for GRBL; Marlin gets commands instead.
    pub fn realtime(&mut self, b: u8, out: &mut dyn FnMut(Event)) -> Option<u8> {
        if !self.marlin {
            if b == 0x18 {
                self.clear();
            }
            return Some(b);
        }
        match b {
            b'!' if !self.paused && !self.queue.is_empty() => {
                // no more moves; M5 waits for the ones Marlin has, then turns the beam off
                self.paused = true;
                self.urgent.push_back("M5".into());
                out(Event::State("Hold".into()));
            }
            b'~' if self.paused => {
                self.paused = false;
                if let Some(on) = &self.beam {
                    self.urgent.push_back(format!("{on} S{}", self.power));
                }
                out(Event::State("Run".into()));
            }
            0x18 => {
                self.clear();
                // M410 drops the moves Marlin still has; sent at once, without waiting for an "ok"
                self.urgent.extend(["M410", "M5", "M9", "G90"].map(String::from));
                out(Event::Progress { sent: 0, total: 0 });
            }
            _ => {}
        }
        None
    }

    /// Remember the beam's state, to restore it after a pause.
    fn note(&mut self, l: &str) {
        let mut words = l.split_whitespace();
        let first = words.next().unwrap_or("");
        match first {
            "M3" | "M4" => self.beam = Some(l.split_whitespace().filter(|w| !w.starts_with('S')).collect::<Vec<_>>().join(" ")),
            "M5" => self.beam = None,
            "G0" => self.power = "0".into(),
            _ => {}
        }
        if matches!(first, "G1" | "M3" | "M4") {
            if let Some(s) = words.find_map(|w| w.strip_prefix('S')) {
                self.power = s.to_string();
            }
        }
    }

    /// The next line to write, once GRBL has acknowledged the one before; reports progress as it goes.
    pub fn next(&mut self, out: &mut dyn FnMut(Event)) -> Option<String> {
        if self.waiting_ok || !self.ready {
            return None;
        }
        if let Some(l) = self.urgent.pop_front() {
            self.waiting_ok = true;
            return Some(l);
        }
        if self.paused {
            return None;
        }
        let l = self.queue.pop_front()?;
        self.waiting_ok = true;
        if self.marlin {
            self.note(&l);
            out(Event::State("Run".into()));
        }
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
            if self.marlin {
                self.marlin_line(line, out);
            } else if line == "ok" || line.starts_with("error") {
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

    /// A line from Marlin. Only `ok` releases the next line: an `Error:` is followed by its own `ok`.
    fn marlin_line(&mut self, line: String, out: &mut dyn FnMut(Event)) {
        if line == "ok" || line.starts_with("ok ") {
            self.waiting_ok = false;
            self.ready = true;
        } else if line == "start" {
            // the board restarted: whatever it was doing is lost (but not what waits for it to start up)
            if self.ready {
                if !self.queue.is_empty() {
                    out(Event::Line(tr("The laser restarted, so the job was stopped.").into()));
                    out(Event::Progress { sent: 0, total: 0 });
                }
                self.clear();
            }
            self.ready = false;
            self.polls = 0;
        } else if let Some((x, y, z)) = marlin_position(&line) {
            let state = if self.paused {
                "Hold"
            } else if self.queue.is_empty() {
                "Idle"
            } else {
                "Run"
            };
            // these numbers count from the work origin (G92), like GRBL's WPos
            out(Event::Status { state: state.into(), x, y, z, machine: false });
        } else if !line.starts_with("echo:busy") {
            out(Event::Line(line));
        }
    }

    /// After Disconnect, Clear queue or a soft reset (0x18): GRBL forgets what was queued.
    pub fn clear(&mut self) {
        self.queue.clear();
        self.urgent.clear();
        self.waiting_ok = false;
        self.paused = false;
        self.beam = None;
        self.sent = 0;
        self.total = 0;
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
                Ok(Cmd::Connect { port: name, baud, marlin }) => match serialport::new(&name, baud).timeout(Duration::from_millis(20)).open() {
                    Ok(mut p) => {
                        let _ = p.write_all(b"\r\n\r\n");
                        link.connect(marlin);
                        port = Some(p);
                        send(Event::Connected(name));
                    }
                    Err(e) => {
                        send(Event::Disconnected(tf!("Could not open {name}: {e}", name = name, e = e)));
                    }
                },
                Ok(Cmd::Disconnect) => {
                    port = None;
                    link.clear();
                    send(Event::Disconnected(tr("Disconnected").into()));
                }
                Ok(Cmd::Send(lines)) => link.queue(lines),
                Ok(Cmd::SendNow(lines)) => link.send_now(lines),
                Ok(Cmd::Realtime(b)) => {
                    if let (Some(b), Some(p)) = (link.realtime(b, &mut send), port.as_mut()) {
                        let _ = p.write_all(&[b]);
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
                send(Event::Disconnected(tr("Connection lost").into()));
                continue;
            }
        }
        if last_status.elapsed() > Duration::from_millis(250) {
            if let Some(q) = link.poll() {
                let _ = p.write_all(q.as_bytes());
            }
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
                send(Event::Disconnected(tr("Connection lost").into()));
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
    let mut z = 0.0;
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
            z = n.get(2).copied().unwrap_or(0.0);
            machine = m;
        }
    }
    Some(Event::Status { state, x, y, z, machine })
}

/// Marlin's answer to M114, `X:10.00 Y:20.00 Z:0.00 E:0.00 Count X:800 Y:1600 Z:0`: the first three.
fn marlin_position(line: &str) -> Option<(f64, f64, f64)> {
    let head = line.split("Count").next()?;
    let at = |k: &str| head.split_whitespace().find_map(|w| w.strip_prefix(k)).and_then(|v| v.parse::<f64>().ok());
    if !line.starts_with("X:") {
        return None;
    }
    Some((at("X:")?, at("Y:")?, at("Z:").unwrap_or(0.0)))
}

#[cfg(test)]
mod tests {
    #[test]
    fn reported_positions_become_bed_positions() {
        use crate::gcode::{Axes, Device};
        let mut l = super::Laser::new();
        l.axes = Axes::of(&Device { width: 300.0, height: 200.0, origin: [1, 1], ..Device::default() }, false);
        // the center is (0, 0): the laser at X 100 Y 0 is 250, 100 on the bed
        l.apply(super::Event::Status { state: "Idle".into(), x: 100.0, y: 0.0, z: 0.0, machine: true });
        assert_eq!((l.pos, l.machine_pos, l.reported), ((250.0, 100.0), true, (100.0, 0.0)));
        // a work position without G92 counts from the same zero
        l.apply(super::Event::Status { state: "Idle".into(), x: -150.0, y: -100.0, z: 0.0, machine: false });
        assert_eq!((l.pos, l.machine_pos), ((0.0, 0.0), true));
        // after G92 it's a distance from the work origin, turned the bed's way
        l.axes = Axes::of(&Device { width: 300.0, height: 200.0, origin: [2, 0], ..Device::default() }, false);
        l.g92 = true;
        l.apply(super::Event::Status { state: "Idle".into(), x: 10.0, y: 5.0, z: 0.0, machine: false });
        assert_eq!((l.pos, l.machine_pos), ((-10.0, 5.0), false));
    }

    #[test]
    fn status() {
        match super::parse_status("<Run|MPos:10.5,20.25,-3.500|FS:500,0>") {
            Some(super::Event::Status { state, x, y, z, machine }) => {
                assert_eq!(state, "Run");
                assert_eq!(z, -3.5);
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

    /// A pretend laser: writes what the link gives it, answering `ok` to each line, up to `n` lines.
    fn run(link: &mut super::Link, ev: &mut Vec<super::Event>, n: usize) -> Vec<String> {
        let mut got = Vec::new();
        while got.len() < n {
            let Some(l) = link.next(&mut |e| ev.push(e)) else { break };
            got.push(l);
            link.feed(b"ok\n", &mut |e| ev.push(e));
        }
        got
    }
    fn lines(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_macro_runs_in_the_middle_of_a_job() {
        let (mut link, mut ev) = (super::Link::new(), Vec::new());
        link.queue(lines(&["G1 X1", "G1 X2", "G1 X3"]));
        assert_eq!(run(&mut link, &mut ev, 1), ["G1 X1"]);
        link.send_now(lines(&["M8 ; air"]));
        assert_eq!(run(&mut link, &mut ev, 9), ["M8", "G1 X2", "G1 X3"]);
        // and isn't counted as part of it
        assert!(matches!(ev.last(), Some(super::Event::Progress { sent: 3, total: 3 })));
    }

    #[test]
    fn progress_starts_again_after_a_stop() {
        let (mut link, mut ev) = (super::Link::new(), Vec::new());
        link.queue(lines(&["G1 X1", "G1 X2", "G1 X3"]));
        run(&mut link, &mut ev, 2);
        assert_eq!(link.realtime(0x18, &mut |_| {}), Some(0x18));
        link.queue(lines(&["G1 X9"]));
        assert_eq!(run(&mut link, &mut ev, 9), ["G1 X9"]);
        assert!(matches!(ev.last(), Some(super::Event::Progress { sent: 1, total: 1 })));
    }

    #[test]
    fn marlin_waits_for_the_board_and_never_gets_a_question_mark() {
        let (mut link, mut ev) = (super::Link::new(), Vec::new());
        assert_eq!(link.poll(), Some("?"));
        link.connect(true);
        link.queue(lines(&["G1 X1"]));
        assert_eq!(link.poll(), Some("M114\n"));
        assert!(run(&mut link, &mut ev, 9).is_empty(), "nothing until it answers");
        link.feed(b"start\r\necho:Marlin 2.1\r\nX:1.50 Y:-2.00 Z:3.00 E:0.00 Count X:120 Y:0 Z:0\r\nok\r\n", &mut |e| ev.push(e));
        assert!(ev.iter().any(|e| matches!(e, super::Event::Status { x, y, z, machine: false, .. } if (*x, *y, *z) == (1.5, -2.0, 3.0))));
        assert_eq!(link.next(&mut |_| {}).as_deref(), Some("G1 X1"));
        // an error is followed by its own ok, which is what counts
        assert_eq!(link.poll(), None, "busy with a line");
        link.feed(b"Error:something\n", &mut |_| {});
        assert_eq!(link.poll(), None);
        link.feed(b"ok P15 B3\n", &mut |_| {});
        assert_eq!(link.poll(), Some("M114\n"));
        assert_eq!(link.poll(), None, "one at a time");
    }

    #[test]
    fn marlin_pause_turns_the_beam_off_and_resume_brings_it_back() {
        let (mut link, mut ev) = (super::Link::new(), Vec::new());
        link.connect(true);
        link.feed(b"ok\n", &mut |_| {});
        link.queue(lines(&["M3 I S0", "G0 X0 Y0", "G1 X5 S120 F600", "G1 X9", "M5 I"]));
        run(&mut link, &mut ev, 3);
        assert_eq!(link.realtime(b'!', &mut |e| ev.push(e)), None, "no real-time bytes for Marlin");
        assert!(matches!(ev.last(), Some(super::Event::State(s)) if s == "Hold"));
        assert_eq!(run(&mut link, &mut ev, 9), ["M5"], "nothing but laser off while paused");
        link.realtime(b'~', &mut |_| {});
        assert_eq!(run(&mut link, &mut ev, 9), ["M3 I S120", "G1 X9", "M5 I"]);

        // paused just after a travel move: it comes back with no power
        link.queue(lines(&["M3 I S0", "G1 X5 S120", "G0 X8", "G1 X9 S50"]));
        run(&mut link, &mut ev, 3);
        link.realtime(b'!', &mut |_| {});
        link.realtime(b'~', &mut |_| {});
        assert_eq!(run(&mut link, &mut ev, 2), ["M5", "M3 I S0"]);
    }

    #[test]
    fn marlin_stop_drops_the_job_at_once() {
        let (mut link, mut ev) = (super::Link::new(), Vec::new());
        link.connect(true);
        link.feed(b"ok\n", &mut |_| {});
        link.queue(lines(&["M3 I S0", "G1 X5 S120", "G1 X9"]));
        run(&mut link, &mut ev, 1);
        // a line is still waiting for its ok
        assert!(link.next(&mut |_| {}).is_some());
        assert_eq!(link.realtime(0x18, &mut |e| ev.push(e)), None);
        assert_eq!(run(&mut link, &mut ev, 9), ["M410", "M5", "M9", "G90"]);
    }
}

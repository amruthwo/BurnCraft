//! Ruida DSP controllers (RDC644x, 6445, 6442...): build the binary job these controllers accept, save it as an
//! .rd file (for a USB stick or RDWorks), or send it over the network or the laser's USB cable.
//!
//! Protocol notes (Ruida's protocol is community-documented; see https://edutechwiki.unige.ch/en/Ruida). The order
//! and content of the job set-up follow MeerK40t's Ruida driver (`meerk40t/ruida/rdjob.py`, MIT license):
//! - numbers: long values are 5 bytes of 7 bits, most significant first; short values are 2 bytes of 7 bits;
//! - a job is a header (process start, bounds, a table of layers), each layer's settings and cuts, then the file
//!   checksum (the sum of every byte before it is scrambled) and 0xD7;
//! - scrambling ("swizzle"): each byte b → ((b & 0x7E) | b >> 7 | b << 7) ^ key, + 1, with key 0x88 by default;
//!   a network packet starts with the 16-bit sum of its scrambled bytes;
//! - network: the controller listens on UDP 50200 and answers on 40200. Its one-byte answers are scrambled too:
//!   0xCC accepted (0xC6 on the wire), 0xCD and 0xCF not accepted, send again.
//!
//! Not yet tested on a real controller.

use crate::lang::{tr, tf};
use crate::geom::{BBox, P2};
use crate::gcode::{Axes, Device, Job};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const SWIZZLE_KEY: u8 = 136; // 0x88
pub const PORT_TO_LASER: u16 = 50200;
pub const PORT_FROM_LASER: u16 = 40200;
/// Power % → Ruida's 14-bit power value (0..16383).
pub const POWER_SCALE: f64 = 163.83;
/// Largest network packet payload.
const PACKET: usize = 1000;

// One-byte answers and messages, unscrambled.
const ACK: u8 = 0xCC;
const ERR: u8 = 0xCD;
const ENQ: u8 = 0xCE;
const NAK: u8 = 0xCF;

const STOP: [u8; 2] = [0xD8, 0x01];
const PAUSE: [u8; 2] = [0xD8, 0x02];
const RESUME: [u8; 2] = [0xD8, 0x03];
const HOME: [u8; 2] = [0xD8, 0x2A];

fn long(out: &mut Vec<u8>, v: i64) {
    let v = v as u32;
    out.extend([((v >> 28) & 0x0f) as u8, ((v >> 21) & 0x7f) as u8, ((v >> 14) & 0x7f) as u8, ((v >> 7) & 0x7f) as u8, (v & 0x7f) as u8]);
}

fn short(out: &mut Vec<u8>, v: u16) {
    out.extend([((v >> 7) & 0x7f) as u8, (v & 0x7f) as u8]);
}

fn swizzle_byte(b: u8) -> u8 {
    let s = (b & 0x7e) | (b >> 7) | (b << 7);
    (s ^ SWIZZLE_KEY).wrapping_add(1)
}

fn unswizzle_byte(b: u8) -> u8 {
    let s = b.wrapping_sub(1) ^ SWIZZLE_KEY;
    (s & 0x7e) | (s >> 7) | (s << 7)
}

pub fn swizzle(data: &[u8]) -> Vec<u8> {
    data.iter().map(|b| swizzle_byte(*b)).collect()
}

/// Ruida commands, kept apart so that a network packet never splits one.
#[derive(Default)]
struct Commands(Vec<Vec<u8>>);

impl Commands {
    fn raw(&mut self, b: &[u8]) {
        self.0.push(b.to_vec());
    }
    /// A command followed by long numbers.
    fn longs(&mut self, b: &[u8], v: &[i64]) {
        let mut c = b.to_vec();
        v.iter().for_each(|v| long(&mut c, *v));
        self.0.push(c);
    }
    /// A command followed by short numbers.
    fn shorts(&mut self, b: &[u8], v: &[u16]) {
        let mut c = b.to_vec();
        v.iter().for_each(|v| short(&mut c, *v));
        self.0.push(c);
    }
    fn sum(&self) -> i64 {
        self.0.iter().flatten().map(|b| *b as i64).sum()
    }
}

fn um(v: f64) -> i64 {
    (v * 1000.0).round() as i64
}

/// Power 0..1 as Ruida's 14-bit value.
fn power_value(p: f32) -> u16 {
    (p as f64 * 100.0 * POWER_SCALE).round().clamp(0.0, 16383.0) as u16
}

/// One entry of the job's layer table.
struct Part {
    layer: usize,
    speed: f64,
    power: f32,
    bounds: BBox,
}

/// A place on the bed in the laser's µm. The controller counts from the corner the head homes to
/// (Settings → Origin), away from it on both axes.
fn place(p: P2, dev: &Device) -> [i64; 2] {
    let q = Axes::of(dev, false).to_laser(p);
    [um(q.x), um(q.y)]
}

/// Bounds as (lowest x and y, highest x and y) in the laser's µm.
fn corners(b: &BBox, dev: &Device) -> ([i64; 2], [i64; 2]) {
    if b.is_empty() {
        return ([0, 0], [0, 0]);
    }
    let (a, c) = (place(b.min, dev), place(b.max, dev));
    ([a[0].min(c[0]), a[1].min(c[1])], [a[0].max(c[0]), a[1].max(c[1])])
}

/// Everything before the first layer: process start, bounds and the layer table.
fn header(out: &mut Commands, parts: &[Part], dev: &Device) {
    let mut all = BBox::EMPTY;
    for p in parts {
        all = all.union(&p.bounds);
    }
    let (min, max) = corners(&all, dev);
    out.raw(&[0xD8, 0x10]); // positions count from the machine's zero
    out.raw(&[0xE6, 0x01]); // absolute coordinates
    out.raw(&[0xF0]);
    out.raw(&[0xF1, 0x02, 0x00]); // no block cutting
    out.raw(&[0xD8, 0x00]); // start process
    out.longs(&[0xE7, 0x06], &[0, 0]); // feed repeat
    out.raw(&[0xE7, 0x38, 0x00]); // no feed auto pause
    out.longs(&[0xE7, 0x03], &min);
    out.longs(&[0xE7, 0x07], &max);
    out.longs(&[0xE7, 0x50], &min);
    out.longs(&[0xE7, 0x51], &max);
    out.shorts(&[0xE7, 0x04], &[1, 1, 0, 0, 0, 0, 0]); // process repeat: once
    out.raw(&[0xE7, 0x05, 0x00]);
    for (i, p) in parts.iter().enumerate() {
        let n = i as u8;
        let v = power_value(p.power);
        let (min, max) = corners(&p.bounds, dev);
        out.longs(&[0xC9, 0x04, n], &[um(p.speed)]);
        // lowest and highest power, laser 1 and laser 2
        for c in [0x31, 0x32, 0x41, 0x42] {
            out.shorts(&[0xC6, c, n], &[v]);
        }
        let c = crate::model::layer_rgb(p.layer);
        out.longs(&[0xCA, 0x06, n], &[c[0] as i64 | (c[1] as i64) << 8 | (c[2] as i64) << 16]);
        out.raw(&[0xCA, 0x41, n, 0x00]); // work mode
        out.longs(&[0xE7, 0x52, n], &min);
        out.longs(&[0xE7, 0x53, n], &max);
        out.longs(&[0xE7, 0x61, n], &min);
        out.longs(&[0xE7, 0x62, n], &max);
    }
    out.raw(&[0xCA, 0x22, parts.len().saturating_sub(1) as u8]); // highest layer number
    for (cmd, axis) in [(0x54, 0), (0x54, 1), (0x55, 0), (0x55, 1)] {
        out.longs(&[0xE7, cmd, axis], &[0]); // pen and layer offsets
    }
    out.longs(&[0xF1, 0x03], &[0, 0]); // display offset
    out.longs(&[0xE7, 0x0A], &[0]); // feed info
    out.raw(&[0xEA, 0x00]); // array start
    out.raw(&[0xE7, 0x60, 0x00]);
    out.raw(&[0xE7, 0x0B, 0x00]);
    out.longs(&[0xE7, 0x13], &min);
    out.longs(&[0xE7, 0x17], &max);
    out.longs(&[0xE7, 0x23], &[0, 0]);
    out.raw(&[0xE7, 0x24, 0x00]);
    // one copy; the other numbers aren't documented, and are the ones MeerK40t sends (1123, -3328, 4, 3480)
    out.shorts(&[0xE7, 0x08], &[1, 1, 0, 1123, 13056, 4, 3480]);
}

/// The start of a layer's cuts.
fn layer_start(out: &mut Commands, n: usize, air: bool) {
    out.raw(&[0xCA, 0x02, n as u8]);
    out.raw(&[0xCA, 0x01, 0x10]); // laser device 0
    out.raw(&[0xCA, 0x01, if air { 0x13 } else { 0x12 }]);
}

/// A layer's speed is known: no beam delays, tube on.
fn layer_settings(out: &mut Commands, speed: f64, power: f32) {
    out.longs(&[0xC9, 0x02], &[um(speed)]);
    out.longs(&[0xC6, 0x12], &[0]); // laser on delay
    out.longs(&[0xC6, 0x13], &[0]); // laser off delay
    set_power(out, power);
    out.raw(&[0xCA, 0x03, 0x01]);
}

fn set_power(out: &mut Commands, power: f32) {
    for c in [0x01, 0x02, 0x21, 0x22] {
        out.shorts(&[0xC6, c], &[power_value(power)]);
    }
}

fn layer_end(out: &mut Commands) {
    out.raw(&[0xE7, 0x00]);
    out.raw(&[0xCA, 0x01, 0x00]);
    out.raw(&[0xCA, 0x01, 0x30]);
}

fn tail(out: &mut Commands) {
    // the checksum counts the end byte, but not itself
    let sum = out.sum() + 0xD7;
    out.longs(&[0xE5, 0x05], &[sum]);
    out.raw(&[0xD7]);
}

/// Nothing in this job fires the laser.
pub fn is_empty(job: &Job) -> bool {
    job.moves.iter().all(|m| m.power <= 0.0)
}

/// The job as Ruida commands (not yet scrambled). Coordinates and speeds are in µm and µm/s.
fn job_commands(job: &Job, dev: &Device) -> Commands {
    let mut parts: Vec<Part> = Vec::new();
    for m in job.moves.iter().filter(|m| m.power > 0.0) {
        let i = parts.iter().position(|p| p.layer == m.layer).unwrap_or_else(|| {
            parts.push(Part { layer: m.layer, speed: m.speed, power: 0.0, bounds: BBox::EMPTY });
            parts.len() - 1
        });
        let p = &mut parts[i];
        p.speed = p.speed.max(m.speed);
        p.power = p.power.max(m.power);
        p.bounds.add(m.from);
        p.bounds.add(m.to);
    }
    let mut out = Commands::default();
    header(&mut out, &parts, dev);
    let xy = |p: P2| place(p, dev);
    let (mut speed, mut power) = (-1.0f64, 0u16);
    let mut open: Option<usize> = None;
    let mut at: Option<P2> = None;
    // the next burn after each move: travel belongs to the layer it leads to
    let mut next: Vec<Option<usize>> = vec![None; job.moves.len()];
    let mut burn = None;
    for (i, m) in job.moves.iter().enumerate().rev() {
        if m.power > 0.0 {
            burn = Some(i);
        }
        next[i] = burn;
    }
    for (m, next) in job.moves.iter().zip(next) {
        if let Some(b) = next.map(|i| &job.moves[i]) {
            let n = parts.iter().position(|p| p.layer == b.layer).unwrap_or(0);
            if open != Some(n) {
                if open.is_some() {
                    layer_end(&mut out);
                }
                layer_start(&mut out, n, job.air.contains(&b.layer));
                layer_settings(&mut out, b.speed, b.power);
                (speed, power) = (b.speed, power_value(b.power));
                open = Some(n);
            }
        }
        if m.power <= 0.0 {
            out.longs(&[0x88], &xy(m.to));
            at = Some(m.to);
            continue;
        }
        if at.map(|p| p.dist(m.from) > 1e-6).unwrap_or(true) {
            out.longs(&[0x88], &xy(m.from));
        }
        if (m.speed - speed).abs() > 1e-9 {
            out.longs(&[0xC9, 0x02], &[um(m.speed)]);
            speed = m.speed;
        }
        if power_value(m.power) != power {
            set_power(&mut out, m.power);
            power = power_value(m.power);
        }
        out.longs(&[0xA8], &xy(m.to));
        at = Some(m.to);
    }
    layer_end(&mut out);
    tail(&mut out);
    out
}

/// A job that goes once around what `job` burns, with travel moves only: no cut command, and power 0.
fn frame_commands(job: &Job, dev: &Device) -> Commands {
    let mut b = BBox::EMPTY;
    for m in job.moves.iter().filter(|m| m.power > 0.0) {
        b.add(m.from);
        b.add(m.to);
    }
    let mut out = Commands::default();
    header(&mut out, &[Part { layer: 0, speed: dev.rapid_speed, power: 0.0, bounds: b }], dev);
    layer_start(&mut out, 0, false);
    out.longs(&[0xC9, 0x02], &[um(dev.rapid_speed)]);
    set_power(&mut out, 0.0);
    if !b.is_empty() {
        let ([x0, y0], [x1, y1]) = corners(&b, dev);
        for p in [[x0, y0], [x1, y0], [x1, y1], [x0, y1], [x0, y0]] {
            out.longs(&[0x88], &p);
        }
    }
    layer_end(&mut out);
    tail(&mut out);
    out
}

/// An .rd file: the scrambled job.
pub fn rd_file(job: &Job, dev: &Device) -> Vec<u8> {
    swizzle(&job_commands(job, dev).0.concat())
}

/// One network packet: 16-bit sum of the scrambled payload, then the payload.
fn packet(data: &[u8]) -> Vec<u8> {
    let c = swizzle(data);
    let sum: u16 = c.iter().fold(0u16, |s, b| s.wrapping_add(*b as u16));
    let mut p = vec![(sum >> 8) as u8, sum as u8];
    p.extend(c);
    p
}

/// Network packets of whole commands.
fn packets(cmds: &Commands) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    let mut data: Vec<u8> = Vec::new();
    for c in &cmds.0 {
        if !data.is_empty() && data.len() + c.len() > PACKET {
            out.push(packet(&data));
            data.clear();
        }
        data.extend(c);
    }
    if !data.is_empty() {
        out.push(packet(&data));
    }
    out
}

/// What the Laser panel can ask of a transfer that is under way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    Pause = 1,
    Resume = 2,
    Stop = 3,
}

/// What the laser says it's doing (over USB).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Idle,
    Running,
    Paused,
    Moving,
}

/// The laser's state and the head's position, in the laser's own numbers (mm).
#[derive(Clone, Debug, PartialEq)]
pub struct Live {
    pub state: State,
    pub x: f64,
    pub y: f64,
}

/// A conversation with the controller in the background.
#[derive(Default)]
pub struct Running {
    /// The outcome, once it's over.
    pub result: Mutex<Option<Result<String, String>>>,
    /// How much has been sent, 0..1000.
    pub progress: AtomicU32,
    /// An `Ask` waiting to be passed on, or 0.
    ask: AtomicU8,
    /// The laser has all of it and would finish without BurnCraft, which only follows it now (over USB).
    pub sent: AtomicBool,
    /// It was paused from here.
    held: AtomicBool,
    pub live: Mutex<Option<Live>>,
}

impl Running {
    /// Pass a request on to this conversation. False when it's already over: send it on its own then.
    pub fn ask(&self, a: Ask) -> bool {
        // holding `result` keeps the conversation from ending in between, which would lose a Stop
        let Ok(r) = self.result.lock() else { return false };
        if r.is_some() {
            return false;
        }
        // a Stop is never replaced by a later Pause
        if self.ask.load(Ordering::SeqCst) != Ask::Stop as u8 {
            self.ask.store(a as u8, Ordering::SeqCst);
        }
        true
    }
    pub fn over(&self) -> bool {
        self.result.lock().map(|r| r.is_some()).unwrap_or(true)
    }
}

/// What to send.
struct Talk {
    packets: Vec<Vec<u8>>,
    /// Check that the controller answers before sending any of it.
    greet: bool,
    /// How long to wait for the answer to a packet.
    wait: Duration,
    /// Said when it's sent.
    done: String,
    /// Said when the laser has finished it, where that can be seen (over USB).
    end: String,
    kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// Something to burn or trace.
    Job,
    Home,
    /// Pause or Resume.
    Ask,
}

/// Send a job; the laser starts burning it.
pub fn send(job: &Job, dev: &Device) -> Arc<Running> {
    start(dev, Talk { packets: packets(&job_commands(job, dev)), greet: true, wait: ANSWER, done: tf!("Job sent to the Ruida controller at {0}", 0 = dev.ip.trim()), end: tr("The laser has finished the job").into(), kind: Kind::Job })
}

/// Trace around the job with the laser off.
pub fn frame(job: &Job, dev: &Device) -> Arc<Running> {
    start(dev, Talk { packets: packets(&frame_commands(job, dev)), greet: true, wait: ANSWER, done: tr("Frame sent to the Ruida controller").into(), end: tr("Frame finished").into(), kind: Kind::Job })
}

pub fn home(dev: &Device) -> Arc<Running> {
    // the controller may not answer until the head is home
    start(dev, Talk { packets: vec![packet(&HOME)], greet: true, wait: Duration::from_secs(40), done: tr("Ruida laser homed").into(), end: tr("Ruida laser homed").into(), kind: Kind::Home })
}

pub fn pause(dev: &Device) -> Arc<Running> {
    start(dev, Talk { packets: vec![packet(&PAUSE)], greet: false, wait: ANSWER, done: tr("Ruida job paused").into(), end: String::new(), kind: Kind::Ask })
}

pub fn resume(dev: &Device) -> Arc<Running> {
    start(dev, Talk { packets: vec![packet(&RESUME)], greet: false, wait: ANSWER, done: tr("Ruida job resumed").into(), end: String::new(), kind: Kind::Ask })
}

pub fn stop(dev: &Device) -> Arc<Running> {
    // no packets: only the Stop
    let r = Arc::new(Running::default());
    r.ask(Ask::Stop);
    start_as(r, dev, Talk { packets: Vec::new(), greet: false, wait: ANSWER, done: String::new(), end: String::new(), kind: Kind::Ask })
}

const ANSWER: Duration = Duration::from_secs(8);

fn start(dev: &Device, talk: Talk) -> Arc<Running> {
    start_as(Arc::new(Running::default()), dev, talk)
}

#[cfg(target_arch = "wasm32")]
fn start_as(run: Arc<Running>, _dev: &Device, talk: Talk) -> Arc<Running> {
    let _ = (talk.packets, talk.greet, talk.wait, talk.done, talk.end, talk.kind);
    *run.result.lock().unwrap() = Some(Err(tr("Network lasers can't be reached from the browser.").into()));
    run
}

#[cfg(not(target_arch = "wasm32"))]
fn start_as(run: Arc<Running>, dev: &Device, talk: Talk) -> Arc<Running> {
    let r = run.clone();
    if dev.ruida_usb {
        let port = dev.port.clone();
        std::thread::spawn(move || usb::converse(usb::open(&port), &talk, &r));
        return run;
    }
    let ip = dev.ip.trim().to_string();
    std::thread::spawn(move || {
        let sock = net::open(&ip, PORT_TO_LASER, PORT_FROM_LASER);
        net::converse(sock, &talk, &r);
    });
    run
}

#[cfg(not(target_arch = "wasm32"))]
const AT_THE_PANEL: &str = "If the laser is moving, stop it with the Stop button on its own panel or its emergency stop.";

#[cfg(not(target_arch = "wasm32"))]
mod net {
    use super::*;
    use std::net::{SocketAddr, ToSocketAddrs, UdpSocket};
    use std::time::Instant;

    pub struct Wire {
        sock: UdpSocket,
        to: SocketAddr,
    }

    const TICK: Duration = Duration::from_millis(50);

    pub fn open(ip: &str, port: u16, from: u16) -> Result<Wire, String> {
        let to = (ip, port).to_socket_addrs().map_err(|e| tf!("can't find {ip}: {e}", ip = ip, e = e))?.find(|a| a.is_ipv4()).ok_or_else(|| tf!("can't find {ip}", ip = ip))?;
        let sock = UdpSocket::bind(("0.0.0.0", from)).map_err(|e| tf!("can't open UDP port {from} (is another laser program running?): {e}", from = from, e = e))?;
        sock.set_read_timeout(Some(TICK)).map_err(|e| e.to_string())?;
        Ok(Wire { sock, to })
    }

    impl Wire {
        fn send(&self, p: &[u8]) -> Result<(), String> {
            self.sock.send_to(p, self.to).map(|_| ()).map_err(|e| tf!("couldn't reach {0}: {e}", 0 = self.to.ip(), e = e))
        }
        /// A one-byte answer from the controller, waiting a moment for it.
        fn answer(&self) -> Option<u8> {
            let mut buf = [0u8; 1024];
            match self.sock.recv_from(&mut buf) {
                Ok((1, from)) if from.ip() == self.to.ip() => Some(unswizzle_byte(buf[0])),
                Ok(_) => None,
                Err(e) => {
                    // Windows reports an unreachable port at once: don't spin on it
                    if !matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) {
                        std::thread::sleep(TICK);
                    }
                    None
                }
            }
        }
    }

    fn asked(run: &Running) -> u8 {
        run.ask.load(Ordering::SeqCst)
    }

    /// Take a request to carry it out, unless another (a Stop) has just replaced it.
    fn take(run: &Running, a: Ask) -> bool {
        run.ask.compare_exchange(a as u8, 0, Ordering::SeqCst, Ordering::SeqCst).is_ok()
    }

    enum End {
        Done,
        /// Stop was pressed; `owed` answers to earlier packets may still arrive.
        Stop { owed: usize },
    }

    /// Carry the conversation out, and any Pause, Resume or Stop asked for on the way.
    pub fn converse(wire: Result<Wire, String>, talk: &Talk, run: &Running) {
        let wire = match wire {
            Ok(w) => w,
            Err(e) => {
                let e = if asked(run) == Ask::Stop as u8 { tf!("{e}. The Stop was not sent. {AT_THE_PANEL}", e = e, AT_THE_PANEL = AT_THE_PANEL) } else { e };
                if let Ok(mut g) = run.result.lock() {
                    *g = Some(Err(e));
                }
                return;
            }
        };
        let mut stopped = false;
        let mut result = match transfer(&wire, talk, run) {
            Ok(End::Done) => Ok(talk.done.clone()),
            Ok(End::Stop { owed }) => {
                stopped = true;
                send_stop(&wire, owed)
            }
            Err(e) => Err(e),
        };
        // a request that came in at the very end is still carried out
        loop {
            let Ok(mut g) = run.result.lock() else { return };
            let a = run.ask.swap(0, Ordering::SeqCst);
            if a == 0 || stopped {
                drop(wire); // frees the port for the next conversation
                *g = Some(result);
                return;
            }
            drop(g);
            if a == Ask::Stop as u8 {
                stopped = true;
                result = send_stop(&wire, 1);
            } else if result.is_ok() {
                result = pass_on(&wire, a);
            }
        }
    }

    fn transfer(wire: &Wire, talk: &Talk, run: &Running) -> Result<End, String> {
        let stop = |owed| Ok(End::Stop { owed });
        if asked(run) == Ask::Stop as u8 {
            return stop(0);
        }
        if talk.greet {
            let mut met = false;
            for _ in 0..4 {
                wire.send(&packet(&[ENQ]))?;
                let until = Instant::now() + Duration::from_secs(1);
                while !met && Instant::now() < until {
                    if asked(run) == Ask::Stop as u8 {
                        return stop(1);
                    }
                    met = wire.answer() == Some(ACK);
                }
                if met {
                    break;
                }
            }
            if !met {
                return Err(tf!("no answer from a Ruida controller at {0}. Nothing was sent. Check the address and that the laser is on.", 0 = wire.to.ip()));
            }
            // drop answers left over from before
            let quiet = Instant::now() + TICK * 4;
            while Instant::now() < quiet {
                wire.answer();
            }
        }
        let n = talk.packets.len();
        for (i, p) in talk.packets.iter().enumerate() {
            wire.send(p)?;
            let mut until = Instant::now() + talk.wait;
            let mut again = 0;
            loop {
                if asked(run) == Ask::Stop as u8 {
                    return stop(1);
                }
                match wire.answer() {
                    Some(ACK) => break,
                    // it arrived damaged and wasn't used, so sending it again is safe
                    Some(ERR | NAK) if again < 5 => {
                        again += 1;
                        wire.send(p)?;
                        until = Instant::now() + talk.wait;
                    }
                    Some(ERR | NAK) => return Err(give_up(wire, i, n, tr("kept refusing"))),
                    _ => {}
                }
                // no answer: the packet may still have been taken, and sending it twice could burn it twice
                if Instant::now() > until {
                    return Err(give_up(wire, i, n, tr("didn't answer")));
                }
            }
            run.progress.store(((i + 1) * 1000 / n) as u32, Ordering::Relaxed);
            // the laser may have been paused at its own panel
            if take(run, Ask::Resume) {
                pass_on(wire, Ask::Resume as u8)?;
            }
            // pause between packets, and send no more until Resume
            if i + 1 < n && take(run, Ask::Pause) {
                pass_on(wire, Ask::Pause as u8)?;
                loop {
                    if asked(run) == Ask::Stop as u8 {
                        return stop(0);
                    }
                    if take(run, Ask::Resume) {
                        pass_on(wire, Ask::Resume as u8)?;
                        break;
                    }
                    std::thread::sleep(TICK);
                }
            }
        }
        Ok(End::Done)
    }

    /// The rest of a job can't be sent: don't leave the laser burning half of it.
    fn give_up(wire: &Wire, i: usize, n: usize, what: &str) -> String {
        let end = if n == 1 {
            String::new()
        } else if send_stop(wire, 1).is_ok() {
            tr(" The job was stopped.").into()
        } else {
            tf!(" The laser didn't confirm the Stop either. {AT_THE_PANEL}", AT_THE_PANEL = AT_THE_PANEL)
        };
        tf!("the laser at {0} {what} packet {1} of {n}.{end}", 0 = wire.to.ip(), what = what, 1 = i + 1, n = n, end = end)
    }

    fn wait_ack(wire: &Wire, t: Duration) -> bool {
        let until = Instant::now() + t;
        while Instant::now() < until {
            if wire.answer() == Some(ACK) {
                return true;
            }
        }
        false
    }

    fn pass_on(wire: &Wire, a: u8) -> Result<String, String> {
        let (cmd, what) = if a == Ask::Pause as u8 { (PAUSE, "Pause") } else { (RESUME, "Resume") };
        wire.send(&packet(&cmd))?;
        if wait_ack(wire, Duration::from_secs(4)) {
            Ok(tf!("Ruida: {what} sent", what = what))
        } else {
            Err(tf!("the laser didn't answer to {what}. {AT_THE_PANEL}", what = what, AT_THE_PANEL = AT_THE_PANEL))
        }
    }

    /// Stop the laser. `owed` answers to earlier packets may arrive first and don't count as the Stop's.
    fn send_stop(wire: &Wire, owed: usize) -> Result<String, String> {
        let mut acks = 0;
        // stopping twice does no harm, so ask until it's certain
        for _ in 0..4 + owed {
            if wire.send(&packet(&STOP)).is_ok() && wait_ack(wire, Duration::from_millis(700)) {
                acks += 1;
                if acks > owed {
                    return Ok(tr("Ruida laser stopped").into());
                }
            }
        }
        Err(tf!("the laser didn't confirm the Stop. {AT_THE_PANEL}", AT_THE_PANEL = AT_THE_PANEL))
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::sync::mpsc::{channel, Receiver};

        const OK: u8 = 0xC6; // as the controller sends it

        /// A pretend controller. `reply` gets each packet's number and its unscrambled bytes, and gives the raw
        /// answer (or none). Everything received is passed back.
        fn fake(reply: impl Fn(usize, &[u8]) -> Option<u8> + Send + 'static) -> (Wire, Receiver<Vec<u8>>) {
            let laser = UdpSocket::bind("127.0.0.1:0").unwrap();
            laser.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
            let wire = open("127.0.0.1", laser.local_addr().unwrap().port(), 0).unwrap();
            let (tx, rx) = channel();
            std::thread::spawn(move || {
                let mut buf = [0u8; 2048];
                let mut i = 0;
                while let Ok((k, from)) = laser.recv_from(&mut buf) {
                    let sum: u16 = buf[2..k].iter().fold(0, |s, b| s.wrapping_add(*b as u16));
                    assert_eq!([buf[0], buf[1]], sum.to_be_bytes());
                    let data: Vec<u8> = buf[2..k].iter().map(|b| unswizzle_byte(*b)).collect();
                    let r = reply(i, &data);
                    i += 1;
                    if tx.send(data).is_err() {
                        return;
                    }
                    if let Some(r) = r {
                        laser.send_to(&[r], from).unwrap();
                    }
                }
            });
            (wire, rx)
        }

        fn talk(n: u8, greet: bool) -> Talk {
            Talk { packets: (0..n).map(|i| packet(&[0xCA, 0x02, i])).collect(), greet, wait: Duration::from_millis(400), done: "done".into(), end: String::new(), kind: Kind::Job }
        }

        fn outcome(run: &Running) -> Result<String, String> {
            run.result.lock().unwrap().clone().unwrap()
        }

        #[test]
        fn a_job_is_sent_when_the_controller_says_ok() {
            let (w, rx) = fake(|_, _| Some(OK));
            let run = Running::default();
            converse(Ok(w), &talk(3, true), &run);
            assert_eq!(outcome(&run), Ok("done".into()));
            assert_eq!(run.progress.load(Ordering::Relaxed), 1000);
            let got: Vec<_> = rx.try_iter().collect();
            assert_eq!(got, vec![vec![ENQ], vec![0xCA, 2, 0], vec![0xCA, 2, 1], vec![0xCA, 2, 2]]);
        }

        #[test]
        fn nothing_is_sent_to_a_laser_that_does_not_answer() {
            let (w, rx) = fake(|_, _| None);
            let run = Running::default();
            converse(Ok(w), &talk(2, true), &run);
            assert!(outcome(&run).unwrap_err().contains("Nothing was sent"));
            assert!(rx.try_iter().all(|d| d == [ENQ]));
        }

        #[test]
        fn a_refused_packet_is_sent_again_but_an_unanswered_one_is_not() {
            // 0x46 on the wire: arrived damaged
            assert_eq!(unswizzle_byte(0x46), ERR);
            let (w, rx) = fake(|i, _| Some(if i == 0 { 0x46 } else { OK }));
            let run = Running::default();
            converse(Ok(w), &talk(1, false), &run);
            assert!(outcome(&run).is_ok());
            assert_eq!(rx.try_iter().count(), 2);

            // the second packet's answer is lost: it isn't repeated, and the job is stopped
            let (w, rx) = fake(|_, d| (d != [0xCA, 2, 1]).then_some(OK));
            let run = Running::default();
            converse(Ok(w), &talk(3, false), &run);
            assert!(outcome(&run).unwrap_err().contains("The job was stopped"));
            let got: Vec<_> = rx.try_iter().collect();
            assert_eq!(got[..2], [vec![0xCA, 2, 0], vec![0xCA, 2, 1]]);
            assert!(got.len() > 2 && got[2..].iter().all(|d| *d == STOP), "{got:?}");
        }

        #[test]
        fn stop_reaches_the_laser_in_the_middle_of_a_job() {
            // the controller goes quiet at the third packet, as when its memory is full
            let (w, rx) = fake(|_, d| (d != [0xCA, 2, 2]).then_some(OK));
            let run = Arc::new(Running::default());
            let r = run.clone();
            let mut t = talk(50, false);
            t.wait = Duration::from_secs(15);
            let h = std::thread::spawn(move || converse(Ok(w), &t, &r));
            while rx.recv().unwrap() != [0xCA, 2, 2] {}
            let from = Instant::now();
            assert!(run.ask(Ask::Stop));
            assert!(run.ask(Ask::Pause), "still running");
            h.join().unwrap();
            assert!(from.elapsed() < Duration::from_secs(5));
            assert_eq!(outcome(&run), Ok(tr("Ruida laser stopped").into()));
            assert!(rx.try_iter().all(|d| d == STOP), "nothing but Stop after Stop");
            assert!(!run.ask(Ask::Stop), "over: the app sends the Stop on its own");
        }

        #[test]
        fn a_late_answer_is_not_taken_for_the_stop() {
            // one answer arrives for something sent before, none for the Stop
            let (w, _rx) = fake(|i, _| (i == 0).then_some(OK));
            assert!(send_stop(&w, 1).is_err());
        }

        #[test]
        fn pause_holds_the_rest_until_resume() {
            let (w, rx) = fake(|_, _| Some(OK));
            let run = Arc::new(Running::default());
            run.ask(Ask::Pause);
            let r = run.clone();
            let h = std::thread::spawn(move || converse(Ok(w), &talk(3, false), &r));
            assert_eq!(rx.recv().unwrap(), [0xCA, 2, 0]);
            assert_eq!(rx.recv().unwrap(), PAUSE);
            assert!(rx.recv_timeout(Duration::from_millis(400)).is_err(), "nothing while paused");
            assert!(run.ask(Ask::Resume));
            h.join().unwrap();
            assert_eq!(rx.try_iter().collect::<Vec<_>>(), vec![RESUME.to_vec(), vec![0xCA, 2, 1], vec![0xCA, 2, 2]]);
        }
    }
}

/// The laser's USB cable: an ordinary serial port (an FTDI adapter in the controller). The same scrambled commands
/// as over the network, but without sums, and nothing is confirmed. Only questions are answered, so BurnCraft asks
/// for the status to know that a job arrived, runs and has ended. (As MeerK40t's `usb_transport.py` describes it.)
#[cfg(not(target_arch = "wasm32"))]
mod usb {
    use super::*;
    use std::io::{ErrorKind, Read, Write};
    use std::time::Instant;

    // places in the controller's memory
    const STATUS: [u8; 2] = [0x04, 0x00];
    const POS_X: [u8; 2] = [0x04, 0x21];
    const POS_Y: [u8; 2] = [0x04, 0x31];
    // bits of the status. (0x2 isn't used: some say it means paused, others that a part is finished. Taking it for
    // "busy" could keep a laser from ever getting its next job.)
    const RUNNING: i64 = 0x1;
    const MOVING: i64 = 0x0100_0000;

    const TICK: Duration = Duration::from_millis(50);
    /// Between two looks at the laser.
    const LOOK: Duration = Duration::from_millis(250);
    const REPLY: Duration = Duration::from_millis(700);
    /// The controller takes no more data for this long: something is wrong. (Its memory fills up in long jobs, and
    /// has room again as the laser burns.)
    const STUCK: Duration = Duration::from_secs(60);

    pub struct Wire {
        port: Box<dyn serialport::SerialPort>,
        name: String,
    }

    enum End {
        Done(String),
        /// Stop was pressed; `halfway` through sending a job.
        Stop { halfway: bool },
    }

    pub fn open(name: &str) -> Result<Wire, String> {
        let mut port = serialport::new(name, 115_200).flow_control(serialport::FlowControl::Hardware).timeout(TICK).open().map_err(|e| {
            let hint = if cfg!(target_os = "linux") { tr(" On Linux your user may need to be in the dialout group.") } else { "" };
            tf!("can't open {name}: {e}. Check that the laser is on, its USB cable is plugged in and no other laser program is running.{hint}", name = name, e = e, hint = hint)
        })?;
        let _ = port.write_data_terminal_ready(true);
        Ok(Wire { port, name: name.into() })
    }

    fn asked(run: &Running) -> u8 {
        run.ask.load(Ordering::SeqCst)
    }

    fn take(run: &Running, a: Ask) -> bool {
        run.ask.compare_exchange(a as u8, 0, Ordering::SeqCst, Ordering::SeqCst).is_ok()
    }

    fn passing(e: &std::io::Error) -> bool {
        matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::Interrupted | ErrorKind::WouldBlock)
    }

    impl Wire {
        #[cfg(test)]
        pub fn on(port: Box<dyn serialport::SerialPort>) -> Wire {
            Wire { port, name: "test".into() }
        }

        fn lost(&self, e: std::io::Error) -> String {
            tf!("the USB connection was lost ({e}). {AT_THE_PANEL}", e = e, AT_THE_PANEL = AT_THE_PANEL)
        }

        /// Send whole commands. A piece is always finished once begun, or a Stop after it would be lost inside a
        /// half-sent command; `hurry` says when to give up sooner.
        fn send(&mut self, plain: &[u8], hurry: impl Fn() -> bool) -> Result<(), String> {
            let data = swizzle(plain);
            let (mut i, mut since) = (0, Instant::now());
            while i < data.len() {
                match self.port.write(&data[i..]) {
                    Ok(0) => std::thread::sleep(TICK),
                    Ok(n) => {
                        i += n;
                        since = Instant::now();
                    }
                    Err(e) if passing(&e) => {}
                    Err(e) => return Err(self.lost(e)),
                }
                if since.elapsed() > if hurry() { Duration::from_secs(3) } else { STUCK } {
                    return Err(tf!("the laser stopped taking data. {AT_THE_PANEL}", AT_THE_PANEL = AT_THE_PANEL));
                }
            }
            Ok(())
        }

        fn tell(&mut self, plain: &[u8]) -> Result<(), String> {
            self.send(plain, || true)
        }

        /// Read a number from the controller's memory. None: no answer in time.
        fn read(&mut self, place: [u8; 2]) -> Result<Option<i64>, String> {
            let _ = self.port.clear(serialport::ClearBuffer::Input);
            self.tell(&[0xDA, 0x00, place[0], place[1]])?;
            let head = [0xDA, 0x01, place[0], place[1]];
            let until = Instant::now() + REPLY;
            let mut got: Vec<u8> = Vec::new();
            let mut buf = [0u8; 256];
            while Instant::now() < until {
                match self.port.read(&mut buf) {
                    Ok(n) => got.extend(buf[..n].iter().map(|b| unswizzle_byte(*b))),
                    Err(e) if passing(&e) => {}
                    Err(e) => return Err(self.lost(e)),
                }
                if let Some(v) = got.windows(9).find(|w| w[..4] == head) {
                    let n = v[4..].iter().fold(0i64, |a, b| a << 7 | (*b & 0x7f) as i64);
                    // 35 bits, negative numbers in two's complement
                    return Ok(Some(if n >> 34 != 0 { n - (1 << 35) } else { n }));
                }
            }
            Ok(None)
        }

        /// Ask for the status, and show it with the head's position.
        fn look(&mut self, run: &Running) -> Result<Option<i64>, String> {
            let Some(status) = self.read(STATUS)? else { return Ok(None) };
            if let (Some(x), Some(y)) = (self.read(POS_X)?, self.read(POS_Y)?) {
                let state = if run.held.load(Ordering::SeqCst) {
                    State::Paused
                } else if status & RUNNING != 0 {
                    State::Running
                } else if status & MOVING != 0 {
                    State::Moving
                } else {
                    State::Idle
                };
                if let Ok(mut l) = run.live.lock() {
                    *l = Some(Live { state, x: x as f64 / 1000.0, y: y as f64 / 1000.0 });
                }
            }
            Ok(Some(status))
        }
    }

    /// Carry the conversation out, and any Pause, Resume or Stop asked for on the way.
    pub fn converse(wire: Result<Wire, String>, talk: &Talk, run: &Running) {
        let mut wire = match wire {
            Ok(w) => w,
            Err(e) => {
                let e = if asked(run) == Ask::Stop as u8 { tf!("{e}. The Stop was not sent. {AT_THE_PANEL}", e = e.trim_end_matches('.'), AT_THE_PANEL = AT_THE_PANEL) } else { e };
                if let Ok(mut g) = run.result.lock() {
                    *g = Some(Err(e));
                }
                return;
            }
        };
        let mut stopped = false;
        let mut result = match transfer(&mut wire, talk, run) {
            Ok(End::Done(m)) => Ok(m),
            Ok(End::Stop { halfway }) => {
                stopped = true;
                send_stop(&mut wire, halfway)
            }
            Err(e) => Err(e),
        };
        // a request that came in at the very end is still carried out
        loop {
            let Ok(mut g) = run.result.lock() else { return };
            let a = run.ask.swap(0, Ordering::SeqCst);
            if a == 0 || stopped {
                // free the port for the next conversation first, unless closing it could wait on a stuck laser
                if result.is_ok() {
                    drop(wire);
                    *g = Some(result);
                } else {
                    *g = Some(result);
                    drop(g);
                    drop(wire);
                }
                return;
            }
            drop(g);
            if a == Ask::Stop as u8 {
                stopped = true;
                result = send_stop(&mut wire, false);
            } else if result.is_ok() {
                result = pass_on(&mut wire, a);
            }
        }
    }

    fn transfer(wire: &mut Wire, talk: &Talk, run: &Running) -> Result<End, String> {
        let stop = |halfway| Ok(End::Stop { halfway });
        if asked(run) == Ask::Stop as u8 {
            return stop(false);
        }
        if talk.kind == Kind::Ask {
            for p in &talk.packets {
                wire.tell(&plain(p))?;
            }
            return match wire.read(STATUS)? {
                Some(_) => Ok(End::Done(talk.done.clone())),
                None => Err(tf!("the laser didn't answer. {AT_THE_PANEL}", AT_THE_PANEL = AT_THE_PANEL)),
            };
        }
        // is there a Ruida, and is it free?
        let mut status = None;
        for _ in 0..4 {
            status = wire.look(run)?;
            if asked(run) == Ask::Stop as u8 {
                return stop(false);
            }
            if status.is_some() {
                break;
            }
        }
        match status {
            None => return Err(tf!("no answer from a Ruida controller on {0}. Nothing was sent. Check that this is the right port and that the laser is on.", 0 = wire.name)),
            Some(s) if s & RUNNING != 0 => return Err(tr("the laser is still running a job, so nothing was sent.").into()),
            _ => {}
        }
        let n = talk.packets.len();
        for (i, p) in talk.packets.iter().enumerate() {
            wire.send(&plain(p), || asked(run) == Ask::Stop as u8)?;
            run.progress.store(((i + 1) * 1000 / n) as u32, Ordering::Relaxed);
            let more = i + 1 < n;
            if asked(run) == Ask::Stop as u8 {
                return stop(more);
            }
            // no questions in the middle of a job: these are sent without checking
            if take(run, Ask::Resume) {
                wire.tell(&RESUME)?;
            }
            if more && take(run, Ask::Pause) {
                wire.tell(&PAUSE)?;
                loop {
                    if asked(run) == Ask::Stop as u8 {
                        return stop(true);
                    }
                    if take(run, Ask::Resume) {
                        wire.tell(&RESUME)?;
                        break;
                    }
                    std::thread::sleep(TICK);
                }
            }
        }
        // all of it is in the laser, which finishes it by itself from here
        run.sent.store(true, Ordering::SeqCst);
        watch(wire, talk, run)
    }

    /// Follow what was sent until the laser has finished it.
    fn watch(wire: &mut Wire, talk: &Talk, run: &Running) -> Result<End, String> {
        let from = Instant::now();
        let busy = if talk.kind == Kind::Home { MOVING } else { RUNNING };
        // a controller that is homing doesn't answer
        let patience = Duration::from_secs(if talk.kind == Kind::Home { 90 } else { 15 });
        let (mut began, mut idle, mut heard) = (false, 0, Instant::now());
        loop {
            let next = Instant::now() + LOOK;
            if asked(run) == Ask::Stop as u8 {
                return Ok(End::Stop { halfway: false });
            }
            for (a, c) in [(Ask::Pause, PAUSE), (Ask::Resume, RESUME)] {
                if take(run, a) {
                    wire.tell(&c)?;
                    run.held.store(a == Ask::Pause, Ordering::SeqCst);
                }
            }
            match wire.look(run)? {
                Some(s) => {
                    heard = Instant::now();
                    began |= s & busy != 0;
                    // paused here: it isn't finished, whatever it says
                    idle = if s & busy == 0 && !run.held.load(Ordering::SeqCst) { idle + 1 } else { 0 };
                }
                None if heard.elapsed() > patience => return Err(tf!("the laser stopped answering, so BurnCraft can't tell whether it has finished. {AT_THE_PANEL}", AT_THE_PANEL = AT_THE_PANEL)),
                None => idle = 0,
            }
            if idle >= 2 {
                if began || (talk.kind == Kind::Home && from.elapsed() > Duration::from_millis(2500)) {
                    return Ok(End::Done(talk.end.clone()));
                }
                if from.elapsed() > Duration::from_secs(12) {
                    // very short, or waiting at its panel
                    return Ok(End::Done(tr("Sent to the laser, but BurnCraft didn't see it start. Look at the laser's own panel.").into()));
                }
            }
            std::thread::sleep(next.saturating_duration_since(Instant::now()));
        }
    }

    fn pass_on(wire: &mut Wire, a: u8) -> Result<String, String> {
        let (cmd, what) = if a == Ask::Pause as u8 { (PAUSE, "Pause") } else { (RESUME, "Resume") };
        wire.tell(&cmd)?;
        match wire.read(STATUS)? {
            Some(_) => Ok(tf!("Ruida: {what} sent", what = what)),
            None => Err(tf!("the laser didn't answer to {what}. {AT_THE_PANEL}", what = what, AT_THE_PANEL = AT_THE_PANEL)),
        }
    }

    /// Stop the laser, and make sure that it has.
    fn send_stop(wire: &mut Wire, halfway: bool) -> Result<String, String> {
        wire.tell(&STOP)?;
        if halfway {
            // end the half-sent job, so that what follows isn't taken for a part of it, and stop that too
            wire.tell(&[0xD7])?;
            wire.tell(&STOP)?;
        }
        let mut still = 0;
        // stopping twice does no harm, so ask until it's certain
        for _ in 0..12 {
            match wire.read(STATUS)? {
                Some(s) if s & RUNNING == 0 => {
                    still += 1;
                    if still == 2 {
                        return Ok(tr("Ruida laser stopped").into());
                    }
                }
                _ => {
                    still = 0;
                    wire.tell(&STOP)?;
                }
            }
            std::thread::sleep(TICK * 2);
        }
        Err(tf!("the laser didn't confirm the Stop. {AT_THE_PANEL}", AT_THE_PANEL = AT_THE_PANEL))
    }

    /// The commands in a network packet: without its sum, unscrambled.
    fn plain(packet: &[u8]) -> Vec<u8> {
        packet[2..].iter().map(|b| unswizzle_byte(*b)).collect()
    }

    #[cfg(all(test, target_os = "linux"))]
    mod tests {
        use super::*;
        use std::sync::atomic::AtomicBool;

        /// What a pretend controller got and how it is.
        #[derive(Default)]
        struct Laser {
            got: Vec<Vec<u8>>,
            running: Option<Instant>,
            paused: bool,
            /// It reads nothing more (its memory is full).
            full: bool,
        }

        /// A pretend controller at the other end of a virtual serial port. A job runs for `burn` once its end has
        /// arrived. `mute`: it never answers.
        fn fake(burn: Duration, mute: bool) -> (Wire, Arc<Mutex<Laser>>, Arc<AtomicBool>) {
            let (mut far, near) = serialport::TTYPort::pair().unwrap();
            use serialport::SerialPort;
            far.set_timeout(Duration::from_millis(10)).unwrap();
            let mut near: Box<dyn SerialPort> = Box::new(near);
            near.set_timeout(TICK).unwrap();
            let laser = Arc::new(Mutex::new(Laser::default()));
            let end = Arc::new(AtomicBool::new(false));
            let (l, e) = (laser.clone(), end.clone());
            std::thread::spawn(move || {
                let mut buf = [0u8; 64];
                let mut cmd: Vec<u8> = Vec::new();
                while !e.load(Ordering::Relaxed) {
                    if l.lock().unwrap().full {
                        std::thread::sleep(Duration::from_millis(5));
                        continue;
                    }
                    let Ok(n) = far.read(&mut buf) else { continue };
                    for b in buf[..n].iter().map(|b| unswizzle_byte(*b)) {
                        cmd.push(b);
                        let whole = match cmd[0] {
                            0xDA | 0xD8 if cmd.len() < 2 => false,
                            0xDA => cmd.len() == 4,
                            0xD8 => true,
                            0xD7 => true,
                            0x88 | 0xA8 => cmd.len() == 11,
                            _ => cmd.len() == 3,
                        };
                        if !whole {
                            continue;
                        }
                        let c = std::mem::take(&mut cmd);
                        let mut l = l.lock().unwrap();
                        if l.running.is_some_and(|t| t.elapsed() > burn) && !l.paused {
                            l.running = None;
                        }
                        match c.as_slice() {
                            [0xD7] => l.running = Some(Instant::now()),
                            [0xD8, 1] => (l.running, l.paused) = (None, false),
                            [0xD8, 2] => l.paused = true,
                            [0xD8, 3] => l.paused = false,
                            [0xDA, 0, hi, lo] if !mute => {
                                let v: i64 = match [*hi, *lo] {
                                    // (0x2 stays on after a job, as some controllers may)
                                    STATUS => l.running.is_some() as i64 | if l.paused || !l.got.is_empty() { 2 } else { 0 },
                                    POS_X => 12_500,
                                    _ => -3_000,
                                };
                                let mut r = vec![0xDA, 1, *hi, *lo];
                                r.extend([28, 21, 14, 7, 0].map(|k| ((v >> k) & 0x7f) as u8));
                                far.write_all(&swizzle(&r)).unwrap();
                            }
                            _ => {}
                        }
                        if c[0] != 0xDA {
                            l.got.push(c);
                        }
                    }
                }
            });
            (Wire::on(near), laser, end)
        }

        fn job(n: i64) -> Talk {
            let mut c = Commands::default();
            for i in 0..n {
                c.longs(&[0xA8], &[i, i]);
            }
            c.raw(&[0xD7]);
            Talk { packets: packets(&c), greet: true, wait: ANSWER, done: "sent".into(), end: "finished".into(), kind: Kind::Job }
        }

        fn outcome(run: &Running) -> Result<String, String> {
            run.result.lock().unwrap().clone().unwrap()
        }

        fn wait(what: &str, f: impl Fn() -> bool) {
            let from = Instant::now();
            while !f() {
                assert!(from.elapsed() < Duration::from_secs(10), "{what}");
                std::thread::sleep(Duration::from_millis(5));
            }
        }

        #[test]
        fn a_job_arrives_whole_and_is_followed_to_its_end() {
            let (w, l, end) = fake(Duration::from_millis(900), false);
            let run = Arc::new(Running::default());
            let r = run.clone();
            let h = std::thread::spawn(move || converse(Ok(w), &job(400), &r));
            wait("it runs", || run.live.lock().unwrap().as_ref().is_some_and(|l| l.state == State::Running));
            assert!(run.sent.load(Ordering::SeqCst) && !run.over(), "the laser has all of it, and is still burning");
            let live = run.live.lock().unwrap().clone().unwrap();
            assert_eq!((live.x, live.y), (12.5, -3.0));
            h.join().unwrap();
            assert_eq!(outcome(&run), Ok("finished".into()));
            let got = &l.lock().unwrap().got;
            assert_eq!(got.len(), 401);
            let mut want = Commands::default();
            want.longs(&[0xA8], &[399, 399]);
            assert_eq!((&got[399], got[400].as_slice()), (&want.0[0], &[0xD7u8][..]));
            end.store(true, Ordering::Relaxed);
        }

        #[test]
        fn nothing_is_sent_to_a_port_that_does_not_answer_or_a_busy_laser() {
            let (w, l, end) = fake(Duration::ZERO, true);
            let run = Running::default();
            converse(Ok(w), &job(5), &run);
            assert!(outcome(&run).unwrap_err().contains("Nothing was sent"));
            assert!(l.lock().unwrap().got.is_empty());
            end.store(true, Ordering::Relaxed);

            let (w, l, end) = fake(Duration::from_secs(60), false);
            l.lock().unwrap().running = Some(Instant::now());
            let run = Running::default();
            converse(Ok(w), &job(5), &run);
            assert!(outcome(&run).unwrap_err().contains("still running"));
            assert!(l.lock().unwrap().got.is_empty());
            end.store(true, Ordering::Relaxed);
        }

        #[test]
        fn stop_works_while_burning_and_halfway_through_sending() {
            // while it burns
            let (w, l, end) = fake(Duration::from_secs(60), false);
            let run = Arc::new(Running::default());
            let r = run.clone();
            let h = std::thread::spawn(move || converse(Ok(w), &job(5), &r));
            wait("it runs", || l.lock().unwrap().running.is_some());
            assert!(run.ask(Ask::Stop));
            h.join().unwrap();
            assert_eq!(outcome(&run), Ok(tr("Ruida laser stopped").into()));
            assert!(l.lock().unwrap().running.is_none());
            end.store(true, Ordering::Relaxed);

            // halfway: the rest isn't sent, the half job is ended and stopped, and no command is torn
            let (w, l, end) = fake(Duration::from_secs(60), false);
            let run = Arc::new(Running::default());
            run.ask(Ask::Pause);
            let r = run.clone();
            let h = std::thread::spawn(move || converse(Ok(w), &job(2000), &r));
            wait("it pauses", || l.lock().unwrap().got.iter().any(|c| *c == PAUSE));
            assert!(!run.sent.load(Ordering::SeqCst));
            assert!(run.ask(Ask::Stop));
            h.join().unwrap();
            assert_eq!(outcome(&run), Ok(tr("Ruida laser stopped").into()));
            let l = l.lock().unwrap();
            let n = l.got.iter().filter(|c| c[0] == 0xA8).count();
            assert!(n > 0 && n < 2000);
            assert_eq!(l.got[n..], [PAUSE.to_vec(), STOP.to_vec(), vec![0xD7], STOP.to_vec()]);
            assert!(l.running.is_none());
            end.store(true, Ordering::Relaxed);
        }

        #[test]
        fn pause_and_resume_while_burning() {
            let (w, l, end) = fake(Duration::from_millis(500), false);
            let run = Arc::new(Running::default());
            let r = run.clone();
            let h = std::thread::spawn(move || converse(Ok(w), &job(5), &r));
            wait("it runs", || l.lock().unwrap().running.is_some());
            run.ask(Ask::Pause);
            wait("paused", || run.live.lock().unwrap().as_ref().is_some_and(|l| l.state == State::Paused));
            assert!(!run.over());
            run.ask(Ask::Resume);
            h.join().unwrap();
            assert_eq!(outcome(&run), Ok("finished".into()));
            end.store(true, Ordering::Relaxed);
        }

        /// The controller stops reading: Stop doesn't wait forever, and says that it didn't get through.
        #[test]
        fn a_stop_that_cannot_be_sent_is_reported() {
            let (w, l, end) = fake(Duration::from_secs(60), false);
            let run = Arc::new(Running::default());
            let r = run.clone();
            let h = std::thread::spawn(move || converse(Ok(w), &job(20_000), &r));
            wait("it's being sent", || l.lock().unwrap().got.len() > 20);
            l.lock().unwrap().full = true;
            std::thread::sleep(Duration::from_millis(300));
            let from = Instant::now();
            assert!(run.ask(Ask::Stop));
            h.join().unwrap();
            assert!(from.elapsed() < Duration::from_secs(12));
            assert!(outcome(&run).unwrap_err().contains("own panel"));
            end.store(true, Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scrambling_round_trips_and_numbers_are_7_bit() {
        for b in 0..=255u8 {
            assert_eq!(unswizzle_byte(swizzle_byte(b)), b);
        }
        let mut v = Vec::new();
        long(&mut v, 100_000);
        assert_eq!(v, vec![0, 0, 6, 13, 32]);
        assert!(v.iter().all(|b| *b < 0x80));
    }
    fn square(d: &mut crate::model::Document, x: f64, layer: usize) {
        d.shapes.push(crate::model::Shape::new(crate::model::ShapeKind::Rect { w: 10.0, h: 10.0, cr: 0.0 }, crate::geom::Xform::translate(x, 50.0), layer));
        d.sync_cuts();
    }
    /// Where a command first appears.
    fn find(c: &Commands, b: &[u8]) -> usize {
        c.0.iter().position(|c| c.starts_with(b)).unwrap_or_else(|| panic!("no {b:02X?}"))
    }
    fn args(c: &Commands, b: &[u8], n: usize) -> Vec<i64> {
        c.0[find(c, b)][b.len()..].chunks(n).map(|v| v.iter().fold(0, |a, b| a << 7 | *b as i64)).collect()
    }

    #[test]
    fn the_ok_answer_is_recognized() {
        assert_eq!(unswizzle_byte(0xC6), ACK);
    }

    #[test]
    fn a_job_has_its_header_layers_air_and_checksum() {
        let mut d = crate::model::Document::default();
        square(&mut d, 50.0, 0);
        square(&mut d, 80.0, 1);
        for (c, (speed, power, air)) in d.cuts.iter_mut().zip([(20.0, 50.0, true), (100.0, 10.0, false)]) {
            (c.speed, c.max_power, c.air_assist) = (speed, power, air);
        }
        let dev = Device { controller: crate::gcode::Controller::Ruida, ..Device::default() };
        let job = crate::gcode::build_job(&d, &dev, None);
        let c = job_commands(&job, &dev);
        let h = um(dev.height);

        // bounds: both squares, Y from the back
        assert!(find(&c, &[0xD8, 0x00]) < find(&c, &[0xE7, 0x03]));
        assert_eq!(args(&c, &[0xE7, 0x03], 5), [45_000, h - 55_000]);
        assert_eq!(args(&c, &[0xE7, 0x07], 5), [85_000, h - 45_000]);
        // the layer table
        assert_eq!(args(&c, &[0xC9, 0x04, 0], 5), [20_000]);
        assert_eq!(args(&c, &[0xC9, 0x04, 1], 5), [100_000]);
        assert_eq!(args(&c, &[0xC6, 0x32, 0], 2), [8192]);
        assert_eq!(args(&c, &[0xE7, 0x52, 1], 5), [75_000, h - 55_000]);
        assert_eq!(c.0[find(&c, &[0xCA, 0x22])], [0xCA, 0x22, 1]);
        // each layer's cuts are its own, with its own air
        let (a, b) = (find(&c, &[0xCA, 0x02, 0]), find(&c, &[0xCA, 0x02, 1]));
        let has = |r: &[Vec<u8>], x: &[u8]| r.iter().any(|c| c.starts_with(x));
        assert!(has(&c.0[a..b], &[0xCA, 0x01, 0x13]) && !has(&c.0[a..b], &[0xCA, 0x01, 0x12]));
        assert!(has(&c.0[b..], &[0xCA, 0x01, 0x12]) && !has(&c.0[b..], &[0xCA, 0x01, 0x13]));
        assert_eq!(c.0[a..b].iter().filter(|c| c[0] == 0xA8).count(), 4);
        assert_eq!(c.0[b..].iter().filter(|c| c[0] == 0xA8).count(), 4);
        // the checksum counts everything before it, and the end byte
        let n = c.0.len();
        assert_eq!(c.0[n - 1], [0xD7]);
        let sum: i64 = c.0[..n - 2].iter().flatten().map(|b| *b as i64).sum::<i64>() + 0xD7;
        assert_eq!(args(&c, &[0xE5, 0x05], 5), [sum]);
        // only the first byte of a command has its top bit set, except in two-byte command names
        assert!(c.0.iter().all(|c| c.iter().skip(1).all(|b| *b < 0x80)));
    }

    /// The same design from every home corner: counted away from the corner, in the same place on the bed.
    #[test]
    fn a_job_counts_from_the_corner_the_head_homes_to() {
        let mut d = crate::model::Document::default();
        square(&mut d, 50.0, 0); // x 45..55, y 45..55
        let mut dev = Device { controller: crate::gcode::Controller::Ruida, width: 300.0, height: 200.0, ..Device::default() };
        assert_eq!(dev.zero_at(), [0, 2], "rear left unless chosen");
        for (corner, min, max) in [
            ([0, 2], [45_000, 145_000], [55_000, 155_000]),
            ([2, 2], [245_000, 145_000], [255_000, 155_000]),
            ([0, 0], [45_000, 45_000], [55_000, 55_000]),
            ([2, 0], [245_000, 45_000], [255_000, 55_000]),
        ] {
            dev.ruida_origin = corner;
            // the G-code laser's own origin plays no part
            dev.origin = [1, 1];
            let job = crate::gcode::build_job(&d, &dev, None);
            for c in [job_commands(&job, &dev), frame_commands(&job, &dev)] {
                for (lo, hi) in [([0xE7, 0x03], [0xE7, 0x07]), ([0xE7, 0x50], [0xE7, 0x51]), ([0xE7, 0x13], [0xE7, 0x17])] {
                    assert_eq!((args(&c, &lo, 5), args(&c, &hi, 5)), (min.to_vec(), max.to_vec()), "{corner:?}");
                }
                // every move stays within those bounds, and reaches all of them
                let at: Vec<Vec<i64>> = c.0.iter().filter(|c| matches!(c[0], 0x88 | 0xA8)).map(|c| c[1..].chunks(5).map(|v| v.iter().fold(0, |a, b| a << 7 | *b as i64)).collect()).collect();
                for k in 0..2 {
                    let v = || at.iter().map(|p| p[k]);
                    assert_eq!((v().min().unwrap(), v().max().unwrap()), (min[k], max[k]), "{corner:?}");
                }
            }
        }
        dev.ruida_origin = [1, 1];
        assert_eq!(dev.zero_at(), [0, 2], "never the center");
    }

    #[test]
    fn engraving_keeps_its_run_up_moves() {
        let mut d = crate::model::Document::default();
        square(&mut d, 50.0, 0);
        d.cuts[0].mode = crate::model::CutMode::Fill;
        d.cuts[0].overscan_percent = 5.0;
        let dev = Device::default();
        let job = crate::gcode::build_job(&d, &dev, None);
        let c = job_commands(&job, &dev);
        let count = |b| c.0.iter().filter(|c| c[0] == b).count();
        assert!(job.moves.iter().any(|m| m.power <= 0.0 && m.to.x < 44.9), "has overscan");
        assert_eq!(count(0xA8), job.moves.iter().filter(|m| m.power > 0.0).count());
        assert!(count(0x88) >= job.moves.iter().filter(|m| m.power <= 0.0).count());
    }

    #[test]
    fn framing_never_fires() {
        let mut d = crate::model::Document::default();
        square(&mut d, 50.0, 0);
        let dev = Device::default();
        let c = frame_commands(&crate::gcode::build_job(&d, &dev, None), &dev);
        assert!(c.0.iter().all(|c| !(0xA8..=0xAB).contains(&c[0])), "no cut commands");
        assert!(c.0.iter().filter(|c| c[0] == 0xC6).all(|c| c[c.len() - 2..] == [0, 0]), "no power");
        assert_eq!(c.0.iter().filter(|c| c[0] == 0x88).count(), 5);
        assert!(is_empty(&crate::gcode::build_job(&crate::model::Document::default(), &dev, None)));
    }

    #[test]
    fn packets_hold_whole_commands() {
        let mut c = Commands::default();
        for i in 0..500 {
            c.longs(&[0xA8], &[i, i]);
        }
        let p = packets(&c);
        assert!(p.len() > 1);
        let mut all = Vec::new();
        for p in &p {
            assert!(p.len() <= PACKET + 2 && (p.len() - 2) % 11 == 0);
            all.extend(p[2..].iter().map(|b| unswizzle_byte(*b)));
        }
        assert_eq!(all, c.0.concat());
    }
}

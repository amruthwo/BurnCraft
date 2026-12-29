//! Camera overlay: a picture of the bed from a camera above (or beside) the laser, warped onto the canvas so
//! designs can be placed on the real material.
//!
//! Sources: a USB camera (V4L2 on Linux, Media Foundation on Windows, AVFoundation on a Mac), a network camera's snapshot address (any computer), or a photo
//! file. Alignment: click four points in the picture whose bed positions you know (by default the corners of
//! the work area); the picture is then mapped onto the bed with a perspective transform (homography).

use crate::lang::tf;
use crate::geom::*;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CameraSettings {
    /// "usb:/dev/video0" (Linux), "usb:" and the camera's name (Windows, Mac), "url:http://…", or "" for none / a photo.
    pub source: String,
    pub url: String,
    /// The four alignment points in the picture, as fractions of its width and height (0..1, y down).
    pub image_pts: [[f64; 2]; 4],
    /// Where those points are on the bed (mm). None = the corners of the work area.
    pub bed_pts: Option<[[f64; 2]; 4]>,
    pub aligned: bool,
    pub opacity: f32,
    pub show: bool,
    /// Seconds between pictures when live (network cameras).
    pub interval: f64,
    /// Lens bend: − for barrel (fish-eye) pictures, + for pincushion; 0 = none.
    pub bend: f64,
}

impl Default for CameraSettings {
    fn default() -> Self {
        CameraSettings { source: String::new(), url: String::new(), image_pts: [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]], bed_pts: None, aligned: false, opacity: 0.85, show: true, interval: 1.0, bend: 0.0 }
    }
}

impl CameraSettings {
    /// The bed positions of the four alignment points: front-left, front-right, back-right, back-left by default.
    pub fn bed(&self, w: f64, h: f64) -> [P2; 4] {
        match self.bed_pts {
            Some(b) => b.map(|q| p2(q[0], q[1])),
            None => [p2(0.0, 0.0), p2(w, 0.0), p2(w, h), p2(0.0, h)],
        }
    }
}

/// A picture as RGBA bytes.
#[derive(Clone)]
pub struct Frame {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<u8>,
    /// Counts up with every new picture.
    pub seq: u64,
}

pub type Latest = Arc<Mutex<Option<Result<Frame, String>>>>;

/// Decode a JPEG / PNG / … picture.
pub fn decode(bytes: &[u8], seq: u64) -> Result<Frame, String> {
    let img = image::load_from_memory(bytes).map_err(|e| tf!("not a picture BurnCraft can read ({e})", e = e))?.to_rgba8();
    Ok(Frame { w: img.width() as usize, h: img.height() as usize, rgba: img.into_raw(), seq })
}

// ---------------------------------------------------------------------------------------------------------
// Perspective transform

/// 3×3 matrix mapping (x, y, 1) → (u, v, w); point = (u/w, v/w).
#[derive(Clone, Copy, Debug)]
pub struct Homography(pub [f64; 9]);

impl Homography {
    /// The transform taking each `from[i]` to `to[i]` (four points, no three on a line).
    pub fn between(from: &[P2; 4], to: &[P2; 4]) -> Option<Homography> {
        // h = [a b c d e f g h], with i = 1:  u = (a x + b y + c) / (g x + h y + 1), v = (d x + e y + f) / (…)
        let mut m = [[0.0f64; 9]; 8];
        for i in 0..4 {
            let (x, y, u, v) = (from[i].x, from[i].y, to[i].x, to[i].y);
            m[2 * i] = [x, y, 1.0, 0.0, 0.0, 0.0, -u * x, -u * y, u];
            m[2 * i + 1] = [0.0, 0.0, 0.0, x, y, 1.0, -v * x, -v * y, v];
        }
        // Gaussian elimination with partial pivoting
        for c in 0..8 {
            let p = (c..8).max_by(|&a, &b| m[a][c].abs().partial_cmp(&m[b][c].abs()).unwrap())?;
            if m[p][c].abs() < 1e-12 {
                return None;
            }
            m.swap(c, p);
            for r in 0..8 {
                if r != c {
                    let f = m[r][c] / m[c][c];
                    for k in c..9 {
                        m[r][k] -= f * m[c][k];
                    }
                }
            }
        }
        let h: Vec<f64> = (0..8).map(|i| m[i][8] / m[i][i]).collect();
        Some(Homography([h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7], 1.0]))
    }

    pub fn apply(&self, p: P2) -> P2 {
        let h = &self.0;
        let w = h[6] * p.x + h[7] * p.y + h[8];
        p2((h[0] * p.x + h[1] * p.y + h[2]) / w, (h[3] * p.x + h[4] * p.y + h[5]) / w)
    }
}

/// Radial lens bend: where a straight-lens picture position (fractions, centered at 0.5) really is in a bent
/// picture. `aspect` is width ÷ height, so the bend is round; `k` is the bend at the picture's corners.
pub fn distort(p: P2, k: f64, aspect: f64) -> P2 {
    if k == 0.0 {
        return p;
    }
    let (dx, dy) = ((p.x - 0.5) * aspect, p.y - 0.5);
    let r2 = (dx * dx + dy * dy) / (0.25 * (aspect * aspect + 1.0));
    let f = 1.0 + k * r2;
    p2(0.5 + (p.x - 0.5) * f, 0.5 + (p.y - 0.5) * f)
}

/// The straight-lens position of a point seen at `q` in a bent picture (inverse of `distort`).
pub fn undistort(q: P2, k: f64, aspect: f64) -> P2 {
    if k == 0.0 {
        return q;
    }
    // along the radius (in round, aspect-scaled units): seen radius t = s · (1 + k s² / n); solve for s
    let n = 0.25 * (aspect * aspect + 1.0);
    let (dx, dy) = ((q.x - 0.5) * aspect, q.y - 0.5);
    let t = (dx * dx + dy * dy).sqrt();
    if t < 1e-12 {
        return q;
    }
    let mut s = t;
    for _ in 0..30 {
        let f = s * (1.0 + k * s * s / n) - t;
        let df = 1.0 + 3.0 * k * s * s / n;
        if df.abs() < 1e-9 {
            break;
        }
        s -= f / df;
    }
    let ratio = s / t;
    p2(0.5 + (q.x - 0.5) * ratio, 0.5 + (q.y - 0.5) * ratio)
}

/// Bed point → picture position (fractions of width / height), with the lens bend.
#[derive(Clone, Copy, Debug)]
pub struct CameraMap {
    h: Homography,
    k: f64,
    aspect: f64,
}

impl CameraMap {
    pub fn apply(&self, bed: P2) -> P2 {
        distort(self.h.apply(bed), self.k, self.aspect)
    }
}

/// The mapping for the current alignment; `aspect` is the picture's width ÷ height.
pub fn bed_to_image(s: &CameraSettings, bed_w: f64, bed_h: f64, aspect: f64) -> Option<CameraMap> {
    // the clicked points are in the bent picture: straighten them before fitting the perspective
    let img = s.image_pts.map(|q| undistort(p2(q[0], q[1]), s.bend, aspect));
    Homography::between(&s.bed(bed_w, bed_h), &img).map(|h| CameraMap { h, k: s.bend, aspect })
}

// ---------------------------------------------------------------------------------------------------------
// Capture

/// A camera feeding pictures on a background thread until stopped.
pub struct Capture {
    pub latest: Latest,
    stop: Arc<std::sync::atomic::AtomicBool>,
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

impl Capture {
    /// Start reading pictures from `source` ("usb:/dev/video0" or "url:http://…").
    #[cfg(not(target_arch = "wasm32"))]
    pub fn start(source: &str, interval: f64) -> Capture {
        use std::sync::atomic::{AtomicBool, Ordering};
        let latest: Latest = Arc::new(Mutex::new(None));
        let stop = Arc::new(AtomicBool::new(false));
        let (l, st) = (latest.clone(), stop.clone());
        let source = source.to_string();
        std::thread::spawn(move || {
            let put = |r: Result<Frame, String>| *l.lock().unwrap() = Some(r);
            if let Some(url) = source.strip_prefix("url:") {
                let mut seq = 0;
                while !st.load(Ordering::Relaxed) {
                    seq += 1;
                    put(fetch_url(url).and_then(|b| decode(&b, seq)));
                    std::thread::sleep(std::time::Duration::from_secs_f64(interval.clamp(0.2, 60.0)));
                }
            } else if let Some(dev) = source.strip_prefix("usb:") {
                #[cfg(target_os = "linux")]
                {
                    match v4l2::Camera::open(dev) {
                        Ok(mut cam) => {
                            let mut seq = 0;
                            while !st.load(Ordering::Relaxed) {
                                match cam.frame() {
                                    Ok(f) => {
                                        seq += 1;
                                        let r = match f {
                                            v4l2::Raw::Jpeg(b) => decode(&b, seq),
                                            v4l2::Raw::Yuyv(w, h, b) => Ok(Frame { w, h, rgba: yuyv_to_rgba(&b, w, h), seq }),
                                        };
                                        put(r);
                                    }
                                    Err(e) => {
                                        put(Err(e));
                                        break;
                                    }
                                }
                                std::thread::sleep(std::time::Duration::from_millis(150));
                            }
                        }
                        Err(e) => put(Err(e)),
                    }
                }
                #[cfg(any(target_os = "windows", target_os = "macos"))]
                if let Err(e) = native::run(dev, &st, put) {
                    put(Err(e));
                }
                #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
                {
                    let _ = dev;
                    put(Err(crate::lang::tr("USB cameras can't be read on this system. Use a network camera address or a photo.").into()));
                }
            }
        });
        Capture { latest, stop }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn fetch_url(url: &str) -> Result<Vec<u8>, String> {
    let resp = ureq::get(url).call().map_err(|e| tf!("couldn't reach the camera: {e}", e = e))?;
    let mut body = resp.into_body();
    body.with_config().limit(40 * 1024 * 1024).read_to_vec().map_err(|e| e.to_string())
}

/// The USB cameras, looked for in the background (it can take a second, and a Mac asks for permission first).
#[derive(Default)]
pub struct Cameras(Arc<Mutex<Option<Result<Vec<String>, String>>>>);

impl Cameras {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn look(ctx: egui::Context) -> Cameras {
        let c = Cameras::default();
        let found = c.0.clone();
        std::thread::spawn(move || {
            let r = usb_cameras();
            *found.lock().unwrap() = Some(r);
            ctx.request_repaint();
        });
        c
    }
    /// None while still looking.
    pub fn found(&self) -> Option<Result<Vec<String>, String>> {
        self.0.lock().unwrap().clone()
    }
}

/// USB cameras that can be opened (Linux: /dev/video*; elsewhere their names).
fn usb_cameras() -> Result<Vec<String>, String> {
    #[cfg(target_os = "linux")]
    {
        let mut v: Vec<String> = std::fs::read_dir("/dev")
            .map(|d| d.filter_map(|e| e.ok()).map(|e| e.path().to_string_lossy().to_string()).filter(|p| p.starts_with("/dev/video")).collect())
            .unwrap_or_default();
        v.sort_by_key(|p| p.trim_start_matches("/dev/video").parse::<u32>().unwrap_or(0));
        Ok(v)
    }
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        native::list().map(|l| l.into_iter().map(|(name, _)| name).collect())
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    {
        Ok(Vec::new())
    }
}

/// The best of a camera's picture sizes, `(width, height, pictures a second)`: the largest up to Full HD (more
/// only makes the live picture slower) that isn't painfully slow, then the faster one.
#[cfg_attr(not(any(target_os = "windows", target_os = "macos")), allow(dead_code))]
pub fn best_size(sizes: &[(u32, u32, u32)]) -> Option<usize> {
    let score = |&(w, h, fps): &(u32, u32, u32)| {
        let area = w as i64 * h as i64;
        let fits = w <= 1920 && h <= 1200;
        (fits, fps >= 5, if fits { area } else { -area }, fps.min(30))
    };
    (0..sizes.len()).max_by_key(|&i| score(&sizes[i]))
}

/// NV12 (brightness for each pixel, then color for each 2 × 2 of them) → RGBA.
#[cfg_attr(not(any(target_os = "windows", target_os = "macos")), allow(dead_code))]
pub fn nv12_to_rgba(src: &[u8], w: usize, h: usize) -> Vec<u8> {
    // as packed YUYV, two pixels at a time
    let mut packed = Vec::with_capacity(w * h * 2);
    for y in 0..h {
        for x in (0..w.saturating_sub(1)).step_by(2) {
            let c = w * h + (y / 2) * w + x;
            let at = |i: usize, none: u8| src.get(i).copied().unwrap_or(none);
            packed.extend([at(y * w + x, 16), at(c, 128), at(y * w + x + 1, 16), at(c + 1, 128)]);
        }
    }
    yuyv_to_rgba(&packed, w, h)
}

/// USB cameras on Windows (Media Foundation) and Mac (AVFoundation), through nokhwa.
#[cfg(any(target_os = "windows", target_os = "macos"))]
mod native {
    use super::*;
    use crate::lang::tr;
    use nokhwa::utils::{ApiBackend, CameraFormat, CameraIndex, FrameFormat, RequestedFormat, RequestedFormatType};
    use std::sync::atomic::{AtomicBool, Ordering};

    /// The kinds of picture that are read here.
    const KINDS: [FrameFormat; 3] = [FrameFormat::MJPEG, FrameFormat::YUYV, FrameFormat::NV12];

    /// Every thread that uses cameras has to be set up for it (nokhwa only does the first one, and shuts the
    /// media system down again when a camera is closed, even when another one is open).
    #[cfg(target_os = "windows")]
    fn ready() -> Result<(), String> {
        #[link(name = "ole32")]
        extern "system" {
            fn CoInitializeEx(reserved: *const std::ffi::c_void, how: u32) -> i32;
        }
        #[link(name = "mfplat")]
        extern "system" {
            fn MFStartup(version: u32, flags: u32) -> i32;
        }
        // apartment threaded, no OLE1 (what nokhwa asks for); Media Foundation 2.0 without sockets
        let r = unsafe {
            CoInitializeEx(std::ptr::null(), 0x2 | 0x4);
            MFStartup(0x0002_0070, 1)
        };
        // (Windows "N" editions come without it)
        if r < 0 { Err(tr("Windows' media features are missing, and cameras need them. Add the Media Feature Pack in Windows' optional features.").into()) } else { Ok(()) }
    }

    /// A Mac asks the user, the first time.
    #[cfg(target_os = "macos")]
    fn ready() -> Result<(), String> {
        if !nokhwa::nokhwa_check() {
            let (tx, rx) = std::sync::mpsc::channel();
            let tx = Mutex::new(tx);
            nokhwa::nokhwa_initialize(move |ok| {
                let _ = tx.lock().unwrap().send(ok);
            });
            if !rx.recv_timeout(std::time::Duration::from_secs(120)).unwrap_or(false) {
                return Err(tr("BurnCraft isn't allowed to use the camera. Allow it in System Settings → Privacy & Security → Camera.").into());
            }
        }
        Ok(())
    }

    /// The cameras' names, and what to open them by. Two with the same name get a number.
    pub fn list() -> Result<Vec<(String, CameraIndex)>, String> {
        ready()?;
        let found = nokhwa::query(ApiBackend::Auto).map_err(|e| e.to_string())?;
        let mut out: Vec<(String, CameraIndex)> = Vec::new();
        for c in found {
            let name = c.human_name().trim_matches(['\0', ' ']).to_string();
            let same = out.iter().filter(|(n, _)| *n == name || n.starts_with(&format!("{name} #"))).count();
            out.push((if same > 0 { format!("{name} #{}", same + 1) } else { name }, c.index().clone()));
        }
        Ok(out)
    }

    /// Read pictures from the camera with this name until stopped.
    pub fn run(name: &str, stop: &AtomicBool, put: impl Fn(Result<Frame, String>)) -> Result<(), String> {
        let (_, index) = list()?.into_iter().find(|(n, _)| n == name).ok_or_else(|| tf!("{0} isn't connected.", 0 = name))?;
        let failed = |e: nokhwa::NokhwaError| tf!("Couldn't use the camera ({e}). Is another program using it?", e = e);
        let mut cam = nokhwa::Camera::new(index, RequestedFormat::with_formats(RequestedFormatType::None, &KINDS)).map_err(failed)?;
        let all: Vec<CameraFormat> = cam.compatible_camera_formats().map_err(failed)?.into_iter().filter(|f| KINDS.contains(&f.format())).collect();
        let sizes: Vec<(u32, u32, u32)> = all.iter().map(|f| (f.width(), f.height(), f.frame_rate())).collect();
        if let Some(i) = best_size(&sizes) {
            // (it still works in the format it opened with)
            let _ = cam.set_camera_requset(RequestedFormat::with_formats(RequestedFormatType::Exact(all[i]), &KINDS));
        }
        cam.open_stream().map_err(failed)?;
        let mut seq = 0;
        let mut shown: Option<std::time::Instant> = None;
        while !stop.load(Ordering::Relaxed) {
            // every picture is taken in, so they don't pile up; a few a second are shown
            let b = cam.frame().map_err(failed)?;
            if shown.is_some_and(|t| t.elapsed().as_millis() < 150) {
                continue;
            }
            shown = Some(std::time::Instant::now());
            seq += 1;
            let (w, h) = (b.resolution().width() as usize, b.resolution().height() as usize);
            put(match b.source_frame_format() {
                FrameFormat::MJPEG => decode(b.buffer(), seq),
                FrameFormat::NV12 => Ok(Frame { w, h, rgba: nv12_to_rgba(b.buffer(), w, h), seq }),
                _ => Ok(Frame { w, h, rgba: yuyv_to_rgba(b.buffer(), w, h), seq }),
            });
        }
        let _ = cam.stop_stream();
        Ok(())
    }
}

/// Packed YUYV (4:2:2) → RGBA.
#[cfg_attr(not(any(target_os = "linux", target_os = "windows", target_os = "macos")), allow(dead_code))]
pub fn yuyv_to_rgba(src: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut out = vec![255u8; w * h * 4];
    let conv = |y: f32, u: f32, v: f32| -> [u8; 3] {
        let (c, d, e) = (y - 16.0, u - 128.0, v - 128.0);
        let r = 1.164 * c + 1.596 * e;
        let g = 1.164 * c - 0.392 * d - 0.813 * e;
        let b = 1.164 * c + 2.017 * d;
        [r.clamp(0.0, 255.0) as u8, g.clamp(0.0, 255.0) as u8, b.clamp(0.0, 255.0) as u8]
    };
    for (i, q) in src.chunks_exact(4).enumerate().take(w * h / 2) {
        let (y0, u, y1, v) = (q[0] as f32, q[1] as f32, q[2] as f32, q[3] as f32);
        let a = conv(y0, u, v);
        let b = conv(y1, u, v);
        out[i * 8..i * 8 + 3].copy_from_slice(&a);
        out[i * 8 + 4..i * 8 + 7].copy_from_slice(&b);
    }
    out
}

/// Video4Linux2 capture with memory-mapped buffers: MJPEG if the camera offers it, else YUYV.
#[cfg(target_os = "linux")]
mod v4l2 {
    use crate::lang::{tr, tf};
    use std::os::fd::AsRawFd;

    // ioctl numbers (generic Linux encoding, 64-bit struct sizes: format 208, buffer 88, requestbuffers 20)
    const VIDIOC_S_FMT: libc::c_ulong = 0xc0d0_5605;
    const VIDIOC_REQBUFS: libc::c_ulong = 0xc014_5608;
    const VIDIOC_QUERYBUF: libc::c_ulong = 0xc058_5609;
    const VIDIOC_QBUF: libc::c_ulong = 0xc058_560f;
    const VIDIOC_DQBUF: libc::c_ulong = 0xc058_5611;
    const VIDIOC_STREAMON: libc::c_ulong = 0x4004_5612;
    const VIDIOC_STREAMOFF: libc::c_ulong = 0x4004_5613;
    const CAPTURE: u32 = 1;
    const MMAP: u32 = 1;
    const MJPG: u32 = u32::from_le_bytes(*b"MJPG");
    const YUYV: u32 = u32::from_le_bytes(*b"YUYV");

    #[repr(C)]
    struct Format {
        kind: u32,
        _pad: u32,
        width: u32,
        height: u32,
        pixelformat: u32,
        field: u32,
        bytesperline: u32,
        sizeimage: u32,
        rest: [u32; 44],
    }

    #[repr(C)]
    struct ReqBufs {
        count: u32,
        kind: u32,
        memory: u32,
        capabilities: u32,
        flags: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Buffer {
        index: u32,
        kind: u32,
        bytesused: u32,
        flags: u32,
        field: u32,
        _pad: u32,
        timestamp: [i64; 2],
        timecode: [u32; 4],
        sequence: u32,
        memory: u32,
        offset: u64,
        length: u32,
        reserved2: u32,
        request_fd: u32,
        _pad2: u32,
    }

    pub enum Raw {
        Jpeg(Vec<u8>),
        Yuyv(usize, usize, Vec<u8>),
    }

    pub struct Camera {
        file: std::fs::File,
        maps: Vec<(*mut libc::c_void, usize)>,
        format: u32,
        w: usize,
        h: usize,
    }

    // the mapped buffers belong to this camera only
    unsafe impl Send for Camera {}

    fn ioctl<T>(fd: i32, req: libc::c_ulong, arg: &mut T) -> Result<(), String> {
        loop {
            let r = unsafe { libc::ioctl(fd, req as _, arg as *mut T) };
            if r == 0 {
                return Ok(());
            }
            let e = std::io::Error::last_os_error();
            if e.raw_os_error() != Some(libc::EINTR) {
                return Err(e.to_string());
            }
        }
    }

    impl Camera {
        pub fn open(path: &str) -> Result<Camera, String> {
            assert_eq!(std::mem::size_of::<Format>(), 208);
            assert_eq!(std::mem::size_of::<Buffer>(), 88);
            assert_eq!(std::mem::size_of::<ReqBufs>(), 20);
            let file = std::fs::OpenOptions::new().read(true).write(true).open(path).map_err(|e| tf!("can't open {path}: {e}", path = path, e = e))?;
            let fd = file.as_raw_fd();
            let mut got = None;
            for pf in [MJPG, YUYV] {
                let mut f: Format = unsafe { std::mem::zeroed() };
                f.kind = CAPTURE;
                f.width = 1280;
                f.height = 720;
                f.pixelformat = pf;
                if ioctl(fd, VIDIOC_S_FMT, &mut f).is_ok() && f.pixelformat == pf {
                    got = Some((pf, f.width as usize, f.height as usize));
                    break;
                }
            }
            let (format, w, h) = got.ok_or(tf!("{path} doesn't offer MJPEG or YUYV pictures", path = path))?;
            let mut rb = ReqBufs { count: 4, kind: CAPTURE, memory: MMAP, capabilities: 0, flags: 0 };
            ioctl(fd, VIDIOC_REQBUFS, &mut rb).map_err(|e| format!("{path}: {e}"))?;
            let mut maps = Vec::new();
            for i in 0..rb.count {
                let mut b: Buffer = unsafe { std::mem::zeroed() };
                b.index = i;
                b.kind = CAPTURE;
                b.memory = MMAP;
                ioctl(fd, VIDIOC_QUERYBUF, &mut b)?;
                let p = unsafe { libc::mmap(std::ptr::null_mut(), b.length as usize, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, fd, b.offset as libc::off_t) };
                if p == libc::MAP_FAILED {
                    return Err(tr("couldn't map the camera's buffers").into());
                }
                maps.push((p, b.length as usize));
                ioctl(fd, VIDIOC_QBUF, &mut b)?;
            }
            let mut t: i32 = CAPTURE as i32;
            ioctl(fd, VIDIOC_STREAMON, &mut t)?;
            Ok(Camera { file, maps, format, w, h })
        }

        /// The next picture (waits up to 2 s).
        pub fn frame(&mut self) -> Result<Raw, String> {
            let fd = self.file.as_raw_fd();
            let mut pfd = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
            if unsafe { libc::poll(&mut pfd, 1, 2000) } <= 0 {
                return Err(tr("the camera stopped sending pictures").into());
            }
            let mut b: Buffer = unsafe { std::mem::zeroed() };
            b.kind = CAPTURE;
            b.memory = MMAP;
            ioctl(fd, VIDIOC_DQBUF, &mut b)?;
            let (p, len) = self.maps[b.index as usize];
            let n = (b.bytesused as usize).min(len);
            let data = unsafe { std::slice::from_raw_parts(p as *const u8, n) }.to_vec();
            ioctl(fd, VIDIOC_QBUF, &mut b)?;
            Ok(if self.format == MJPG { Raw::Jpeg(data) } else { Raw::Yuyv(self.w, self.h, data) })
        }
    }

    impl Drop for Camera {
        fn drop(&mut self) {
            let mut t: i32 = CAPTURE as i32;
            let _ = ioctl(self.file.as_raw_fd(), VIDIOC_STREAMOFF, &mut t);
            for (p, len) in &self.maps {
                unsafe {
                    libc::munmap(*p, *len);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn homography_maps_corners_and_keeps_lines_straight() {
        let bed = [p2(0.0, 0.0), p2(300.0, 0.0), p2(300.0, 200.0), p2(0.0, 200.0)];
        // a camera looking at the bed at an angle: the back edge looks narrower
        let img = [p2(0.1, 0.9), p2(0.9, 0.95), p2(0.75, 0.1), p2(0.25, 0.12)];
        let h = Homography::between(&bed, &img).unwrap();
        for i in 0..4 {
            let q = h.apply(bed[i]);
            assert!((q.x - img[i].x).abs() < 1e-9 && (q.y - img[i].y).abs() < 1e-9);
        }
        // the middle of the front edge lands on the straight line between its corners
        let m = h.apply(p2(150.0, 0.0));
        let t = (m.x - img[0].x) / (img[1].x - img[0].x);
        assert!((img[0].y + t * (img[1].y - img[0].y) - m.y).abs() < 1e-9);
        // three points on a line can't align
        assert!(Homography::between(&[p2(0.0, 0.0), p2(1.0, 0.0), p2(2.0, 0.0), p2(0.0, 1.0)], &img).is_none());
    }

    #[test]
    fn yuyv_grey_and_settings_default_bed() {
        let px = yuyv_to_rgba(&[128, 128, 128, 128], 2, 1);
        assert!(px[0].abs_diff(130) <= 2 && px[4] == px[0]);
        let s = CameraSettings::default();
        assert_eq!(s.bed(300.0, 200.0)[2], p2(300.0, 200.0));
        let h = bed_to_image(&s, 300.0, 200.0, 1.5).unwrap();
        let c = h.apply(p2(150.0, 100.0));
        assert!((c.x - 0.5).abs() < 1e-9 && (c.y - 0.5).abs() < 1e-9, "default alignment: the bed fills the picture");
    }

    #[test]
    fn lens_bend_round_trips_and_keeps_the_clicked_corners() {
        // (a strong barrel bend shrinks the picture, so test a point that a bent picture can contain)
        let q = p2(0.8, 0.3);
        for k in [-0.3, 0.0, 0.25] {
            let p = undistort(q, k, 1.6);
            let back = distort(p, k, 1.6);
            assert!((back.x - q.x).abs() < 1e-6 && (back.y - q.y).abs() < 1e-6, "k = {k}");
        }
        // the middle never moves; with barrel bend the corners are pulled in
        assert_eq!(distort(p2(0.5, 0.5), 0.3, 1.6), p2(0.5, 0.5));
        assert!(distort(p2(1.0, 1.0), -0.2, 1.0).x < 1.0);
        // the bed corners still land on the clicked points after bending
        let s = CameraSettings { bend: 0.2, image_pts: [[0.1, 0.9], [0.9, 0.92], [0.85, 0.1], [0.12, 0.08]], ..Default::default() };
        let m = bed_to_image(&s, 300.0, 200.0, 1.333).unwrap();
        let c = m.apply(p2(300.0, 0.0));
        assert!((c.x - 0.9).abs() < 1e-6 && (c.y - 0.92).abs() < 1e-6);
    }

    #[test]
    fn the_best_picture_size() {
        let s = [(640, 480, 30), (3840, 2160, 30), (1920, 1080, 5), (1920, 1080, 30), (1920, 1080, 2), (1280, 720, 60)];
        assert_eq!(best_size(&s), Some(3));
        assert_eq!(best_size(&[(4000, 3000, 10), (2592, 1944, 10)]), Some(1));
        assert_eq!(best_size(&[(1920, 1080, 1), (1280, 720, 30)]), Some(1));
        assert_eq!(best_size(&[]), None);
    }

    #[test]
    fn nv12_pictures_have_the_right_colors() {
        // 4 × 2: the left half red, the right half gray
        let src = [81, 81, 126, 126, 81, 81, 126, 126, 90, 240, 128, 128];
        let p = nv12_to_rgba(&src, 4, 2);
        assert_eq!(p.len(), 32);
        for y in 0..2 {
            let at = |x: usize| &p[(y * 4 + x) * 4..][..4];
            assert!(at(0)[0] > 240 && at(1)[1] < 15 && at(1)[2] < 15, "{:?}", at(0));
            assert!(at(3)[0].abs_diff(at(3)[1]) < 2 && at(2)[2].abs_diff(128) < 5, "{:?}", at(3));
        }
    }
}

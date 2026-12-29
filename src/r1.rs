//! Bambu Lab R1 (55 W CO2): G-code files for Bambu Suite's File → Import → Send Print File. Experimental, not
//! yet tested on a machine.
//!
//! The R1's own start and end commands aren't part of BurnCraft: they come from the LightBurn profile Bambu
//! publishes (.lbvendor), which the user imports. BurnCraft writes only the moves, laser power, height, air
//! assist and progress in between, in the format that profile describes. The start commands choose the work
//! coordinates, so unlike other G-code files these must not contain a G54 or a homing command of our own.

use crate::lang::{tr, tf};
use crate::gcode::{Device, Job};
use crate::geom::fmt_num;
use serde::{Deserialize, Serialize};

/// Where Bambu publishes the profile.
pub const WIKI_URL: &str = "https://wiki.bambulab.com/en/r1/manual/lightburn-job-setup";
pub const WIDTH: f64 = 608.0;
pub const HEIGHT: f64 = 303.0;
/// Travel speed Bambu Suite uses between cuts (mm/s).
pub const TRAVEL: f64 = 300.0;
/// Bambu's numbers (wiki, "Starting an R1 Job via LightBurn Slicing"): material on the slats is burned at
/// Z = 44 + its thickness; with a distance measured by Bambu Suite, Z = 79.73 - distance.
const SLATS_Z: f64 = 44.0;
const MEASURE_Z: f64 = 79.73;
/// Lowest height BurnCraft writes: the slats, less a little for measuring error.
const MIN_Z: f64 = SLATS_Z - 1.0;

/// The parts of Bambu's LightBurn profile a job needs.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub header: String,
    pub start: String,
    pub end: String,
    pub finish: String,
    pub air_on: String,
    pub air_off: String,
    /// The height the head travels at before and after the job (from the start commands).
    pub safe_z: f64,
    pub width: f64,
    pub height: f64,
    pub s_max: f64,
}

/// The focus height for the material on the bed now. Never saved: a height left over from other material could
/// put the head too low.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Focus {
    /// Use `distance` (measured by Bambu Suite) instead of `thickness`.
    pub measured: bool,
    pub thickness: f64,
    pub distance: f64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct R1 {
    pub profile: Option<Profile>,
    #[serde(skip)]
    pub focus: Focus,
}

impl R1 {
    /// The Z height to burn at, when it's filled in and safe.
    pub fn z(&self) -> Result<f64, String> {
        let p = self.profile.as_ref().ok_or(NO_PROFILE)?;
        let f = self.focus;
        let (v, z) = if f.measured { (f.distance, MEASURE_Z - f.distance) } else { (f.thickness, SLATS_Z + f.thickness) };
        if !v.is_finite() || v <= 0.0 {
            return Err(if f.measured { tr("Enter the distance Bambu Suite measured first (Laser panel).") } else { tr("Enter the material's thickness first (Laser panel).") }.into());
        }
        if z > p.safe_z {
            return Err(tf!("This material is too tall: the head travels at Z {0}, below the focus height of Z {1}. Use Bambu Suite for this job.", 0 = fmt_num(p.safe_z), 1 = f3(z)));
        }
        if z < MIN_Z {
            return Err(tf!("That height (Z {0}) is below the slats. Check the measurement, or use Bambu Suite for this job.", 0 = f3(z)));
        }
        Ok(z)
    }
}

const NO_PROFILE: &str = "Import Bambu's R1 profile first (Laser panel): it holds the machine's own start and end commands.";

/// Is this LightBurn device ("DeviceList" entry) the R1?
pub fn is_r1(d: &serde_json::Value) -> bool {
    ["DisplayName", "Name"].iter().filter_map(|k| d.get(*k)?.as_str()).any(|n| {
        let n = n.to_ascii_lowercase();
        n.contains("bambu") && n.split(|c: char| !c.is_alphanumeric()).any(|w| w == "r1")
    })
}

/// Read Bambu's profile. It's refused when it writes moves in a way BurnCraft doesn't know.
pub fn read_profile(d: &serde_json::Value) -> Result<Profile, String> {
    let set = d.get("Settings").ok_or(tr("the R1 profile has no settings"))?;
    let blocks = set.get("GCodeBlocks").ok_or(tr("the R1 profile has no G-code in it"))?;
    let block = |k: &str| blocks.get(k).and_then(|v| v.as_str()).unwrap_or("").trim().replace("\r\n", "\n");
    for (k, want) in [
        ("move_cut", "G1 [X]{x} [Y]{y} [Z]{z} [A]{rot} [S]{power} [F]{speed}"),
        ("move_rapid", "G0 [X]{x} [Y]{y} [Z]{z} [A]{rot} [F]{s}"),
        ("print_progress", "M73 P{progress_pcnt} R{remaining_minutes}"),
        ("fire_on", ""),
        ("fire_off", ""),
        ("tool_off", ""),
        ("work_offset", ""),
        ("metric_modal", ""),
        ("safe_rapid", ""),
        ("pierce", ""),
    ] {
        if block(k).split_whitespace().ne(want.split_whitespace()) {
            return Err(tf!("this version of Bambu's R1 profile works differently (\"{k}\" changed), and BurnCraft doesn't know it yet. Please report it.", k = k));
        }
    }
    let num = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_f64()).filter(|x| *x > 0.0);
    if set.get("Units").and_then(|u| u.as_i64()).is_some_and(|u| u != 1) || ["MirrorX", "MirrorY"].iter().any(|k| d.get(*k).and_then(|b| b.as_bool()) == Some(true)) {
        return Err(tr("this version of Bambu's R1 profile counts positions differently, and BurnCraft doesn't know it yet. Please report it.").into());
    }
    let p = Profile {
        header: block("header"),
        start: block("start_user"),
        end: block("end_user"),
        finish: block("end_cmd"),
        air_on: block("air_on"),
        air_off: block("air_off"),
        safe_z: rapid_z(&block("start_user")).last().copied().unwrap_or(0.0),
        width: num(d, "Width").unwrap_or(WIDTH),
        height: num(d, "Height").unwrap_or(HEIGHT),
        s_max: num(set, "S_Scale").unwrap_or(1000.0),
    };
    if p.header.is_empty() || p.start.is_empty() || p.air_on.is_empty() || p.air_off.is_empty() || p.safe_z <= SLATS_Z || !raises_first(&p.end) {
        return Err(tr("this R1 profile is missing commands BurnCraft relies on (the start, the end, air assist, or a safe travel height).").into());
    }
    Ok(p)
}

/// The Z of each "G0 Z…" line.
fn rapid_z(code: &str) -> Vec<f64> {
    code.lines().filter_map(|l| l.trim().strip_prefix("G0 Z")?.split_whitespace().next()?.parse().ok()).collect()
}

/// Do these end commands lift the head before they move it sideways?
fn raises_first(code: &str) -> bool {
    let first = code.lines().map(str::trim).find(|l| l.starts_with("G0 ") || l.starts_with("G1 "));
    first.is_some_and(|l| l.starts_with("G0 Z"))
}

/// Bambu's profile is a zip (.lbvendor, .lbzip) with the LightBurn device in it; a bare .lbdev is text.
pub fn device_text(bytes: &[u8]) -> Result<String, String> {
    use std::io::Read;
    const MAX: u64 = 8 << 20;
    if !bytes.starts_with(b"PK") {
        return Ok(String::from_utf8_lossy(bytes).into_owned());
    }
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|_| tr("the file is damaged"))?;
    for i in 0..zip.len().min(1000) {
        let Ok(f) = zip.by_index(i) else { continue };
        if !f.name().is_ok_and(|n| n.to_ascii_lowercase().ends_with(".lbdev")) {
            continue;
        }
        let mut b = Vec::new();
        f.take(MAX + 1).read_to_end(&mut b).map_err(|e| e.to_string())?;
        if b.len() as u64 > MAX {
            return Err(tr("the device in it is too big").into());
        }
        return Ok(String::from_utf8_lossy(&b).into_owned());
    }
    Err(tr("there's no laser in it").into())
}

fn f3(v: f64) -> String {
    fmt_num((v * 1000.0).round() / 1000.0)
}

/// The job as a file for Bambu Suite.
pub fn file(job: &Job, dev: &Device) -> Result<String, String> {
    let p = dev.r1.profile.as_ref().ok_or(NO_PROFILE)?;
    if dev.rotary.enabled {
        return Err(tr("Rotary jobs aren't supported on the R1. Switch the rotary off, or use Bambu Suite.").into());
    }
    let z = dev.r1.z()?;
    if !job.moves.iter().any(|m| m.power > 0.0) {
        return Err(tr("Nothing to burn: no layer with Burn switched on has shapes inside the bed.").into());
    }
    let ok = |q: crate::geom::P2| (-0.001..=p.width + 0.001).contains(&q.x) && (-0.001..=p.height + 0.001).contains(&q.y);
    if !job.moves.iter().all(|m| ok(m.from) && ok(m.to)) {
        return Err(tf!("This job goes past the R1's work area ({0} × {1} mm). Set that size in Settings → Laser.", 0 = fmt_num(p.width), 1 = fmt_num(p.height)));
    }
    // a laser-off move at the travel speed is a G0; one at burning speed (overscan) stays a G1
    let rapid = |m: &crate::gcode::Move| m.power <= 0.0 && m.speed == dev.rapid_speed;
    // travel belongs to the layer that burns next
    let mut layers = vec![None; job.moves.len()];
    let mut next = None;
    for (i, m) in job.moves.iter().enumerate().rev() {
        if m.power > 0.0 {
            next = Some(m.layer);
        }
        layers[i] = next;
    }
    let secs: Vec<f64> = job.moves.iter().map(|m| m.from.dist(m.to) / m.speed.max(0.1)).collect();
    let total: f64 = secs.iter().sum::<f64>().max(1e-9);
    let travel = format!("F{}", fmt_num((dev.rapid_speed * 60.0).round()));

    let mut out = format!("{}\n; BurnCraft {} - Bambu Lab R1 (experimental)\n{}\nG90\n", p.header, env!("CARGO_PKG_VERSION"), p.start);
    let first = job.moves.iter().position(|m| !rapid(m)).unwrap_or(0);
    // over the first point at the travel height, then down to the material
    let a = job.moves[first].from;
    out.push_str(&format!("G0 X{} Y{} {travel}\nG0 Z{} F6000\n", f3(a.x), f3(a.y), f3(z)));
    let (mut air, mut pct, mut done) = (None, 0u32, secs[..first].iter().sum::<f64>());
    // what the last G1 said; a G0 changes the speed, so the next G1 says both again
    let (mut last_s, mut last_f) = (-1.0, -1.0);
    for (i, m) in job.moves.iter().enumerate().skip(first) {
        if let Some(l) = layers[i] {
            let want = job.air.contains(&l);
            if air != Some(want) {
                out.push_str(if want { &p.air_on } else { &p.air_off });
                out.push('\n');
                air = Some(want);
            }
        }
        if rapid(m) {
            let now = (done / total * 100.0) as u32;
            if now > pct {
                pct = now;
                out.push_str(&format!("M73 P{pct} R{}\n", ((total - done) / 60.0).ceil()));
            }
            out.push_str(&format!("G0 X{} Y{} {travel}\n", f3(m.to.x), f3(m.to.y)));
            (last_s, last_f) = (-1.0, -1.0);
        } else {
            let s = ((m.power as f64 * p.s_max).clamp(0.0, p.s_max) * 10.0).round() / 10.0;
            let f = (m.speed * 6000.0).round() / 100.0;
            out.push_str(&format!("G1 X{} Y{}", f3(m.to.x), f3(m.to.y)));
            if s != last_s {
                out.push_str(&format!(" S{}", fmt_num(s)));
            }
            if f != last_f {
                out.push_str(&format!(" F{}", fmt_num(f)));
            }
            out.push('\n');
            (last_s, last_f) = (s, f);
        }
        done += secs[i];
    }
    out.push_str(&format!("{}\n{}\n{}\n", p.air_off, p.finish, p.end));
    Ok(out)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::gcode::Controller;
    use crate::geom::p2;
    use crate::model::*;

    /// A stand-in for Bambu's profile, with the same parts.
    pub fn lbdev() -> serde_json::Value {
        serde_json::json!({"DeviceList": [{"DisplayName": "Bambu Lab R1", "Name": "Custom GCode", "Type": "None", "Width": 608, "Height": 303, "MirrorX": false, "MirrorY": false,
            "Settings": {"S_Scale": 1000, "Units": 1, "GCodeBlocks": {
                "header": ";profile header", "start_user": "G28 X\nG0 Z63 F6000\nG55\n;start", "end_user": ";end\nG0 Z63 F6000\nG0 X15 Y303 F18000\nM1018 L1", "end_cmd": "M400",
                "air_on": "M8 S100", "air_off": "M8 S0", "fire_on": "\n", "fire_off": "\n", "tool_off": "\n", "work_offset": " ", "metric_modal": " ", "safe_rapid": " ", "pierce": " ",
                "move_cut": "G1 [X]{x} [Y]{y} [Z]{z} [A]{rot} [S]{power} [F]{speed}", "move_rapid": "G0 [X]{x} [Y]{y} [Z]{z} [A]{rot} [F]{s}", "print_progress": "M73 P{progress_pcnt} R{remaining_minutes}"}}}]})
    }

    pub fn device() -> Device {
        let (d, notes) = crate::gcode::devices_from_lbdev(&lbdev().to_string()).unwrap();
        assert!(notes.is_empty());
        d[0].clone()
    }

    fn doc(boxes: &[(f64, f64, usize)]) -> Document {
        let mut d = Document::default();
        for (x, y, layer) in boxes {
            d.shapes.push(Shape::new(ShapeKind::Rect { w: 20.0, h: 10.0, cr: 0.0 }, crate::geom::Xform::translate(*x, *y), *layer));
            let c = d.cut_mut(*layer);
            (c.speed, c.max_power, c.air_assist) = (10.0, 80.0, *layer == 1);
        }
        d.sync_cuts();
        d
    }

    #[test]
    fn the_profile_sets_up_the_r1() {
        let d = device();
        assert_eq!((d.controller, d.name.as_str(), d.width, d.height, d.s_max, d.rapid_speed), (Controller::BambuR1, "Bambu Lab R1", 608.0, 303.0, 1000.0, 300.0));
        assert_eq!(d.r1.profile.as_ref().unwrap().safe_z, 63.0);
        // inside a zip, as Bambu ships it
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (n, t) in [("LightBurnSoftware.json", "{}".to_string()), ("abc.lbdev", lbdev().to_string())] {
            z.start_file(n, zip::write::SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut z, t.as_bytes()).unwrap();
        }
        assert_eq!(device_text(&z.finish().unwrap().into_inner()).unwrap(), lbdev().to_string());
        assert!(device_text(b"PKgarbage").is_err());
        // the profile is kept in the settings, the height isn't
        let mut d = d;
        d.r1.focus.thickness = 3.0;
        let back: R1 = serde_json::from_value(serde_json::to_value(&d.r1).unwrap()).unwrap();
        assert!(back.profile == d.r1.profile && back.focus == Focus::default());
    }

    #[test]
    fn a_profile_that_works_differently_is_refused() {
        for (k, v) in [("move_cut", "G1 X{x} Y{y} P{power}"), ("fire_on", "M3"), ("work_offset", "G54"), ("end_user", "G0 X15 Y303\nG0 Z63"), ("start_user", "G28"), ("header", "")] {
            let mut p = lbdev();
            p["DeviceList"][0]["Settings"]["GCodeBlocks"][k] = v.into();
            assert!(crate::gcode::devices_from_lbdev(&p.to_string()).is_err(), "{k}");
        }
    }

    #[test]
    fn the_height_follows_bambus_rules() {
        let mut r = device().r1;
        assert!(r.z().is_err(), "nothing entered");
        r.focus.thickness = 3.0;
        assert_eq!(r.z(), Ok(47.0));
        r.focus = Focus { measured: true, thickness: 3.0, distance: 32.54 };
        assert!((r.z().unwrap() - 47.19).abs() < 1e-9);
        for bad in [0.0, -1.0, 5.0, 60.0, f64::NAN] {
            r.focus.distance = bad;
            assert!(r.z().is_err(), "{bad}");
        }
        r.focus = Focus { thickness: 25.0, ..Focus::default() };
        assert!(r.z().is_err(), "above the travel height");
        r.profile = None;
        assert!(r.z().is_err());
    }

    #[test]
    fn a_job_is_bambus_commands_around_our_moves() {
        let mut dev = device();
        dev.r1.focus.thickness = 3.0;
        let job = crate::gcode::build_job(&doc(&[(100.0, 100.0, 0), (300.0, 200.0, 1)]), &dev, None);
        let g = file(&job, &dev).unwrap();
        let l: Vec<&str> = g.lines().collect();
        assert_eq!(l[0], ";profile header");
        assert!(g.trim_end().ends_with("M8 S0\nM400\n;end\nG0 Z63 F6000\nG0 X15 Y303 F18000\nM1018 L1"));
        // the profile picks the work coordinates and homes: nothing of ours may change that
        assert_eq!(l.iter().filter(|x| ["G54", "G21", "M3", "M4", "M5", "M2", "G92"].iter().any(|c| x.split_whitespace().any(|w| w == *c))).count(), 0);
        // across first, then down to the material, then burn
        let ours = &l[l.iter().position(|x| *x == "G90").unwrap() + 1..];
        assert!(ours[0].starts_with("G0 X") && ours[0].ends_with("F18000"));
        assert_eq!(ours[1], "G0 Z47 F6000");
        assert_eq!(g.matches("G0 Z47").count(), 1);
        // power and speed are said again after every travel move
        for w in ours.windows(2).filter(|w| w[0].starts_with("G0 X") && w[1].starts_with("G1")) {
            assert!(w[1].contains(" S800") && w[1].contains(" F600"), "{}", w[1]);
        }
        // air assist follows the layer
        assert!(g.find("\nM8 S0\n").unwrap() < g.find("\nM8 S100\n").unwrap());
        assert!(g.contains("\nM73 P"));
        // same moves as the preview
        assert_eq!(ours.iter().filter(|x| x.starts_with("G1")).count(), job.moves.iter().filter(|m| m.power > 0.0).count());
    }

    #[test]
    fn unsafe_jobs_are_not_written() {
        let mut dev = device();
        let job = crate::gcode::build_job(&doc(&[(100.0, 100.0, 0)]), &dev, None);
        assert!(file(&job, &dev).is_err(), "no height");
        dev.r1.focus.thickness = 3.0;
        assert!(file(&job, &dev).is_ok());
        assert!(file(&Job::default(), &dev).is_err(), "empty");
        let mut far = job.clone();
        far.moves[1].to = p2(609.0, 10.0);
        assert!(file(&far, &dev).is_err(), "off the bed");
        dev.rotary.enabled = true;
        assert!(file(&job, &dev).is_err(), "rotary");
        dev.rotary.enabled = false;
        dev.r1.profile = None;
        assert!(file(&job, &dev).is_err(), "no profile");
    }

    /// BURNCRAFT_R1_PROFILE=<Bambu's .lbvendor> checks the real file (it isn't ours to include).
    #[test]
    fn bambus_own_profile_is_understood() {
        let Ok(p) = std::env::var("BURNCRAFT_R1_PROFILE") else { return };
        let (d, _) = crate::gcode::devices_from_lbdev(&device_text(&std::fs::read(p).unwrap()).unwrap()).unwrap();
        let mut dev = d[0].clone();
        dev.r1.focus.thickness = 3.0;
        let mut design = doc(&[(100.0, 100.0, 0), (300.0, 200.0, 1), (500.0, 150.0, 2)]);
        design.cut_mut(2).mode = CutMode::Fill;
        let job = crate::gcode::build_job(&design, &dev, None);
        let g = file(&job, &dev).unwrap();
        if let Ok(out) = std::env::var("BURNCRAFT_R1_OUT") {
            std::fs::write(out, &g).unwrap();
        }
        assert!(g.contains("G0 Z47 F6000"));
    }
}

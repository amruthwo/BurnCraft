//! Interface languages.
//!
//! The English text in the code is the key: `tr("Save")` and `tf!("{n} shapes", n = count)` look it up in the
//! chosen language's file (lang/<code>.json) and show the English when it isn't there. See lang/README.md for
//! how to add a language. Job files, saved projects and engraved labels stay in English (`english`).

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::RwLock;

/// One language file: its code and contents.
const FILES: &[(&str, &str)] = &[
    ("de", include_str!("../lang/de.json")),
    ("es", include_str!("../lang/es.json")),
    ("fr", include_str!("../lang/fr.json")),
    ("nl", include_str!("../lang/nl.json")),
    ("pt", include_str!("../lang/pt.json")),
];

pub struct Catalog {
    pub code: &'static str,
    /// The language's own name for itself.
    pub name: String,
    /// Checked by someone who speaks it. Until then safety warnings stay in English.
    pub reviewed: bool,
    strings: HashMap<String, String>,
}

/// Every language file, read once.
pub fn catalogs() -> &'static [Catalog] {
    static ALL: std::sync::OnceLock<Vec<Catalog>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| FILES.iter().filter_map(|(code, text)| read(code, text).ok()).collect())
}

fn read(code: &'static str, text: &str) -> Result<Catalog, String> {
    let v: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let strings = v.get("strings").and_then(|s| s.as_object()).ok_or("no strings")?;
    Ok(Catalog {
        code,
        name: v.get("language").and_then(|n| n.as_str()).unwrap_or(code).to_string(),
        reviewed: v.get("reviewed").and_then(|r| r.as_bool()).unwrap_or(false),
        // an empty translation means "not done yet"
        strings: strings.iter().filter_map(|(k, t)| Some((k.clone(), t.as_str().filter(|t| !t.is_empty())?.to_string()))).collect(),
    })
}

static CURRENT: RwLock<Option<&'static Catalog>> = RwLock::new(None);

thread_local! {
    static ENGLISH: Cell<bool> = const { Cell::new(false) };
}

/// Use a language: its code, "en", or "" for the computer's own.
pub fn set(code: &str) {
    let c = if code.is_empty() { system() } else { catalogs().iter().find(|c| c.code == code) };
    if let Ok(mut cur) = CURRENT.write() {
        *cur = c;
    }
}

/// At start: the saved language, or for translators BURNCRAFT_LANG=<a language file> to see their work without
/// building BurnCraft.
pub fn start(code: &str) {
    set(code);
    #[cfg(not(target_arch = "wasm32"))]
    if let Ok(p) = std::env::var("BURNCRAFT_LANG") {
        match std::fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|t| read("file", &t)) {
            Ok(c) => {
                if let Ok(mut cur) = CURRENT.write() {
                    *cur = Some(Box::leak(Box::new(c)));
                }
            }
            Err(e) => eprintln!("could not use the language file {p}: {e}"),
        }
    }
}

/// Is a translation in use that no speaker has checked?
pub fn is_draft() -> bool {
    current().is_some_and(|c| !c.reviewed)
}

/// The computer's language, when there's a checked translation for it. An unchecked one has to be chosen.
fn system() -> Option<&'static Catalog> {
    let want = sys_locale::get_locale()?.to_ascii_lowercase();
    let want = want.split(['-', '_', '.']).next()?.to_string();
    catalogs().iter().find(|c| c.reviewed && c.code == want)
}

/// Run something with English text, whatever the interface language: for job files, saved projects and labels
/// that are burned.
pub fn english<T>(f: impl FnOnce() -> T) -> T {
    struct Back(bool);
    impl Drop for Back {
        fn drop(&mut self) {
            ENGLISH.set(self.0);
        }
    }
    let _back = Back(ENGLISH.replace(true));
    f()
}

/// Warnings that keep people safe around a laser. A wrong translation could hurt someone, so they're shown in
/// English until a speaker of the language has checked it.
pub fn is_safety(key: &str) -> bool {
    let k = key.to_ascii_lowercase();
    ["emergency stop", "on scrap", "not yet tested", "tested on a real", "tried on a real", "experimental", "stay with the laser", "beam", "eye protection", "unattended", "may not get through", "stop button", "power switch", "wrong power", "small steps", "low power", "an alarm", "frame first", "doesn't know", "soft limits", "stop the laser", "stops the laser", "home** first"].iter().any(|w| k.contains(w))
}

#[cfg(test)]
thread_local! {
    /// A language for one test only: `CURRENT` would change the text under the tests running beside it.
    static TEST_LANGUAGE: Cell<Option<&'static Catalog>> = const { Cell::new(None) };
}

fn current() -> Option<&'static Catalog> {
    #[cfg(test)]
    return TEST_LANGUAGE.get();
    #[cfg(not(test))]
    CURRENT.read().ok().and_then(|c| *c)
}

/// The text in the interface language, or as it is. When one English word has two meanings that other languages
/// tell apart, "##" and a note make them two texts: "Home##tab" is shown as "Home" in English.
pub fn tr(key: &str) -> &str {
    let english = key.split("##").next().unwrap_or(key);
    let Some(c) = current() else { return english };
    if ENGLISH.get() || (!c.reviewed && is_safety(key)) {
        return english;
    }
    c.strings.get(key).map(|s| s.as_str()).unwrap_or(english)
}

/// The text with its {name}s filled in; use it through `tf!`.
pub fn fill(key: &str, args: &[(&str, String)]) -> String {
    put(tr(key), args)
}

fn put(text: &str, args: &[(&str, String)]) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let mut rest = text;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let value = tail.find('}').and_then(|j| args.iter().find(|(k, _)| *k == &tail[1..j]).map(|(_, v)| (j, v)));
        match value {
            Some((j, v)) => {
                out.push_str(v);
                rest = &tail[j + 1..];
            }
            None => {
                out.push('{');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// `tf!("{n} shapes in {0}", n = count, 0 = name)`: translated text with values in it.
macro_rules! tf {
    ($key:literal $(, $name:tt = $value:expr)* $(,)?) => {
        $crate::lang::fill($key, &[$((stringify!($name), ($value).to_string())),*])
    };
}
pub(crate) use tf;

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// Text that reaches `tr` as a value rather than written in its call.
    const OTHER: &[&str] = &["Idle", "Run", "Hold", "Alarm", "Connected", "Not connected", "Path", "Rect", "Ellipse", "Bitmap", "Horizontal", "Vertical", "Aligned", "Parallel", "Perpendicular"];

    fn unescape(s: &str) -> String {
        let mut out = String::new();
        let mut c = s.chars().peekable();
        while let Some(ch) = c.next() {
            if ch != '\\' {
                out.push(ch);
                continue;
            }
            match c.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('u') => {
                    let hex: String = c.by_ref().skip(1).take_while(|x| *x != '}').collect();
                    out.push(u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32).unwrap());
                }
                Some('\n') => {
                    while c.peek().is_some_and(|x| x.is_whitespace()) {
                        c.next();
                    }
                }
                Some(x) => out.push(x),
                None => {}
            }
        }
        out
    }

    /// Every text the program can show, in the order it's found in the code.
    fn keys() -> Vec<String> {
        let mut files: Vec<_> = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src")).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|x| x == "rs") && !p.ends_with("lang.rs")).collect();
        files.sort();
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        let mut add = |k: String| {
            if k.chars().any(|c| c.is_alphabetic()) && seen.insert(k.clone()) {
                out.push(k);
            }
        };
        for f in files {
            let s = std::fs::read_to_string(f).unwrap();
            let mut at = 0;
            while let Some(i) = [s[at..].find("tr(\""), s[at..].find("tf!(\"")].into_iter().flatten().min() {
                let start = at + i + s[at + i..].find('"').unwrap() + 1;
                let own_word = !s[..at + i].ends_with(|c: char| c.is_alphanumeric() || c == '_');
                let mut end = start;
                while s.as_bytes()[end] != b'"' {
                    end += if s.as_bytes()[end] == b'\\' { 2 } else { 1 };
                }
                if own_word {
                    add(unescape(&s[start..end]));
                }
                at = end + 1;
            }
        }
        for a in crate::actions::Action::ALL {
            [a.label(), a.group(), a.tip()].into_iter().for_each(|t| add(t.into()));
        }
        for t in crate::app::RibbonTab::ALL {
            crate::ribbon::groups(t).iter().for_each(|g| add(g.0.into()));
        }
        crate::tour::texts().chain(OTHER.iter().copied()).chain(crate::help::texts()).for_each(|t| add(t.into()));
        out
    }

    fn places(s: &str) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        for part in s.split('{').skip(1) {
            if let Some((name, _)) = part.split_once('}') {
                if !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_') {
                    out.insert(name.to_string());
                }
            }
        }
        out
    }

    /// Each language file: nothing left over from text that's gone, and every {value} kept. A missing
    /// translation is fine (it shows in English); BURNCRAFT_UPDATE_LANG=1 adds and tidies the entries.
    /// Someone in a hurry must be able to tell the laser's buttons apart.
    #[test]
    fn laser_buttons_never_share_a_label() {
        for c in catalogs() {
            let mut seen = BTreeSet::new();
            for k in ["Home", "Frame", "Start", "Pause", "Resume", "Stop", "Connect", "Disconnect", "Unlock"] {
                let t = c.strings.get(k).map(|t| t.to_lowercase()).unwrap_or(k.to_lowercase());
                assert!(seen.insert(t), "lang/{}.json: {k:?} has the same label as another laser button", c.code);
            }
        }
    }

    #[test]
    fn notes_for_translators_are_not_shown() {
        english(|| assert_eq!((tr("Home##tab"), tr("Home")), ("Home", "Home")));
        assert!(keys().iter().any(|k| k == "Home##tab"));
    }

    #[test]
    fn language_files_match_the_program() {
        let keys = keys();
        assert!(keys.len() > 1000, "{}", keys.len());
        if std::env::var("BURNCRAFT_UPDATE_LANG").is_ok() {
            for e in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/lang")).unwrap() {
                let p = e.unwrap().path();
                if p.extension().is_none_or(|x| x != "json") {
                    continue;
                }
                let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
                let q = |s: &str| serde_json::to_string(s).unwrap();
                let rows: Vec<String> = keys.iter().map(|k| format!("    {}: {}", q(k), q(v["strings"][k].as_str().unwrap_or("")))).collect();
                std::fs::write(&p, format!("{{\n  \"language\": {},\n  \"reviewed\": {},\n  \"strings\": {{\n{}\n  }}\n}}\n", v["language"], v["reviewed"], rows.join(",\n"))).unwrap();
            }
            return;
        }
        let known: BTreeSet<&String> = keys.iter().collect();
        for (code, text) in FILES {
            let c = read(code, text).unwrap_or_else(|e| panic!("lang/{code}.json: {e}"));
            for (k, t) in &c.strings {
                assert!(known.contains(k), "lang/{code}.json has text that's no longer in the program (see lang/README.md): {k:?}");
                assert_eq!(places(k), places(t), "lang/{code}.json: the {{values}} differ in the translation of {k:?}");
                // the help's **bold** and `code`
                for m in ["**", "`"] {
                    assert_eq!(k.matches(m).count(), t.matches(m).count(), "lang/{code}.json: {m} in the translation of {k:?}");
                }
                assert_eq!((k.starts_with(' '), k.ends_with(' ')), (t.starts_with(' '), t.ends_with(' ')), "lang/{code}.json: spaces at the ends of {k:?}");
            }
        }
    }

    #[test]
    fn values_go_where_the_translation_puts_them() {
        let a = [("n", "3".to_string()), ("0", "bed {n}".to_string())];
        assert_eq!(put("{n} shapes off the {0}", &a), "3 shapes off the bed {n}");
        assert_eq!(put("{0}: {n}!", &a), "bed {n}: 3!");
        assert_eq!(put("a {b} { }", &a), "a {b} { }");
        assert_eq!(tf!("{n} of {0}", n = 1, 0 = "x"), "1 of x");
    }

    /// What the laser gets, what's saved and what's engraved must not depend on the interface language.
    #[test]
    fn job_files_projects_and_labels_are_the_same_in_every_language() {
        use crate::{calibrate, colony, gcode, k40, lbrn, r1, ruida};
        fn everything() -> Vec<(String, Vec<u8>)> {
            let mut out = Vec::new();
            for c in gcode::Controller::ALL {
                let dev = if c == gcode::Controller::BambuR1 { r1::tests::device() } else { gcode::Device { controller: c, ..Default::default() } };
                let mut docs = vec![("demo".to_string(), crate::app::demo_document(&dev))];
                // the demo's picture makes a very long job: leave it out
                docs[0].1.shapes.retain(|s| !matches!(s.kind, crate::model::ShapeKind::Bitmap { .. }));
                if c == gcode::Controller::Grbl {
                    for kind in calibrate::TestKind::ALL.into_iter().filter(|k| *k != calibrate::TestKind::Dither) {
                        let p = calibrate::TestParams { kind, ..Default::default() };
                        let test = calibrate::generate(&p, &dev);
                        docs.push((format!("{kind:?}"), test.clone()));
                        docs.push((format!("{kind:?} tile"), colony::on_tile(test, "Test", &calibrate::params_code(&p, 1, "2026-01-01"), 1, "2026-01-01").0));
                    }
                }
                for (name, doc) in docs {
                    let job = gcode::build_job(&doc, &dev, None);
                    let what = format!("{} {name}", c.id());
                    out.push((format!("{what} rd"), ruida::rd_file(&job, &dev)));
                    out.push((format!("{what} egv"), k40::job_egv(&job, &dev)));
                    if c == gcode::Controller::BambuR1 {
                        out.push((format!("{what} r1"), format!("{:?}", r1::file(&job, &dev).map_err(|_| "refused")).into_bytes()));
                    }
                    out.push((format!("{what} frame"), gcode::frame_gcode(&job, 100.0).unwrap_or_default().join("\n").into_bytes()));
                    out.push((format!("{what} gcode"), job.gcode.into_bytes()));
                    out.push((format!("{what} project"), lbrn::save_string(&doc, &[]).into_bytes()));
                }
            }
            out
        }
        let english = everything();
        for c in catalogs() {
            TEST_LANGUAGE.set(Some(c));
            assert_ne!(tr("Save"), "Save", "{} is in use", c.code);
            let other = everything();
            TEST_LANGUAGE.set(None);
            assert_eq!(english.len(), other.len());
            for ((what, a), (_, b)) in english.iter().zip(&other) {
                if a != b {
                    let (a, b) = (String::from_utf8_lossy(a), String::from_utf8_lossy(b));
                    let line = a.lines().zip(b.lines()).find(|(x, y)| x != y);
                    panic!("{}: {what} differs from English: {line:?}", c.code);
                }
            }
        }
    }

    #[test]
    fn safety_warnings_are_recognized() {
        for k in keys().iter().filter(|k| k.contains("Experimental:") || k.contains("Not yet tested") || k.contains("emergency")) {
            assert!(is_safety(k), "{k}");
        }
        assert!(!is_safety("Save the project"));
    }
}

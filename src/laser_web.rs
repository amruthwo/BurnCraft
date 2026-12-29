//! Web Serial in the browser: the same GRBL `Link` conversation, on a serial port the page opened itself.
//! Only Chromium browsers (Chrome, Edge, Opera) have Web Serial, and only on a secure (https) page.

use crate::lang::{tr, tf};
use crate::laser::{Cmd, Event, Link};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{spawn_local, JsFuture};
use web_sys::{ReadableStreamDefaultReader, Serial, SerialOptions, SerialPort, WakeLock, WakeLockSentinel, WakeLockType, WritableStreamDefaultWriter};

thread_local! {
    static COMMANDS: RefCell<VecDeque<Cmd>> = RefCell::new(VecDeque::new());
    static EVENTS: RefCell<VecDeque<Event>> = RefCell::new(VecDeque::new());
    /// The port the user picked: kept, so Connect can open it again without a new prompt.
    static CHOSEN: RefCell<Option<SerialPort>> = RefCell::new(None);
    static LABEL: RefCell<String> = RefCell::new(String::new());
    /// Held while connected: a screen that goes to sleep hides the tab, and a hidden tab slows its timers down.
    static WAKE: RefCell<Option<WakeLockSentinel>> = RefCell::new(None);
    static STARTED: Cell<bool> = Cell::new(false);
    /// A port is open: only then is the screen kept awake.
    static LINKED: Cell<bool> = Cell::new(false);
    /// A job is being sent: the browser asks before the page is closed or reloaded.
    static IN_JOB: Cell<bool> = Cell::new(false);
    static CONTEXT: RefCell<Option<egui::Context>> = RefCell::new(None);
}

/// Called once from `Laser::new`: starts the driver and offers a port the user allowed before.
pub fn start() {
    if STARTED.with(|s| s.replace(true)) {
        return;
    }
    watch_visibility();
    ask_before_leaving();
    spawn_local(driver());
    spawn_local(async {
        let Some(serial) = serial() else {
            emit(Event::Line(tr("This browser has no Web Serial, so a laser can't be connected here. Use Chrome or Edge on a computer.").into()));
            return;
        };
        if let Ok(ports) = JsFuture::from(serial.get_ports()).await {
            if ports.length() > 0 {
                choose(ports.get(0));
            }
        }
    });
}

/// Keep the window redrawing while the driver brings events in.
pub fn set_context(ctx: &egui::Context) {
    CONTEXT.with(|c| *c.borrow_mut() = Some(ctx.clone()));
}

pub fn send(c: Cmd) {
    COMMANDS.with(|q| q.borrow_mut().push_back(c));
}

pub fn event() -> Option<Event> {
    EVENTS.with(|q| q.borrow_mut().pop_front())
}

/// The port shown in the Laser panel; empty until one is chosen.
pub fn port_label() -> String {
    LABEL.with(|l| l.borrow().clone())
}

/// Whether this browser has Web Serial at all (Chrome, Edge and Opera do, on a secure page).
pub fn supported() -> bool {
    serial().is_some()
}

/// Ask the browser which serial port to use. Has to come from a click: the page needs the user's permission,
/// and the browser only shows that prompt while the click still counts as a user gesture.
pub fn choose_port() {
    let Some(serial) = serial() else {
        emit(Event::Line(tr("This browser has no Web Serial, so a laser can't be connected here. Use Chrome or Edge on a computer.").into()));
        return;
    };
    spawn_local(async move {
        match JsFuture::from(serial.request_port()).await {
            Ok(port) => choose(port),
            Err(e) if !cancelled(&e) => emit(Event::Line(tf!("Could not use that serial port: {0}", 0 = text(&e)))),
            Err(_) => {}
        }
    });
}

fn choose(port: SerialPort) {
    let label = label(&port);
    LABEL.with(|l| *l.borrow_mut() = label.clone());
    CHOSEN.with(|c| *c.borrow_mut() = Some(port));
    emit(Event::Line(tf!("Serial port: {label}. Press Connect.", label = label)));
}

/// One open port: GRBL lines go out through the writer, `reader` is where the answers come from.
struct Open {
    port: SerialPort,
    writer: WritableStreamDefaultWriter,
    reader: ReadableStreamDefaultReader,
}

/// The whole laser conversation. Every round ends waiting for the port's next bytes, which the browser keeps
/// delivering to a hidden tab (unlike timers, which a background tab slows to seconds or worse): so a job keeps
/// streaming at full speed while the tab is in the background.
async fn driver() {
    let mut link = Link::new();
    let mut open: Option<Open> = None;
    let mut waiting: Option<js_sys::Promise> = None;
    let mut last_status = now();
    let mut out = emit;
    loop {
        while let Some(c) = COMMANDS.with(|q| q.borrow_mut().pop_front()) {
            match c {
                Cmd::Connect { baud, marlin, buffered, .. } => {
                    close(&mut open, &mut waiting).await;
                    link.clear();
                    match open_port(baud).await {
                        Ok(o) => {
                            open = Some(o);
                            link.connect(marlin, buffered);
                            LINKED.with(|l| l.set(true));
                            emit(Event::Connected(port_label()));
                            spawn_local(hold_wake_lock());
                        }
                        Err(e) => emit(Event::Disconnected(e)),
                    }
                }
                Cmd::Disconnect => {
                    if let Some(o) = &open {
                        let _ = write(&o.writer, link.goodbye()).await;
                    }
                    close(&mut open, &mut waiting).await;
                    link.clear();
                    emit(Event::Disconnected(tr("Disconnected").into()));
                }
                Cmd::Send(lines) => link.queue(lines),
                Cmd::SendNow(lines) => link.send_now(lines),
                Cmd::Realtime(b) => {
                    if let (Some(b), Some(o)) = (link.realtime(b, &mut out), &open) {
                        let _ = write(&o.writer, &[b]).await;
                    }
                }
                Cmd::ClearQueue => link.clear(),
            }
        }
        let mut lost = false;
        if let Some(o) = &open {
            let mut bytes = link.take_raw();
            while let Some(line) = link.next(&mut out) {
                bytes.extend(line.as_bytes());
                bytes.push(b'\n');
            }
            if !bytes.is_empty() {
                lost = write(&o.writer, &bytes).await.is_err();
            }
            if !lost && now() - last_status > 250.0 {
                if let Some(q) = link.poll() {
                    lost = write(&o.writer, q.as_bytes()).await.is_err();
                }
                last_status = now();
            }
        }
        IN_JOB.with(|j| j.set(link.in_job()));
        if lost {
            close(&mut open, &mut waiting).await;
            link.lost(&mut out);
            emit(Event::Disconnected(tr("Connection lost: the laser was unplugged, switched off, or another program took the port.").into()));
        }
        // wait for the laser's next bytes (an object, `{done, value}`), or the tick: no timer in the data path
        let tick = timer(if open.is_some() { 250 } else { 500 });
        let wait = match &open {
            Some(o) => {
                let read = match waiting.take() {
                    Some(p) => p,
                    None => o.reader.read(),
                };
                waiting = Some(read.clone());
                js_sys::Promise::race(&js_sys::Array::of2(&read, &tick))
            }
            None => tick,
        };
        match JsFuture::from(wait).await {
            Ok(v) if v.is_object() => {
                waiting = None;
                if field(&v, "done").as_bool().unwrap_or(false) {
                    close(&mut open, &mut waiting).await;
                    link.lost(&mut out);
                    emit(Event::Disconnected(tr("The serial port was closed.").into()));
                } else {
                    let value = field(&v, "value");
                    if !value.is_null() && !value.is_undefined() {
                        link.feed(&js_sys::Uint8Array::new(&value).to_vec(), &mut out);
                    }
                }
            }
            Ok(_) => {} // the tick: nothing arrived from the laser
            Err(e) => {
                close(&mut open, &mut waiting).await;
                link.lost(&mut out);
                emit(Event::Disconnected(tf!("Connection lost: {0}", 0 = text(&e))));
            }
        }
    }
}

async fn open_port(baud: u32) -> Result<Open, String> {
    let Some(port) = CHOSEN.with(|c| c.borrow().clone()) else {
        return Err(tr("Choose the laser's serial port first: press \"Choose port…\" in the Laser panel.").into());
    };
    // a port left open by a cable that was unplugged can't be opened again until it is closed
    if !port.readable().is_null() {
        let _ = JsFuture::from(port.close()).await;
    }
    JsFuture::from(port.open(&SerialOptions::new(baud))).await.map_err(|e| tf!("The browser couldn't open the port at {baud} baud: {0}", baud = baud, 0 = text(&e)))?;
    // from here on a failure has to give the port back (its streams unlocked, closed), or every later Connect
    // finds it "already open" until the page is reloaded
    let Ok(reader) = port.readable().get_reader().dyn_into::<ReadableStreamDefaultReader>() else {
        let _ = JsFuture::from(port.close()).await;
        return Err(tr("the browser gave no reader for the serial port").to_string());
    };
    let writer = match port.writable().get_writer() {
        Ok(w) => w,
        Err(e) => {
            let _ = JsFuture::from(reader.cancel()).await;
            reader.release_lock();
            let _ = JsFuture::from(port.close()).await;
            return Err(tf!("the browser gave no writer for the serial port: {0}", 0 = text(&e)));
        }
    };
    let o = Open { port, writer, reader };
    if write(&o.writer, b"\r\n\r\n").await.is_err() {
        release(o).await;
        return Err(tr("the port didn't take the first bytes").to_string());
    }
    Ok(o)
}

async fn close(open: &mut Option<Open>, waiting: &mut Option<js_sys::Promise>) {
    *waiting = None;
    LINKED.with(|l| l.set(false));
    if let Some(sentinel) = WAKE.with(|w| w.borrow_mut().take()) {
        let _ = JsFuture::from(sentinel.release()).await;
    }
    let Some(o) = open.take() else { return };
    release(o).await;
}

/// Give a port back: cancel a read still waiting for the laser, unlock both streams and close it. Each step
/// is tried even if one before it failed (after a read error the stream is already errored and cancel fails).
async fn release(o: Open) {
    let _ = JsFuture::from(o.reader.cancel()).await;
    o.reader.release_lock();
    o.writer.release_lock();
    let _ = JsFuture::from(o.port.close()).await;
}

async fn write(writer: &WritableStreamDefaultWriter, bytes: &[u8]) -> Result<(), ()> {
    let chunk = js_sys::Uint8Array::from(bytes);
    JsFuture::from(writer.write_with_chunk(chunk.as_ref())).await.map(|_| ()).map_err(|_| ())
}

async fn hold_wake_lock() {
    let Some(lock) = wake_lock() else { return };
    if !visible() || WAKE.with(|w| w.borrow().is_some()) {
        return;
    }
    if let Ok(sentinel) = JsFuture::from(lock.request(WakeLockType::Screen)).await {
        // disconnected while the browser was granting it: let it go again
        if !LINKED.with(|l| l.get()) || WAKE.with(|w| w.borrow().is_some()) {
            let _ = JsFuture::from(sentinel.release()).await;
            return;
        }
        WAKE.with(|w| *w.borrow_mut() = Some(sentinel));
    }
}

/// The browser drops the wake lock whenever the page is hidden, so take it again when it comes back.
fn watch_visibility() {
    let Some(doc) = web_sys::window().and_then(|w| w.document()) else { return };
    let cb = Closure::<dyn FnMut()>::new(|| {
        if visible() && LINKED.with(|l| l.get()) {
            spawn_local(hold_wake_lock());
        }
    });
    let _ = doc.add_event_listener_with_callback("visibilitychange", cb.as_ref().unchecked_ref());
    cb.forget();
}

/// Closing the page in the middle of a job would leave the laser without commands, maybe with the beam on.
fn ask_before_leaving() {
    let Some(w) = web_sys::window() else { return };
    let cb = Closure::<dyn FnMut(web_sys::Event)>::new(|e: web_sys::Event| {
        if IN_JOB.with(|j| j.get()) {
            e.prevent_default();
            let _ = js_sys::Reflect::set(&e, &"returnValue".into(), &"1".into());
        }
    });
    let _ = w.add_event_listener_with_callback("beforeunload", cb.as_ref().unchecked_ref());
    cb.forget();
}

fn visible() -> bool {
    match web_sys::window().and_then(|w| w.document()) {
        Some(doc) => doc.visibility_state() == web_sys::VisibilityState::Visible,
        None => true,
    }
}

fn serial() -> Option<Serial> {
    let s = web_sys::window()?.navigator().serial();
    (!s.is_null() && !s.is_undefined()).then_some(s)
}

fn wake_lock() -> Option<WakeLock> {
    let w = web_sys::window()?.navigator().wake_lock();
    (!w.is_null() && !w.is_undefined()).then_some(w)
}

fn label(port: &SerialPort) -> String {
    let info = port.get_info();
    match (info.get_usb_vendor_id(), info.get_usb_product_id()) {
        (Some(v), Some(p)) => format!("USB serial {v:04x}:{p:04x}"),
        _ => tr("Serial port").to_string(),
    }
}

fn emit(e: Event) {
    EVENTS.with(|q| q.borrow_mut().push_back(e));
    CONTEXT.with(|c| {
        if let Some(ctx) = &*c.borrow() {
            ctx.request_repaint();
        }
    });
}

fn now() -> f64 {
    js_sys::Date::now()
}

fn timer(ms: i32) -> js_sys::Promise {
    js_sys::Promise::new(&mut |resolve: js_sys::Function, _reject: js_sys::Function| {
        if let Some(w) = web_sys::window() {
            let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms);
        }
    })
}

fn field(v: &JsValue, name: &str) -> JsValue {
    js_sys::Reflect::get(v, &JsValue::from_str(name)).unwrap_or(JsValue::UNDEFINED)
}

/// What the browser said went wrong, in a line.
fn text(e: &JsValue) -> String {
    e.as_string().or_else(|| field(e, "message").as_string()).unwrap_or_else(|| format!("{e:?}"))
}

/// The user closed the port picker, which isn't an error worth a message.
fn cancelled(e: &JsValue) -> bool {
    matches!(field(e, "name").as_string().unwrap_or_default().as_str(), "NotFoundError" | "AbortError")
}

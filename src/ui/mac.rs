//! What a Mac expects of a program and winit does not do: files opened in the Finder, a question before Cmd+Q takes
//! unsaved work along, the mouse while files are dragged in.
use crate::lock::Mutex;
use crate::ui::{Editor, keys};
use block2::RcBlock;
use eframe::egui::{Context, Event, Key, Modifiers, PointerButton, Pos2, ViewportCommand, pos2};
use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
use objc2::{MainThreadMarker, ffi, sel};
use objc2_app_kit::{NSApplication, NSApplicationWillFinishLaunchingNotification, NSEvent, NSEventModifierFlags, NSScreen};
use objc2_foundation::{NSActivityOptions, NSArray, NSDictionary, NSNotificationCenter, NSProcessInfo, NSURL, NSUserDefaults, ns_string};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

/// files the Finder wants opened
static FILES: Mutex<Vec<PathBuf>> = Mutex::new(vec![]);
/// Cmd+Q, or the Mac is shut down
static QUIT: AtomicBool = AtomicBool::new(false);
/// nothing is lost when the program ends right now
static FREE: AtomicBool = AtomicBool::new(true);
static WINDOW: OnceLock<Context> = OnceLock::new();

/// Before the window is made.
pub fn prepare() {
    let no = NSDictionary::from_slices(
        // The first would open the files of the command line a second time. With the second a held key offers accents and does not repeat.
        &[ns_string!("NSTreatUnknownArgumentsAsOpen"), ns_string!("ApplePressAndHoldEnabled")],
        &[ns_string!("NO") as &AnyObject, ns_string!("NO")],
    );
    unsafe { NSUserDefaults::standardUserDefaults().registerDefaults(&no) };
    // a hidden window is slowed down otherwise, and its export with it
    let info = NSProcessInfo::processInfo();
    let awake = info.beginActivityWithOptions_reason(NSActivityOptions::UserInitiatedAllowingIdleSystemSleep, ns_string!("editing video"));
    std::mem::forget(awake);
    // files to open arrive before the window does, and only now winit's delegate is there to be taught
    let teach = RcBlock::new(|_| {
        let Some(class) = AnyClass::get(c"WinitApplicationDelegate") else { return };
        let class = class as *const AnyClass as *mut AnyClass;
        unsafe {
            let open: Imp = std::mem::transmute(open as extern "C-unwind" fn(_, _, _, _));
            let quit: Imp = std::mem::transmute(quit as extern "C-unwind" fn(_, _, _) -> _);
            ffi::class_addMethod(class, sel!(application:openURLs:), open, c"v@:@@".as_ptr());
            ffi::class_addMethod(class, sel!(applicationShouldTerminate:), quit, c"Q@:@".as_ptr());
        }
        // the system asks a delegate only once what it can do
        let app = NSApplication::sharedApplication(MainThreadMarker::new().unwrap());
        let winit = app.delegate();
        app.setDelegate(None);
        app.setDelegate(winit.as_deref());
    });
    let center = NSNotificationCenter::defaultCenter();
    unsafe { center.addObserverForName_object_queue_usingBlock(Some(NSApplicationWillFinishLaunchingNotification), None, None, &teach) };
}

extern "C-unwind" fn open(_: &AnyObject, _: Sel, _: &AnyObject, urls: &NSArray<NSURL>) {
    let files = urls.iter().filter(|u| u.isFileURL()).filter_map(|u| Some(PathBuf::from(u.path()?.to_string())));
    FILES.lock().unwrap().extend(files);
    WINDOW.get().iter().for_each(|w| w.request_repaint());
}

/// 0 is "not now", 1 is "yes". Then winit ends as if the window had been closed.
extern "C-unwind" fn quit(_: &AnyObject, _: Sel, _: &AnyObject) -> usize {
    if FREE.load(Ordering::Relaxed) {
        return 1;
    }
    QUIT.store(true, Ordering::Relaxed);
    WINDOW.get().iter().for_each(|w| w.request_repaint());
    0
}

/// Once per frame. Gives the files that were opened in the Finder.
pub fn frame(ed: &Editor, ctx: &Context) -> Vec<PathBuf> {
    let _ = WINDOW.set(ctx.clone());
    FREE.store(!ed.unsaved() && !ed.export.running(), Ordering::Relaxed);
    // the event says what was held with it, a quick finger has let go of everything by now
    let cmd_w = |e: &Event| matches!(e, Event::Key { key: Key::W, pressed: true, modifiers: m, .. } if m.matches_exact(Modifiers::COMMAND));
    let close = ctx.input(|i| i.events.iter().any(cmd_w)) && !keys::RECORDING.load(Ordering::Relaxed);
    if QUIT.swap(false, Ordering::Relaxed) || close {
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }
    std::mem::take(&mut FILES.lock().unwrap())
}

/// Ctrl and a click is the right button of a mouse that has only one. It stays that until it is let go.
pub fn right_click(events: &mut [Event]) {
    static HELD: AtomicBool = AtomicBool::new(false);
    for e in events {
        if let Event::PointerButton { button: button @ PointerButton::Primary, pressed, modifiers, .. } = e {
            let right = if *pressed { modifiers.ctrl && !modifiers.mac_cmd } else { HELD.load(Ordering::Relaxed) };
            HELD.store(right && *pressed, Ordering::Relaxed);
            if right {
                *button = PointerButton::Secondary;
            }
        }
    }
}

/// where the mouse is on the desktop, in egui's points, and which keys are down
pub fn mouse(ctx: &Context) -> Option<(Pos2, Modifiers)> {
    // counted from the lower left corner of the first screen
    let height = NSScreen::screens(MainThreadMarker::new()?).firstObject()?.frame().size.height;
    let (at, held) = (NSEvent::mouseLocation(), NSEvent::modifierFlags_class());
    let has = |k| held.contains(k);
    let cmd = has(NSEventModifierFlags::Command);
    let keys = Modifiers {
        alt: has(NSEventModifierFlags::Option),
        ctrl: has(NSEventModifierFlags::Control),
        shift: has(NSEventModifierFlags::Shift),
        mac_cmd: cmd,
        command: cmd,
    };
    Some((pos2(at.x as f32, (height - at.y) as f32) / ctx.zoom_factor(), keys))
}

/// Start the program anew, the way the Finder does it.
pub fn again(exe: &Path, file: Option<&Path>) {
    let mut c = match crate::update::bundle(exe) {
        Some(app) => {
            let mut c = Command::new("open");
            c.args(["-n", "-a"]).arg(app);
            c
        }
        None => Command::new(exe),
    };
    let _ = c.args(file).spawn();
}

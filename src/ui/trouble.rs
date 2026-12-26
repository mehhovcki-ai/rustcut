//! When rustcut runs into a bug of its own: say so, go on, and make it easy to report.
use crate::checkup::tidy;
use crate::crash::{self, place};
use crate::lock::Mutex;
use crate::ui::widgets::{big, main, modal};
use crate::ui::{Editor, config_dir, export, theme};
use eframe::egui::{self, RichText, ScrollArea};

/// what went wrong and was not shown yet, with the place in the code
static SEEN: Mutex<Vec<(String, String)>> = Mutex::new(vec![]);
/// what the last run died of
static BEFORE: Mutex<Option<String>> = Mutex::new(None);
const ISSUES: &str = "https://github.com/rustcut/rustcut/issues/new";

// stays English
/// From here on every panic is noted, on whatever thread. Without this one in the background ends in silence.
pub fn watch(ctx: &egui::Context) {
    *BEFORE.lock().unwrap() = crash::left(&config_dir());
    #[cfg(target_os = "macos")]
    crash::learn(); // the graphics have brought more libraries
    let (before, ctx) = (std::panic::take_hook(), ctx.clone());
    std::panic::set_hook(Box::new(move |p| {
        before(p);
        let what = p.payload_as_str().unwrap_or("something unknown");
        note(what.into(), p.location().map_or(String::new(), |l| place(l.file(), l.line())));
        // asking for a new picture takes locks of the window, and this may be in the middle of one
        let ctx = ctx.clone();
        std::thread::spawn(move || ctx.request_repaint());
    }));
}

fn note(what: String, place: String) {
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    // one that comes back with every picture is one
    if seen.len() < 10 && !seen.iter().any(|s| s.1 == place) {
        seen.push((what, place));
    }
}

// stays English
/// for a report that everybody can read: no names, no folders
fn report(errors: &[(String, String)], card: &str) -> String {
    let (version, os, arch) = (env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH);
    let errors: Vec<String> = errors.iter().map(|(what, place)| format!("{}\n{place}", tidy(what))).collect();
    format!("rustcut {version}, {os} {arch}\n{card}\n\n{}", errors.join("\n\n"))
}

// stays English
/// a new issue with everything filled in, the user still has to send it
fn issue(report: &str) -> String {
    let code = |s: &str| {
        s.bytes().fold(String::new(), |out, b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' => out + &(b as char).to_string(),
            _ => out + &format!("%{b:02X}"),
        })
    };
    // the first line behind those about the computer
    let what: String =
        report.lines().nth(if report.contains("\nthread ") { 1 } else { 3 }).unwrap_or("a problem").chars().take(80).collect();
    // long addresses do not get through everywhere
    let report: String = report.chars().take(1200).collect();
    let body = format!("What I did just before:\n\n\n```\n{report}\n```\n");
    format!("{ISSUES}?title={}&body={}", code(&what), code(&body))
}

pub fn show(ed: &mut Editor, ctx: &egui::Context) {
    let seen = SEEN.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let before = BEFORE.lock().unwrap_or_else(|e| e.into_inner()).clone().filter(|_| seen.is_empty());
    if seen.is_empty() && before.is_none() {
        return;
    }
    let report = before.as_ref().map_or_else(|| report(&seen, &ed.renderer.gpu.name), |b| format!("{b}\n\n{}", ed.renderer.gpu.name));
    let r = modal(ctx, "trouble", 460.0, |ui| {
        if before.is_some() {
            ui.heading(t!("rustcut crashed the last time"));
            ui.add_space(4.0);
            ui.label(t!("Your projects save themselves, so at most the last few seconds are gone."));
            ui.label(t!("This is what is known about the crash. It has no names, files or folders in it, and helps to find the reason."));
        } else {
            ui.heading(t!("Ooops, we have just encountered a problem!"));
            ui.add_space(4.0);
            ui.label(t!("rustcut will try its best to continue working as intended, but some things may not work right."));
            ui.label(t!("It is best to undo your last change and restart rustcut."));
        }
        ui.add_space(6.0);
        egui::Frame::new().fill(theme::BACK).inner_margin(8.0).show(ui, |ui| {
            ScrollArea::vertical().max_height(120.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(&report).color(theme::DIM));
            });
        });
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if ui.add(big("Copy error")).clicked() {
                ui.ctx().copy_text(report.clone());
                ed.say("Copied");
            }
            if ui
                .add(big("Open issue"))
                .on_hover_text(t!("Opens the page in your browser. Nothing is sent before you press the button there"))
                .clicked()
            {
                export::open_page(&issue(&report));
            }
            if ui.add(main("OK")).clicked() {
                ui.close();
            }
        });
    });
    if r.should_close() {
        match before {
            Some(_) => *BEFORE.lock().unwrap_or_else(|e| e.into_inner()) = None,
            None => SEEN.lock().unwrap_or_else(|e| e.into_inner()).clear(),
        }
    }
}

/// Nothing can be opened without ffmpeg, so it is told before somebody drops ten videos.
pub fn no_ffmpeg(ed: &mut Editor, ctx: &egui::Context) {
    let Some(l) = ed.lacks.clone() else { return };
    let r = modal(ctx, "no ffmpeg", 460.0, |ui| {
        ui.heading(t!("rustcut can not open videos yet"));
        ui.add_space(4.0);
        ui.label(&l.why);
        ui.add_space(6.0);
        ui.label(&l.what_to_do);
        if let Some(c) = l.command {
            ui.add_space(4.0);
            egui::Frame::new().fill(theme::BACK).inner_margin(8.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(egui::Label::new(c).selectable(true));
            });
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if ui.add(main("Try again")).on_hover_text(t!("Closes this window when it works now")).clicked() {
                ed.look_for_ffmpeg();
            }
            if let Some(c) = l.command
                && ui.add(big("Copy the line")).clicked()
            {
                ui.ctx().copy_text(c.into());
                ed.say("Copied");
            }
            if ui.add(big("Close")).clicked() {
                ui.close();
            }
        });
    });
    if r.should_close() {
        ed.lacks = None;
    }
}

#[test]
fn reports_can_be_public() {
    let lib = "/home/somebody/.cargo/registry/src/index.crates.io-1/wgpu-30.0.0/src/a.rs";
    assert_eq!(
        (place(lib, 3).as_str(), place("src\\ui\\x.rs", 7).as_str()),
        ("at index.crates.io-1/wgpu-30.0.0/src/a.rs:3", "at src/ui/x.rs:7")
    );
    let e = [("C:\\Users\\Some One\\Videos\\a.mp4: broken & gone".to_string(), "at src/x.rs:7".to_string())];
    let r = report(&e, "A card");
    assert!(r.contains("broken") && r.contains("src/x.rs:7") && !r.contains("Some One"), "{r}");
    let url = issue(&r);
    assert!(url.starts_with(&format!("{ISSUES}?title=")) && !url.contains([' ', '\n', '"', '`']));
    assert_eq!(url.matches('&').count(), 1, "{url}");
}

//! Materials are exact, always the same, and look the same in the player and the export.
use super::tests::far;
use super::*;
use crate::media::tests::make;
use crate::model::*;

fn preset(name: &str) -> &'static MaterialPreset {
    MATERIAL_PRESETS.iter().find(|p| p.name == name).unwrap()
}

/// a project that shows only this one, 5 seconds long
pub fn only(p: &MaterialPreset, (w, h): (u32, u32)) -> Project {
    let mut all = Project { w, h, magnetic: false, ..Default::default() };
    all.tracks[0].clips.push(Clip { id: 7, ..p.clip(all.fps, 0) });
    all.next_id = 8;
    all
}

fn shot(r: &mut Renderer, p: &Project, f: i64, size: (u32, u32)) -> Vec<u8> {
    assert!(r.draw(p, f, size, true));
    let gpu = r.gpu.clone();
    r.grab(false).read(&gpu).unwrap()
}

#[test]
fn plain_colours_are_exact_to_the_last_corner() {
    let mut r = Renderer::new(Gpu::headless().unwrap());
    for (name, want) in [("White", [255; 3]), ("Black", [0; 3]), ("Grey", [128; 3]), ("Green screen", [0, 177, 64])] {
        for size in [(320, 180), (90, 160), (101, 101)] {
            let mut p = only(preset(name), size);
            let px = shot(&mut r, &p, 3, size);
            assert!(px.chunks(4).all(|c| c[..3] == want), "{name} at {size:?}: {:?}", &px[..4]);
            // another format of the canvas is filled as well
            (p.w, p.h) = (size.1, size.0);
            let px = shot(&mut r, &p, 3, (size.1, size.0));
            assert!(px.chunks(4).all(|c| c[..3] == want), "{name} turned");
        }
    }
}

#[test]
fn every_preset_draws_the_same_picture_every_time() {
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    for m in &MATERIALS {
        if let Err(e) = r.chain.load(&gpu, m) {
            panic!("{}: {e}", m.key);
        }
    }
    let small = (320, 180);
    // these stand still
    let still = ["mat_solid", "mat_gradient", "mat_paper", "mat_pattern", "mat_bars", "mat_shape", "mat_path"];
    for m in &MATERIAL_PRESETS {
        let p = only(m, small);
        let now = shot(&mut r, &p, 40, small);
        let later = shot(&mut r, &p, 77, small);
        let mut other = Renderer::new(gpu.clone());
        assert!(shot(&mut other, &p, 40, small) == now, "{} is another one in the export", m.name);
        let moves = !still.contains(&m.kind) || m.values.iter().any(|v| ["moves", "speed"].contains(&v.0));
        assert_eq!(now != later, moves, "{}", m.name);
        // the dots of a broken television are smaller than these pixels, there is nothing to compare
        if m.kind != "mat_static" {
            let big = shot(&mut r, &p, 40, (1280, 720));
            assert!(far(&big, &now, 320, 4) < 8.0, "{} at another size: {}", m.name, far(&big, &now, 320, 4));
        }
        // after a cut it goes on
        let mut q = p.clone();
        q.split(7, 30).unwrap();
        assert!(shot(&mut r, &q, 40, small) == now, "{} jumps at a cut", m.name);
    }
}

#[test]
fn one_can_look_through_what_belongs_on_top() {
    let mut r = Renderer::new(Gpu::headless().unwrap());
    let size = (320, 180);
    let mut p = only(preset("White"), size);
    let at = |px: &[u8], x: usize, y: usize| [0, 1, 2].map(|i| px[(y * 320 + x) * 4 + i]);
    // one nobody knows is not seen, the rest of the picture is
    p.place_above(Clip {
        id: 9,
        ..Clip::new(9, Kind::Material(VisualEffect { kind: "mat_hologram".into(), ..preset("White").make() }), 0, 90)
    });
    let px = shot(&mut r, &p, 5, size);
    assert!(px.iter().all(|c| *c == 255));
    p.clip_mut(9).unwrap().kind = Kind::Material(preset("Timer").make());
    let px = shot(&mut r, &p, 5, size);
    assert_eq!(at(&px, 5, 5), [255; 3]);
    // the box: 60 % of 16 over white, graphics cards round differently
    let boxed = at(&px, 160, 65);
    assert!(boxed.iter().all(|c| c.abs_diff(112) <= 2), "{boxed:?}");

    // the bar is as full as the clip is far
    let mut p = only(preset("Progress bar"), size);
    let orange = |px: &[u8]| (0..320).filter(|x| at(px, *x, 172)[0] > 240).count() as f32 / 320.0;
    for f in [0, 37, 75, 149] {
        let part = orange(&shot(&mut r, &p, f, size));
        assert!((part - 0.94 * f as f32 / 150.0).abs() < 0.02, "{part} at frame {f}");
    }
    p.trim_end(7, 300, false);
    assert!((orange(&shot(&mut r, &p, 150, size)) - 0.47).abs() < 0.02, "a longer clip fills it more slowly");
}

#[test]
fn title_plates_keep_clear_edges_and_editable_fills() {
    let mut r = Renderer::new(Gpu::headless().unwrap());
    let size = (320, 180);
    let at = |px: &[u8], x: usize, y: usize| [0, 1, 2].map(|i| px[(y * 320 + x) * 4 + i]);
    let mut p = only(preset("White"), size);
    p.place_on_top(Clip { id: 8, ..preset("Lower third").clip(p.fps, 0) });
    let px = shot(&mut r, &p, 5, size);
    assert_eq!(at(&px, 5, 5), [255; 3]);
    assert!(at(&px, 90, 150)[0] < 80);

    let c = p.clip_mut(8).unwrap();
    preset("Chat bubble").put(c);
    let red = c.material().unwrap().slot("colour", 0).unwrap();
    c.anim_mut(red).unwrap().keys = [(0, 1.0), (30, 0.0)].map(|(t, v)| Key { t, v, ease: Ease::Linear }).into();
    let q: Project = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
    let px = shot(&mut r, &q, 30, size);
    assert_eq!(at(&px, 160, 90), [0, 255, 255]);
    assert_eq!(at(&px, 5, 5), [255; 3]);
}

#[test]
fn clock_faces_and_ring_respond_to_their_controls() {
    let mut r = Renderer::new(Gpu::headless().unwrap());
    let size = (320, 180);
    for name in ["Digital timer", "Ring countdown"] {
        let mut p = only(preset(name), size);
        let digits = shot(&mut r, &p, 33, size);
        let c = p.clip_mut(7).unwrap();
        let face = c.material().unwrap().slot("face", 0).unwrap();
        c.anim_mut(face).unwrap().v = 0.0;
        let rounded = shot(&mut r, &p, 33, size);
        let changed = digits.iter().zip(rounded).filter(|(a, b)| a.abs_diff(*b) > 25).count();
        assert!(changed > 100, "{name}");
    }
    let p = only(preset("Progress ring"), size);
    let half = shot(&mut r, &p, 75, size);
    let green = |x: usize| half[(90 * 320 + x) * 4 + 1];
    assert!(green(206) > 200 && green(113) < 100);
}

/// `cargo test material_sheet -- --ignored` draws all presets into shots/materials.png, and each at full size in both formats
/// into shots/material-*.png. `ONLY=stars` draws only those with that in the name, `AT=2.3` another second.
#[test]
#[ignore]
fn material_sheet() {
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let only_these = std::env::var("ONLY").unwrap_or_default().to_lowercase();
    let secs: f64 = std::env::var("AT").ok().and_then(|s| s.parse().ok()).unwrap_or(2.2);
    std::fs::create_dir_all("shots").unwrap();
    for m in MATERIAL_PRESETS.iter().filter(|m| m.name.to_lowercase().contains(&only_these)) {
        let mut tall = None;
        for size in [(1920, 1080), (1080, 1920)] {
            let mut p = only(m, size);
            if m.top && m.kind != "mat_leader" {
                // something to lie on
                let c = Clip { id: 9, ..preset("Aurora").clip(p.fps, 0) };
                p.place_under(c);
            }
            let start = std::time::Instant::now();
            for f in 0..20 {
                r.draw(&p, f, size, true);
            }
            r.grab(false).read(&gpu).unwrap();
            let each = start.elapsed().as_secs_f64() * 50.0;
            let raw = std::env::temp_dir().join(format!("rustcut-materials-{}", std::process::id()));
            std::fs::write(&raw, shot(&mut r, &p, (secs * p.fps.f64()) as i64, size)).unwrap();
            let name = m.name.replace(' ', "-");
            let file = std::path::PathBuf::from(format!("shots/material-{name}{}.png", if size.0 > size.1 { "" } else { "-tall" }));
            let s = format!("{}x{}", size.0, size.1);
            make(&["-f", "rawvideo", "-pix_fmt", "rgba", "-s", &s, "-i", raw.to_str().unwrap(), "-pix_fmt", "rgb24"], &file);
            std::fs::remove_file(raw).unwrap();
            println!("{:22} {s} {each:.1} ms", m.name);
            tall = Some(file);
        }
        assert!(tall.is_some());
    }
}

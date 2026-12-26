//! What the graphics driver has to build before something is drawn for the first time. That can take longer than a dozen
//! pictures, so for the window a thread does it, and the picture that needs it waits without holding up anything else.
use super::*;

/// what many projects need and is made in no time, but on some drivers not
pub(super) type Basics = (wgpu::RenderPipeline, [wgpu::RenderPipeline; 2], MaskPainter, Blur, HashMap<&'static str, chain::Pipes>);

fn kinds<'a>(clips: impl Iterator<Item = &'a Clip>) -> impl Iterator<Item = &'static EffectKind> {
    clips.filter(|c| !c.off).flat_map(|c| {
        let own = c.effects.iter().filter(|e| !e.off).chain(c.material()).filter_map(|e| e.kind());
        own.chain(c.trans.as_ref().map(|t| &t.kind().look))
    })
}

impl Renderer {
    /// Is everything built that this frame needs? A thread begins with that, and goes on with what the rest of the project
    /// needs, so nobody waits for it later. The decoders of the frame begin at the same time.
    pub fn warm_for(&mut self, p: &Project, frame: i64, size: (u32, u32)) -> bool {
        let clips = |t: &'_ Track| t.showing(frame).map(|s| (s.leaving, s.clip));
        let tracks = p.tracks.iter().filter(|t| t.kind == TrackKind::Video);
        let here: Vec<&Clip> = tracks
            .filter_map(|t| Some((t, clips(t)?)))
            .flat_map(|(t, (old, new))| old.into_iter().chain([new]).map(|i| &t.clips[i]))
            .collect();
        let mut ready = self.warm(kinds(here.iter().copied()));
        self.warm(kinds(p.all_tracks().flat_map(|t| &t.clips)));
        let plain = |c: &&Clip| c.trans.is_none() && c.masks.is_empty() && c.matte.is_none() && c.blend == Blend::Normal;
        let still = |c: &&Clip| c.shutter.unwrap_or(p.shutter) == 0.0 && c.effects.iter().all(|e| e.masks.is_empty());
        ready &= self.basics() || here.iter().all(|c| plain(c) && still(c) && c.space.is_none());
        // a compound clip is not looked into, its things are among those of the rest of the project
        if p.all_tracks().flat_map(|t| &t.clips).any(|c| c.space.is_some() && !c.off) {
            ready &= self.warm_space(everything_in_space) || here.iter().all(|c| c.space.is_none());
        }
        if !ready {
            self.inside = 0;
            self.room.1 = 256;
            here.iter().for_each(|c| self.prepare(p, c, frame - c.start, size, false));
        }
        ready
    }

    fn basics(&mut self) -> bool {
        if self.lost[0] || self.deep.is_some() && self.blender.is_some() && self.masks.is_some() && self.blur.is_some() {
            return true;
        }
        let making = self.basic.take().unwrap_or_else(|| {
            let (gpu, sampler) = (self.gpu.clone(), self.sampler.clone());
            let (layer, luma, mut chain) = (self.layer.clone(), self.luma.clone(), Chain::new(&gpu, sampler.clone()));
            std::thread::spawn(move || {
                let d = &gpu.device;
                chain.own(&gpu);
                (deep_pipe(d, &layer), blend_pipes(d, &layer, &luma), MaskPainter::new(d, sampler), Blur::new(d), chain.pipes())
            })
        });
        if !making.is_finished() {
            self.basic = Some(making);
            return false;
        }
        let Ok((deep, blender, masks, blur, pipes)) = making.join() else {
            self.lost[0] = true;
            return true;
        };
        self.deep.get_or_insert(deep);
        self.blender.get_or_insert(blender);
        self.masks.get_or_insert(masks);
        self.blur.get_or_insert(blur);
        self.chain.learn(pipes);
        true
    }
}

#[test]
fn a_thread_builds_what_a_project_needs() {
    use crate::export::tests::put;
    use crate::media::tests::{clear, dir, make};
    let d = dir("warm");
    let f = d.join("a.png");
    make(&["-f", "lavfi", "-i", "testsrc2=s=640x360", "-frames:v", "1", "-pix_fmt", "rgb24"], &f);
    let mut p = Project { w: 640, h: 360, magnetic: false, ..Default::default() };
    let a = put(&mut p, 0, &f, 0, 30, 0);
    p.clip_mut(a).unwrap().add_effect(EffectKind::find("glow").unwrap());
    let b = put(&mut p, 0, &f, 30, 30, 0);
    p.clip_mut(b).unwrap().trans = Some(Trans { sits: Sits::After, ..Trans::new("to_push", 20) });
    p.clip_mut(b).unwrap().add_effect(EffectKind::find("vhs").unwrap());
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let size = (640, 360);
    let mut longest = std::time::Duration::ZERO;
    let mut until = |r: &mut Renderer, frame: i64| {
        let start = std::time::Instant::now();
        loop {
            let one = std::time::Instant::now();
            let ready = r.warm_for(&p, frame, size);
            longest = longest.max(one.elapsed());
            if ready {
                return start.elapsed();
            }
            assert!(start.elapsed().as_secs() < 60);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    };
    assert!(!r.warm_for(&p, 40, size), "nobody has made anything yet");
    let all = until(&mut r, 40);
    // a clip that comes later finds its things
    assert!(until(&mut r, 5) < std::time::Duration::from_millis(500));
    assert!(["glow", "vhs", "to_push"].iter().all(|k| r.chain.made(k)) && r.deep.is_some());
    // a picture is the same as from one that made everything when it was needed
    let mut cold = Renderer::new(gpu.clone());
    let shot = |r: &mut Renderer, f: i64| {
        let start = std::time::Instant::now();
        assert!(r.draw(&p, f, size, true));
        (r.grab(false).read(&gpu).unwrap(), start.elapsed())
    };
    let ((x, warm), (y, own)) = (shot(&mut r, 40), shot(&mut cold, 40));
    println!("built in {all:?}, longest question {longest:?}, first picture {warm:?}, {own:?} without");
    assert!(x == y);
    clear(&d);
}

#[test]
fn a_thread_that_breaks_down_is_not_started_again() {
    let mut r = Renderer::new(Gpu::headless().unwrap());
    r.basic = Some(std::thread::spawn(|| panic!("on purpose")));
    r.building = Some(std::thread::spawn(|| panic!("on purpose")));
    let start = std::time::Instant::now();
    while !(r.basics() && r.warm_space(everything_in_space)) {
        assert!(start.elapsed().as_secs() < 20);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    for _ in 0..3 {
        assert!(r.basics() && r.warm_space(everything_in_space), "every other picture would be held back");
        assert!(r.basic.is_none() && r.building.is_none());
    }
}

//! Fixed-profile MOV exports. Start with the uncompressed RGBA canvas, so the 4:2:2
//! and 4:4:4 files never pass through an intermediate 4:2:0 conversion.
use super::Format;
use std::process::Command;

pub(super) fn configure(c: &mut Command, format: Format) {
    let (profile, pixel_format) = match format {
        Format::ProRes => ("2", "yuv422p10le"),
        Format::ProResAlpha => ("4", "yuva444p10le"),
        Format::DnxHr => ("dnxhr_hq", "yuv422p"),
        _ => unreachable!(),
    };
    c.args(["-c:v", format.encoders()[0], "-profile:v", profile, "-pix_fmt", pixel_format]);
    if format == Format::ProResAlpha {
        c.args(["-alpha_bits", "16"]);
    }
    // RustCut's canvas is SDR RGBA8. Preserve its colour matrix when converting to video levels.
    // prores_ks takes the colour tags from each frame as well as the output stream.
    c.args([
        "-vf",
        concat!(
            "scale=in_range=full:out_range=tv:out_color_matrix=bt709,",
            "setparams=range=limited:color_primaries=bt709:color_trc=bt709:colorspace=bt709"
        ),
    ]);
    c.args(["-color_range", "tv", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"]);
    c.args(["-c:a", "pcm_s24le"]);
}

/// GPU blending keeps premultiplied colours. A player expects independent colour and alpha.
pub(super) fn unpremultiply(rgba: &mut [u8]) {
    for px in rgba.chunks_exact_mut(4) {
        match px[3] {
            255 => {}
            0 => px[..3].fill(0),
            a => {
                let a = u16::from(a);
                for c in &mut px[..3] {
                    *c = ((u16::from(*c) * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::audio::Bank;
    use crate::export::{self, Progress, Settings};
    use crate::media::{
        self,
        tests::{clear, dir, make},
    };
    use crate::model::{Param, Project};
    use crate::render::Gpu;
    use std::process::Stdio;

    #[test]
    fn transparent_pixels_are_black_and_fractional_alpha_preserves_colour() {
        let mut pixels = [12, 24, 108, 0, 0, 64, 129, 128, 28, 91, 24, 255, 0, 0, 1, 1];
        unpremultiply(&mut pixels);
        assert_eq!(pixels, [0, 0, 0, 0, 0, 128, 255, 128, 28, 91, 24, 255, 0, 0, 255, 1]);
    }

    #[test]
    fn editing_profiles_preserve_frames_colour_alpha_and_pcm() {
        let d = dir("editing-profiles");
        let (image, audio) = (d.join("red.png"), d.join("tone.wav"));
        make(&["-f", "lavfi", "-i", "color=red:s=320x180:d=1", "-frames:v", "1", "-update", "1"], &image);
        make(&["-f", "lavfi", "-i", "sine=550:r=48000:d=1"], &audio);
        let mut p = Project { w: 320, h: 180, ..Default::default() };
        let id = export::tests::put(&mut p, 0, &image, 0, 6, 0);
        let clip = p.clip_mut(id).unwrap();
        clip.anim(Param::Opacity).v = 0.5;
        clip.anim(Param::Scale).v = 0.5;
        export::tests::put(&mut p, 1, &audio, 0, 6, 0);
        let gpu = Gpu::headless().unwrap();
        let bank = Bank::default();
        let render = |s: &Settings| {
            let progress = Progress::default();
            export::run(&p, s, gpu.clone(), &bank, &progress);
            progress.end.lock().unwrap().take().unwrap()
        };
        let mut s = Settings {
            replace: true,
            path: d.join("wrong.mp4"),
            format: Format::DnxHr,
            w: 320,
            h: 180,
            fps: p.fps,
            encoder: String::new(),
            quality: 70,
            bitrate: None,
            sound_bitrate: 256,
            stereo: false,
            range: None,
            chapters: false,
            captions: vec![],
        };
        assert!(render(&s).unwrap_err().contains(".mov"));
        s.path = d.join("small.mov");
        s.w = 180;
        assert!(render(&s).unwrap_err().contains("256"));
        assert!(!s.path.exists());
        s.w = 320;
        for (f, name, profile, pix) in [
            (Format::ProRes, "prores", "Standard", "yuv422p10le"),
            (Format::ProResAlpha, "prores", "4444", "yuva444p"),
            (Format::DnxHr, "dnxhd", "DNXHR HQ", "yuv422p"),
        ] {
            s.format = f;
            s.path = d.join(format!("{f:?}.mov"));
            // Older Windows installations ship the smaller FFmpeg built without dnxhd.
            if f == Format::DnxHr {
                let listing = media::ffmpeg().arg("-encoders").stdout(Stdio::piped()).output().unwrap();
                assert!(listing.status.success());
                if !String::from_utf8_lossy(&listing.stdout).lines().any(|line| line.split_whitespace().nth(1) == Some("dnxhd")) {
                    assert!(export::working(f).is_empty());
                    assert!(render(&s).is_err());
                    assert!(!s.path.exists());
                    continue;
                }
            }
            assert_eq!(export::working(f), f.encoders(), "{f:?}");
            render(&s).unwrap();
            let mut probe = media::tool("ffprobe");
            probe.args(["-v", "error", "-show_streams", "-of", "json"]);
            media::open(&mut probe, &s.path);
            let output = probe.stdout(Stdio::piped()).output().unwrap();
            let info: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
            let v = &info["streams"][0];
            assert_eq!(v["codec_name"], name, "{info}");
            assert_eq!(v["profile"], profile, "{info}");
            assert!(v["pix_fmt"].as_str().unwrap().starts_with(pix), "{info}");
            assert_eq!(v["color_space"], "bt709", "{info}");
            assert_eq!(v["nb_frames"], "6");
            let a = &info["streams"][1];
            assert_eq!(a["codec_name"], "pcm_s24le", "{info}");
            assert_eq!(a["duration_ts"], 9600);
            let mut decode = media::ffmpeg();
            media::open(&mut decode, &s.path);
            let one =
                decode.args(["-frames:v", "1", "-pix_fmt", "rgba", "-f", "rawvideo", "-"]).stdout(Stdio::piped()).output().unwrap().stdout;
            assert_eq!(one.len(), 320 * 180 * 4);
            let mid = (90 * 320 + 160) * 4;
            let (centre, corner) = (&one[mid..mid + 4], &one[..4]);
            assert!(centre[1] < 15 && centre[2] < 15 && corner[..3].iter().all(|&c| c < 10), "{f:?} {centre:?} {corner:?}");
            if f == Format::ProResAlpha {
                assert!(centre[0] > 232 && centre[3].abs_diff(128) < 5, "{centre:?}");
                assert!(corner[3] < 4, "{corner:?}");
            } else {
                assert!(centre[0].abs_diff(128) < 12 && centre[3] == 255, "{f:?} {centre:?}");
                assert_eq!(corner[3], 255);
            }
        }
        clear(&d);
    }
}

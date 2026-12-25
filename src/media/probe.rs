use crate::media::*;
use crate::model::*;
use std::path::Path;
use std::process::Stdio;

pub fn probe(path: &Path) -> Result<Media, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    if !path.is_file() {
        return Err(format!("{name}: file not found"));
    }
    let out = tool("ffprobe")
        .args(["-v", "error", "-show_format", "-show_streams", "-of", "json"])
        .arg(input(path))
        .stdout(Stdio::piped())
        .output()
        .map_err(|e| format!("could not start ffprobe, it should sit next to rustcut: {e}"))?;
    let j: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
    let num = |v: &serde_json::Value| v.as_f64().or_else(|| v.as_str()?.parse().ok());
    let ratio = |v: &serde_json::Value| {
        let (a, b) = v.as_str()?.split_once(['/', ':'])?;
        let r = a.parse::<f64>().ok()? / b.parse::<f64>().ok()?;
        (r.is_finite() && r > 0.0).then_some(r)
    };
    let streams = j["streams"].as_array().cloned().unwrap_or_default();
    let format = j["format"]["format_name"].as_str().unwrap_or("");
    let mut m = Media { path: path.to_path_buf(), name, dur: num(&j["format"]["duration"]).unwrap_or(0.0), ..Default::default() };
    for s in streams.iter().filter(|s| s["codec_type"] == "audio").take(64) {
        let tag = |k: &str| s["tags"][k].as_str().map(str::trim).filter(|t| !t.is_empty());
        // recorders name their tracks here, muxers only themselves
        let maker = |t: &&str| !["handler", "core media", "mainconcept", "gpac", "iso media"].iter().any(|x| t.to_lowercase().contains(x));
        let name = tag("title").or(tag("handler_name").filter(maker)).map_or(format!("Track {}", m.sounds.len() + 1), str::to_string);
        m.sounds.push(Sound { name, channels: num(&s["channels"]).unwrap_or(2.0) as u8 });
    }
    m.audio = !m.sounds.is_empty();
    // a song's cover art is a video stream too, skip it
    let video = streams.iter().find(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"] != 1);
    if let Some(v) = video {
        let text = |k: &str| v[k].as_str().unwrap_or("").to_string();
        m.video = true;
        m.still = format == "image2" || format.ends_with("_pipe");
        m.vcodec = text("codec_name");
        let (w, h) = (num(&v["width"]).unwrap_or(0.0), num(&v["height"]).unwrap_or(0.0));
        let w = w * ratio(&v["sample_aspect_ratio"]).unwrap_or(1.0);
        let turn = v["side_data_list"].as_array().and_then(|l| l.iter().find_map(|d| num(&d["rotation"]))).unwrap_or(0.0);
        let (w, h) = if (turn.abs() % 180.0 - 90.0).abs() < 1.0 { (h, w) } else { (w, h) };
        (m.w, m.h) = (w.round() as u32, h.round() as u32);
        m.fps = ratio(&v["avg_frame_rate"]).or(ratio(&v["r_frame_rate"])).unwrap_or(30.0);
        let fmt = text("pix_fmt");
        let tags = &v["tags"];
        m.alpha = ["rgba", "bgra", "argb", "abgr", "yuva", "gbrap", "pal8", "ya8", "ya16"].iter().any(|a| fmt.starts_with(a))
            || tags["alpha_mode"] == "1"
            || tags["ALPHA_MODE"] == "1";
        m.hdr = ["smpte2084", "arib-std-b67"].contains(&text("color_transfer").as_str());
        m.matrix = match text("color_space").as_str() {
            "bt709" => "bt709",
            "smpte170m" | "bt470bg" | "fcc" => "bt601",
            "bt2020nc" | "bt2020c" => "bt2020",
            _ if m.h >= 720 || m.w >= 1280 => "bt709",
            _ => "bt601",
        }
        .into();
        if m.dur == 0.0 {
            m.dur = num(&v["duration"]).unwrap_or(0.0);
        }
        if m.w == 0 || m.h == 0 {
            return Err(format!("{}: could not read the picture size", m.name));
        }
    }
    if !m.video && !m.audio {
        return Err(format!("{}: no picture or sound found in this file", m.name));
    }
    if !m.still && m.dur <= 0.0 {
        return Err(format!("{}: could not read its length", m.name));
    }
    Ok(m)
}

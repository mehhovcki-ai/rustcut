use crate::media::*;
use crate::model::*;
use std::path::Path;

pub fn probe(path: &Path) -> Result<Media, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    if !path.is_file() {
        return Err(format!("{name}: file not found"));
    }
    let (j, said) = ask(path, &["-show_format", "-show_streams"])?;
    let num = number;
    let streams = j["streams"].as_array().cloned().unwrap_or_default();
    let format = j["format"]["format_name"].as_str().unwrap_or("");
    if let Some(why) = refused(path, format, &said, &streams) {
        return Err(format!("{name}: {why}"));
    }
    note(path, &j);
    let mut m = Media { path: path.to_path_buf(), name, dur: num(&j["format"]["duration"]).unwrap_or(0.0), ..Default::default() };
    for s in streams.iter().filter(|s| s["codec_type"] == "audio").take(64) {
        let tag = |k: &str| s["tags"][k].as_str().map(str::trim).filter(|t| !t.is_empty());
        // recorders name their tracks here, muxers only themselves
        let maker = |t: &&str| !["handler", "core media", "mainconcept", "gpac", "iso media"].iter().any(|x| t.to_lowercase().contains(x));
        let name = tag("title").or(tag("handler_name").filter(maker)).map_or(format!("Track {}", m.sounds.len() + 1), str::to_string);
        m.sounds.push(Sound { name, channels: num(&s["channels"]).unwrap_or(2.0) as u8 });
    }
    m.audio = !m.sounds.is_empty();
    let video = streams.iter().find(|s| is_video(s));
    if let Some(v) = video {
        let text = |k: &str| v[k].as_str().unwrap_or("").to_string();
        m.video = true;
        let brand = j["format"]["tags"]["major_brand"].as_str().unwrap_or("");
        let heif = ["avif", "heic", "heix", "heim", "heis", "mif1"].contains(&brand);
        m.still = format == "image2" || format.ends_with("_pipe") || heif;
        m.vcodec = text("codec_name");
        let (w, h) = (num(&v["width"]).unwrap_or(0.0), num(&v["height"]).unwrap_or(0.0));
        let w = w * ratio(&v["sample_aspect_ratio"]).unwrap_or(1.0);
        let turned = |v: &serde_json::Value| v["side_data_list"].as_array().and_then(|l| l.iter().find_map(|d| num(&d["rotation"])));
        let mut turn = turned(v);
        let (mut w, mut h) = (w, h);
        if m.still && turn.is_none() {
            // a camera writes into the picture itself which way is up
            let frame = ask(path, &["-select_streams", "V:0", "-show_frames", "-read_intervals", "%+#1"])?.0;
            turn = turned(&frame["frames"][0]);
        }
        if heif && let Ok((g, _)) = ask(path, &["-show_stream_groups"]) {
            // phones cut pictures into tiles, every one a stream
            let grid = g["stream_groups"].as_array().and_then(|g| g.iter().find(|g| num(&g["components"][0]["nb_tiles"]) > Some(1.0)));
            if let Some(g) = grid {
                let c = &g["components"][0];
                (w, h) = (num(&c["width"]).unwrap_or(w), num(&c["height"]).unwrap_or(h));
                turn = turned(g).or(turned(c)).or(turn);
            }
        }
        let turn = turn.unwrap_or(0.0);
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
        // these can be one picture or many
        if ["gif", "apng", "webp_anim"].contains(&format) {
            m.still = packets(path, &["-read_intervals", "%+#2"]).len() < 2;
        }
        if m.w == 0 || m.h == 0 {
            return Err(format!("{}: the picture is damaged", m.name));
        }
    }
    if !m.still && m.dur <= 0.0 {
        // browsers and crashed recorders leave it out, then only reading all of it helps
        let all = packets(path, &[]);
        let from = all.iter().map(|p| p.0).reduce(f64::min).unwrap_or(0.0);
        m.dur = all.iter().map(|p| p.0 + p.1 - from).fold(0.0, f64::max);
    }
    if !m.still && m.dur <= 0.0 {
        return Err(format!("{}: could not read its length", m.name));
    }
    Ok(m)
}

/// the first bytes tell an mp4 from other files, whatever it is called
fn head(path: &Path) -> [u8; 12] {
    use std::io::Read;
    let mut head = [0; 12];
    let _ = std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut head));
    head
}

/// Why this is nothing to edit with, in words for people. What ffprobe said is only looked at.
fn refused(path: &Path, format: &str, said: &str, streams: &[serde_json::Value]) -> Option<String> {
    let ext = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    let real = |s: &&serde_json::Value| s["codec_type"] == "audio" || is_video(s);
    let one = streams.iter().find(real);
    let head = head(path);
    let sized = |v: &&serde_json::Value| number(&v["width"]).is_some_and(|w| w > 0.0) || v["codec_type"] == "audio";
    let why = if path.metadata().is_ok_and(|m| m.len() == 0) {
        "this file is empty"
    } else if format == "svg_pipe" || ["svg", "svgz"].contains(&ext.as_str()) {
        "SVG drawings can not be opened. Save it as PNG first, as large as you need it"
    } else if ["tty", "hls", "concat", "dash", "imf"].contains(&format) {
        "this is a text file, not a video, sound or picture"
    } else if &head[4..8] == b"ftyp" && [b"heic", b"heix", b"mif1", b"avif", b"miaf"].contains(&head[8..].try_into().unwrap()) && one.filter(sized).is_none() {
        "this kind of HEIC or AVIF picture needs a newer ffmpeg"
    } else if said.contains("moov atom not found") && [b"ftyp", b"moov", b"mdat", b"wide", b"free", b"skip"].contains(&head[4..8].try_into().unwrap()) {
        "this recording was cut off before it was finished, so it can not be read"
    } else if let Some(v) = one.filter(|v| v["codec_name"].as_str().is_none_or(|c| c == "unknown")) {
        return Some(format!("it was made with {}, which can not be read", v["codec_tag_string"].as_str().unwrap_or("something unknown")));
    } else if one.is_some_and(|v| v["codec_name"] == "webp") && one.filter(sized).is_none() {
        "moving WebP pictures need a newer ffmpeg"
    } else if one.is_none() {
        "this is not a video, sound or picture, or it is damaged"
    } else {
        return None;
    };
    Some(why.into())
}

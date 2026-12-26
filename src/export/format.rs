#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, serde::Serialize, serde::Deserialize)]
pub enum Format {
    H264,
    Hevc,
    Av1,
    Gif,
    Wav,
    Mp3,
    Png,
    Flac,
    ProRes,
    Dnxhr,
    /// a folder with a PNG for every frame
    Frames,
}

impl Format {
    pub const ALL: [(Format, &'static str, &'static str); 11] = [
        (Format::H264, "H.264, plays everywhere", "mp4"),
        (Format::Hevc, "HEVC, smaller files", "mp4"),
        (Format::Av1, "AV1, smallest files", "mp4"),
        (Format::ProRes, "ProRes, to go on in another program", "mov"),
        (Format::Dnxhr, "DNxHR, to go on in another program", "mov"),
        (Format::Gif, "GIF", "gif"),
        (Format::Mp3, "MP3, sound only", "mp3"),
        (Format::Wav, "WAV, sound only", "wav"),
        (Format::Flac, "FLAC, sound only, smaller than WAV", "flac"),
        (Format::Png, "PNG, this frame", "png"),
        (Format::Frames, "PNG, a picture for every frame", "png"),
    ];
    pub fn ext(self) -> &'static str {
        Format::ALL.iter().find(|f| f.0 == self).unwrap().2
    }
    pub fn sound_only(self) -> bool {
        matches!(self, Format::Wav | Format::Mp3 | Format::Flac)
    }
    pub fn video(self) -> bool {
        matches!(self, Format::H264 | Format::Hevc | Format::Av1) || self.editing()
    }
    /// Made for editing and not for looking at: every frame by itself, large, sound as it is.
    pub fn editing(self) -> bool {
        matches!(self, Format::ProRes | Format::Dnxhr)
    }
    /// The one with this key, or the usual one.
    pub fn profile(self, key: &str) -> Option<&'static Profile> {
        let mut own = PROFILES.iter().filter(|p| p.format == self);
        let usual = own.clone().find(|p| p.usual);
        own.find(|p| p.key == key).or(usual)
    }
    pub fn encoders(self) -> &'static [&'static str] {
        // Hardware first, the last one runs on any processor. The chip in Intel Macs knows no quality, only a bitrate.
        const APPLE: bool = cfg!(all(target_os = "macos", target_arch = "aarch64"));
        const LINUX: bool = cfg!(target_os = "linux");
        match self {
            Format::H264 if APPLE => &["h264_videotoolbox", "libx264"],
            Format::Hevc if APPLE => &["hevc_videotoolbox", "libx265"],
            Format::Av1 if APPLE => &["libsvtav1"],
            Format::H264 if LINUX => &["h264_nvenc", "h264_amf", "h264_qsv", "h264_vaapi", "libx264"],
            Format::Hevc if LINUX => &["hevc_nvenc", "hevc_amf", "hevc_qsv", "hevc_vaapi", "libx265"],
            Format::Av1 if LINUX => &["av1_nvenc", "av1_amf", "av1_qsv", "av1_vaapi", "libsvtav1"],
            Format::H264 => &["h264_nvenc", "h264_amf", "h264_qsv", "libx264"],
            Format::Hevc => &["hevc_nvenc", "hevc_amf", "hevc_qsv", "libx265"],
            Format::Av1 => &["av1_nvenc", "av1_amf", "av1_qsv", "libsvtav1"],
            Format::ProRes => &["prores_ks"],
            Format::Dnxhr => &["dnxhd"],
            _ => &[],
        }
    }
}

/// How much of the picture a format for editing keeps.
pub struct Profile {
    pub format: Format,
    /// for the command line and saved settings
    pub key: &'static str,
    pub name: &'static str,
    pub hint: &'static str,
    /// for ffmpeg
    code: &'static str,
    pixels: &'static str,
    /// for each pixel, after the tables of Apple and Avid
    pub bits: f64,
    usual: bool,
}

#[rustfmt::skip]
pub const PROFILES: [Profile; 9] = {
    const fn p(format: Format, usual: bool, [key, name, code, pixels, hint]: [&'static str; 5], bits: f64) -> Profile {
        Profile { format, key, name, hint, code, pixels, bits, usual }
    }
    use Format::{Dnxhr as D, ProRes as P};
    [
        p(P, false, ["proxy", "Proxy", "0", "yuv422p10le", "Small, only for a rough cut"], 0.72),
        p(P, false, ["lt", "LT", "1", "yuv422p10le", "Good, two thirds of 422"], 1.6),
        p(P, true, ["422", "422", "2", "yuv422p10le", "Looks like the original, the usual choice"], 2.4),
        p(P, false, ["hq", "422 HQ", "3", "yuv422p10le", "For grading and more rounds of work"], 3.5),
        p(P, false, ["4444", "4444", "4", "yuva444p10le", "All colours, and what is empty stays transparent"], 5.3),
        p(D, false, ["lb", "LB", "dnxhr_lb", "yuv422p", "Small, only for a rough cut"], 0.72),
        p(D, false, ["sq", "SQ", "dnxhr_sq", "yuv422p", "Good, two thirds of HQ"], 2.3),
        p(D, true, ["hq", "HQ", "dnxhr_hq", "yuv422p", "Looks like the original, the usual choice"], 3.5),
        p(D, false, ["hqx", "HQX", "dnxhr_hqx", "yuv422p10le", "As large as HQ, with finer steps between colours"], 3.5),
    ]
};

impl Profile {
    /// can it be seen through
    pub fn clear(&self) -> bool {
        self.pixels.starts_with("yuva")
    }
    /// The options for ffmpeg, which gets RGB: from the usual nv12 half of the colours would be gone before it begins.
    pub(super) fn args(&self) -> Vec<String> {
        let vf = format!(
            "scale=in_range=full:out_range=tv:out_color_matrix=bt709:flags=bicubic+accurate_rnd+full_chroma_int,format={},\
             setparams=range=limited:color_primaries=bt709:color_trc=bt709:colorspace=bt709",
            self.pixels
        );
        let mut a = vec!["-vf", &vf, "-c:v", self.format.encoders()[0], "-profile:v", self.code];
        if self.format == Format::ProRes {
            a.extend(["-vendor", "apl0"]); // some programs open nothing else
        }
        if self.clear() {
            a.extend(["-alpha_bits", "16"]);
        }
        a.into_iter().map(String::from).collect()
    }
}

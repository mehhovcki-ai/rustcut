#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, serde::Serialize, serde::Deserialize)]
pub enum Format {
    H264,
    Hevc,
    Av1,
    Gif,
    Wav,
    Mp3,
    Png,
    PngSequence,
    Flac,
    ProRes,
    ProResAlpha,
    DnxHr,
}

impl Format {
    pub const ALL: [(Format, &'static str, &'static str); 12] = [
        (Format::H264, "H.264, plays everywhere", "mp4"),
        (Format::Hevc, "HEVC, smaller files", "mp4"),
        (Format::Av1, "AV1, smallest files", "mp4"),
        (Format::ProRes, "ProRes 422, MOV", "mov"),
        (Format::ProResAlpha, "ProRes 4444, transparent MOV", "mov"),
        (Format::DnxHr, "DNxHR HQ, MOV", "mov"),
        (Format::Gif, "GIF", "gif"),
        (Format::Mp3, "MP3, sound only", "mp3"),
        (Format::Wav, "WAV, sound only", "wav"),
        (Format::Flac, "FLAC, sound only, smaller than WAV", "flac"),
        (Format::Png, "PNG, this frame", "png"),
        (Format::PngSequence, "PNG sequence, one file per frame", "png"),
    ];
    pub fn ext(self) -> &'static str {
        Format::ALL.iter().find(|f| f.0 == self).unwrap().2
    }
    pub fn sound_only(self) -> bool {
        matches!(self, Format::Wav | Format::Mp3 | Format::Flac)
    }
    pub fn video(self) -> bool {
        self.professional() || matches!(self, Format::H264 | Format::Hevc | Format::Av1)
    }
    /// Editing formats with a fixed video profile and uncompressed sound.
    pub fn professional(self) -> bool {
        matches!(self, Format::ProRes | Format::ProResAlpha | Format::DnxHr)
    }
    pub fn encoders(self) -> &'static [&'static str] {
        // hardware first, the last one runs on any processor
        match self {
            Format::H264 => &["h264_nvenc", "h264_amf", "h264_qsv", "libx264"],
            Format::Hevc => &["hevc_nvenc", "hevc_amf", "hevc_qsv", "libx265"],
            Format::Av1 => &["av1_nvenc", "av1_amf", "av1_qsv", "libsvtav1"],
            Format::ProRes | Format::ProResAlpha => &["prores_ks"],
            Format::DnxHr => &["dnxhd"],
            _ => &[],
        }
    }
}

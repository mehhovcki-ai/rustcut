/// parts of what ffmpeg says, what that means, and whether it has nothing to do with the encoder
const KNOWN: [(&[&str], &str, bool); 5] = [
    (&["No space left", "os error 112", "not enough space"], "The disk is full. Make some room or choose another folder.", true),
    (&["Permission denied", "Read-only file system", "Access is denied"], "This folder can not be written to. Choose another one.", true),
    (&["File too large"], "The disk does not take files this big. FAT32 sticks stop at 4 GB.", true),
    (
        &[
            "Cannot load",
            "No capable devices",
            "Unknown encoder",
            "Error while opening encoder",
            "Could not open encoder",
            "OpenEncodeSession",
        ],
        "This encoder does not work with these settings. Choose the processor as encoder, or a smaller picture.",
        false,
    ),
    (&["Invalid data"], "One of the files in the project is damaged.", true),
];

pub const CANCELLED: &str = "cancelled";

/// Could another encoder do it? Not when it is about the disk or the project.
pub(super) fn is_encoder(ffmpeg: &str) -> bool {
    !KNOWN.iter().any(|k| k.2 && k.0.iter().any(|w| ffmpeg.contains(w)))
}

/// What ffmpeg said, in words for people. Its own text follows after an empty line.
pub fn explain(ffmpeg: &str) -> String {
    let plain = KNOWN.iter().find(|k| k.0.iter().any(|w| ffmpeg.contains(w))).map_or(t!("ffmpeg could not write the file."), |k| t!(k.1));
    // SVT-AV1 greets on the error channel
    let said: Vec<&str> = ffmpeg.lines().filter(|l| !l.contains("[info]")).collect();
    if said.is_empty() { plain.into() } else { format!("{plain}\n\n{}", said.join("\n")) }
}

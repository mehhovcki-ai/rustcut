pub const CANCELLED: &str = "cancelled";

/// What ffmpeg said, in words for people. Its own text follows after an empty line.
pub fn explain(ffmpeg: &str) -> String {
    const KNOWN: [(&[&str], &str); 5] = [
        (&["No space left", "os error 112", "not enough space"], "The disk is full. Make some room or choose another folder."),
        (&["Permission denied", "Read-only file system", "Access is denied"], "This folder can not be written to. Choose another one."),
        (&["File too large"], "The disk does not take files this big. FAT32 sticks stop at 4 GB."),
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
        ),
        (&["Invalid data"], "One of the files in the project is damaged."),
    ];
    let plain = KNOWN.iter().find(|k| k.0.iter().any(|w| ffmpeg.contains(w))).map_or("ffmpeg could not write the file.", |k| k.1);
    // SVT-AV1 greets on the error channel
    let said: Vec<&str> = ffmpeg.lines().filter(|l| !l.contains("[info]")).collect();
    if said.is_empty() { plain.into() } else { format!("{plain}\n\n{}", said.join("\n")) }
}

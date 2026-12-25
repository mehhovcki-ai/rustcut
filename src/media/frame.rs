pub struct Frame {
    pub w: u32,
    pub h: u32,
    /// rgba when set, nv12 in limited range bt709 otherwise
    pub rgba: bool,
    pub data: Vec<u8>,
}

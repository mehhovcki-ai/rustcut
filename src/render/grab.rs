use crate::render::*;
use eframe::wgpu;
use std::time::{Duration, Instant};

/// even the slowest card, or a processor in its place, has a picture ready by then
const HANGS: Duration = Duration::from_secs(90);

pub struct Grab {
    pub(super) buffer: wgpu::Buffer,
    pub(super) parts: Vec<(usize, usize, usize, usize)>,
    pub(super) at: wgpu::SubmissionIndex,
    pub(super) rx: std::sync::mpsc::Receiver<bool>,
}

impl Grab {
    pub fn read(self, gpu: &Gpu) -> Result<Vec<u8>, String> {
        self.read_until(gpu, || false)
    }

    /// Waits for the graphics card, but not for one that hangs, and only until `stop` says so.
    pub fn read_until(self, gpu: &Gpu, stop: impl Fn() -> bool) -> Result<Vec<u8>, String> {
        let lost = |_| t!("the graphics driver stopped responding").to_string();
        let begin = Instant::now();
        let step = || wgpu::PollType::Wait { submission_index: Some(self.at.clone()), timeout: Some(Duration::from_millis(100)) };
        while let Err(e) = gpu.device.poll(step()) {
            if !matches!(e, wgpu::PollError::Timeout) || begin.elapsed() > HANGS || stop() {
                return Err(lost(e.to_string()));
            }
        }
        if !self.rx.recv().unwrap_or(false) {
            return Err(lost(String::new()));
        }
        let view = self.buffer.get_mapped_range(..).map_err(|e| lost(e.to_string()))?;
        let mut out = Vec::with_capacity(self.parts.iter().map(|p| p.1 * p.3).sum());
        for (offset, bytes, row, rows) in self.parts {
            for y in 0..rows {
                out.extend_from_slice(&view[offset + y * row..][..bytes]);
            }
        }
        Ok(out)
    }
}

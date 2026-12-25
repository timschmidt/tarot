//! Bounded development counters. CPU render cost excludes screenshot readback.

use serde::Serialize;
use std::time::{Duration, Instant};

/// Frames further apart than this do not belong to one movement.
const PAUSE: Duration = Duration::from_millis(100);

#[derive(Default, Serialize)]
pub struct RenderMetrics {
    pub rendered_frames: u64,
    pub cpu_total_us: u64,
    pub cpu_max_us: u64,
    pub drm_presentations: u64,
    pub dmabuf_imports: u64,
    pub dmabuf_rejections: u64,
    /// Textures the shell's own interface holds.
    pub textures: usize,
    /// While something moves: frames that came in time, one late, two late and later,
    /// counted at 60 frames a second.
    pub paces: [u64; 4],
    #[serde(skip)]
    last: Option<Instant>,
}

impl RenderMetrics {
    pub fn record(&mut self, elapsed: Duration) {
        let micros = elapsed.as_micros().min(u128::from(u64::MAX)) as u64;
        self.rendered_frames = self.rendered_frames.saturating_add(1);
        self.cpu_total_us = self.cpu_total_us.saturating_add(micros);
        self.cpu_max_us = self.cpu_max_us.max(micros);
        let now = Instant::now();
        if let Some(gap) = self.last.map(|last| now - last).filter(|gap| *gap < PAUSE) {
            self.paces[pace(gap)] += 1;
        }
        self.last = Some(now);
    }
}

/// How many frames late, with half a frame of tolerance.
fn pace(gap: Duration) -> usize {
    (gap.as_secs_f32() * 60.0 - 0.5).clamp(0.0, 3.0) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gap_says_how_many_frames_were_missed() {
        for (milliseconds, late) in [(4, 0), (17, 0), (24, 0), (33, 1), (50, 2), (67, 3), (99, 3)] {
            assert_eq!(
                pace(Duration::from_millis(milliseconds)),
                late,
                "{milliseconds}"
            );
        }
    }
}

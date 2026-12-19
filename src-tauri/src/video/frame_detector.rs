//! Cheap perceptual fingerprinting used to drop near-identical frames.
//!
//! ffmpeg gives us every candidate as a 9x8 grayscale image, so a difference
//! hash can be computed without pulling in an image decoding crate.

pub const HASH_WIDTH: usize = 9;
pub const HASH_HEIGHT: usize = 8;
pub const HASH_BYTES: usize = HASH_WIDTH * HASH_HEIGHT;

/// 64-bit difference hash: one bit per horizontal neighbour comparison.
pub fn dhash(gray: &[u8], width: usize, height: usize) -> u64 {
    debug_assert_eq!(width, HASH_WIDTH);
    debug_assert_eq!(height, HASH_HEIGHT);

    let mut hash = 0u64;
    let mut bit = 0;
    for y in 0..height {
        for x in 0..width - 1 {
            let left = gray[y * width + x];
            let right = gray[y * width + x + 1];
            if left > right {
                hash |= 1 << bit;
            }
            bit += 1;
        }
    }
    hash
}

pub fn hamming(a: u64, b: u64) -> u32 {
    (a ^ b).count_ones()
}

/// Keeps a frame when it differs enough from the last kept frame.
pub struct FrameSelector {
    threshold: u32,
    last: Option<u64>,
}

impl FrameSelector {
    pub fn new(threshold: u32) -> Self {
        Self {
            threshold,
            last: None,
        }
    }

    pub fn should_keep(&mut self, hash: u64) -> bool {
        let keep = match self.last {
            None => true,
            Some(previous) => hamming(previous, hash) >= self.threshold,
        };
        if keep {
            self.last = Some(hash);
        }
        keep
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gradient() -> Vec<u8> {
        (0..HASH_BYTES).map(|index| (index * 3) as u8).collect()
    }

    #[test]
    fn identical_frames_produce_identical_hashes() {
        let frame = gradient();
        assert_eq!(dhash(&frame, HASH_WIDTH, HASH_HEIGHT), dhash(&frame, HASH_WIDTH, HASH_HEIGHT));
        assert_eq!(hamming(dhash(&frame, 9, 8), dhash(&frame, 9, 8)), 0);
    }

    #[test]
    fn inverted_frame_is_far_away() {
        let frame = gradient();
        let inverted: Vec<u8> = frame.iter().map(|value| 255 - value).collect();
        assert!(hamming(dhash(&frame, 9, 8), dhash(&inverted, 9, 8)) > 16);
    }

    #[test]
    fn selector_skips_duplicates() {
        let mut selector = FrameSelector::new(4);
        assert!(selector.should_keep(0));
        assert!(!selector.should_keep(0));
        assert!(selector.should_keep(0xFFFF_FFFF));
    }
}

//! The displayed image's histogram: plain data, plus the CPU statement of the binning the GPU does.

pub const BINS: usize = 256;
/// Red, green, blue, then luma.
pub const CHANNELS: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Histogram {
    /// Pixel counts per sRGB-encoded displayed value.
    pub channels: [[u32; BINS]; CHANNELS],
}

impl Histogram {
    pub fn from_flat(counts: &[u32]) -> Option<Self> {
        if counts.len() != BINS * CHANNELS {
            return None;
        }
        Some(Self { channels: std::array::from_fn(|c| std::array::from_fn(|b| counts[c * BINS + b])) })
    }

    /// The number of pixels counted: every pixel adds one count to each channel.
    #[cfg(test)]
    pub fn total(&self) -> u64 {
        self.channels[0].iter().map(|&n| u64::from(n)).sum()
    }

    /// The count a plot should scale to: the largest bin that is not an end bin. The end bins hold
    /// clipped pixels and would flatten everything else; a plot shows them cut off at the top.
    pub fn plot_peak(&self) -> u32 {
        self.channels.iter().flat_map(|bins| bins[1..BINS - 1].iter().copied()).max().unwrap_or(0)
    }
}

/// The bin of a displayed linear value: sRGB-encode it, so the axis follows perception, then round.
/// The CPU twin of `bin_of` in `histogram.wgsl`, for checking the GPU's counts.
#[cfg(test)]
pub fn bin_of(linear: f32) -> usize {
    let c = linear.clamp(0.0, 1.0);
    let encoded = if c <= 0.0031308 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (encoded * 255.0).round() as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binning_is_monotonic_covers_both_ends_and_clamps() {
        assert_eq!(bin_of(-1.0), 0);
        assert_eq!(bin_of(0.0), 0);
        assert_eq!(bin_of(1.0), BINS - 1);
        assert_eq!(bin_of(7.0), BINS - 1);
        let mut last = 0;
        for i in 0..=1000 {
            let bin = bin_of(i as f32 / 1000.0);
            assert!(bin >= last && bin < BINS);
            last = bin;
        }
        // Mid gray (18% linear) sits at the sRGB-encoded 0.46, near the middle of the axis.
        let gray = bin_of(0.18);
        assert!((115..=120).contains(&gray), "{gray}");
    }

    #[test]
    fn from_flat_round_trips_and_rejects_the_wrong_length() {
        let flat: Vec<u32> = (0..(BINS * CHANNELS) as u32).collect();
        let histogram = Histogram::from_flat(&flat).unwrap();
        assert_eq!(histogram.channels[2][5], 2 * BINS as u32 + 5);
        assert!(Histogram::from_flat(&flat[1..]).is_none());
    }

    #[test]
    fn plot_peak_ignores_the_clipped_end_bins() {
        let mut histogram = Histogram { channels: [[0; BINS]; CHANNELS] };
        for channel in &mut histogram.channels {
            channel[0] = 900;
            channel[BINS - 1] = 50;
            channel[100] = 30;
        }
        histogram.channels[1][100] = 40;
        assert_eq!(histogram.plot_peak(), 40);
        assert_eq!(histogram.total(), 980);
    }
}

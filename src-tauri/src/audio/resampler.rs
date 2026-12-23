/// Allocation-free streaming linear resampler for mismatched WASAPI sample rates.
pub struct StreamingResampler {
    ratio: f64, // input_rate / output_rate
    phase: f64,
    prev: f32,
    bypass: bool,
}

impl StreamingResampler {
    pub fn new(in_rate: f32, out_rate: f32) -> Self {
        let ir = in_rate.max(8000.0) as f64;
        let or = out_rate.max(8000.0) as f64;
        let ratio = ir / or;
        Self {
            ratio,
            phase: 0.0,
            prev: 0.0,
            bypass: (ratio - 1.0).abs() < 1e-4,
        }
    }

    #[inline]
    pub fn is_bypass(&self) -> bool {
        self.bypass
    }

    #[inline]
    pub fn ratio(&self) -> f64 {
        self.ratio
    }

    /// Number of input samples consumed to produce roughly `out_frames` output samples.
    #[inline]
    pub fn approx_input_for(&self, out_frames: usize) -> usize {
        if self.bypass {
            out_frames
        } else {
            ((out_frames as f64) * self.ratio).ceil() as usize
        }
    }

    /// Resamples `input` into `output`.
    /// Returns `(consumed_input_samples, produced_output_samples)`.
    #[inline]
    pub fn process(&mut self, input: &[f32], output: &mut [f32]) -> (usize, usize) {
        if input.is_empty() || output.is_empty() {
            return (0, 0);
        }
        if self.bypass {
            let n = input.len().min(output.len());
            output[..n].copy_from_slice(&input[..n]);
            self.prev = input[n - 1];
            return (n, n);
        }

        let mut in_idx = 0usize;
        let mut out_idx = 0usize;

        while out_idx < output.len() {
            let frac = self.phase;
            let s0 = if in_idx == 0 {
                self.prev
            } else {
                input[in_idx - 1]
            };
            if in_idx >= input.len() {
                break;
            }
            let s1 = input[in_idx];
            output[out_idx] = s0 + (s1 - s0) * (frac as f32);
            out_idx += 1;

            self.phase += self.ratio;
            while self.phase >= 1.0 {
                self.phase -= 1.0;
                in_idx += 1;
                if in_idx > input.len() {
                    break;
                }
            }
        }

        if in_idx > 0 {
            let last_idx = (in_idx - 1).min(input.len() - 1);
            self.prev = input[last_idx];
        }
        let consumed = in_idx.min(input.len());
        (consumed, out_idx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    fn run_direction(in_rate: f32, out_rate: f32) {
        let mut r = StreamingResampler::new(in_rate, out_rate);
        let dsp_block = 256;
        let needed_in = r.approx_input_for(dsp_block) + 2;
        let mut src = (0..(needed_in * 24))
            .map(|i| (TAU * 440.0 * (i as f32) / in_rate).sin() * 0.5)
            .collect::<Vec<_>>();
        let mut out = vec![0.0_f32; dsp_block];

        for b in 0..20 {
            assert!(src.len() >= needed_in, "source exhausted at block {b}");
            let (consumed, produced) = r.process(&src[..needed_in], &mut out);
            assert_eq!(
                produced, dsp_block,
                "{in_rate}->{out_rate} block {b}: expected {dsp_block} samples, got {produced}"
            );
            assert!(consumed > 0 && consumed <= needed_in);
            assert!(out.iter().all(|s| s.is_finite()));
            src.drain(..consumed);
        }
    }

    #[test]
    fn test_resampler_44100_to_48000_and_back() {
        run_direction(44_100.0, 48_000.0);
        run_direction(48_000.0, 44_100.0);
    }
}

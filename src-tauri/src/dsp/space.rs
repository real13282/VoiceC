/// Pre-allocated Delay + Freeverb-lite Reverb section (zero real-time allocations).

struct CombFilter {
    buf: Vec<f32>,
    idx: usize,
    filter_store: f32,
}

impl CombFilter {
    fn new(len: usize) -> Self {
        Self {
            buf: vec![0.0; len.max(16)],
            idx: 0,
            filter_store: 0.0,
        }
    }

    #[inline]
    fn process(&mut self, input: f32, feedback: f32, damp: f32) -> f32 {
        let out = self.buf[self.idx];
        let store = out * (1.0 - damp) + self.filter_store * damp;
        self.filter_store = if store.abs() < 1e-18 { 0.0 } else { store };
        let next = input + self.filter_store * feedback;
        self.buf[self.idx] = if next.abs() < 1e-18 { 0.0 } else { next };
        self.idx += 1;
        if self.idx >= self.buf.len() {
            self.idx = 0;
        }
        out
    }

    fn clear(&mut self) {
        self.buf.fill(0.0);
        self.idx = 0;
        self.filter_store = 0.0;
    }
}

struct AllpassFilter {
    buf: Vec<f32>,
    idx: usize,
}

impl AllpassFilter {
    fn new(len: usize) -> Self {
        Self {
            buf: vec![0.0; len.max(8)],
            idx: 0,
        }
    }

    #[inline]
    fn process(&mut self, input: f32) -> f32 {
        const FEEDBACK: f32 = 0.5;
        let buf_out = self.buf[self.idx];
        let out = -input + buf_out;
        let next = input + buf_out * FEEDBACK;
        self.buf[self.idx] = if next.abs() < 1e-18 { 0.0 } else { next };
        self.idx += 1;
        if self.idx >= self.buf.len() {
            self.idx = 0;
        }
        out
    }

    fn clear(&mut self) {
        self.buf.fill(0.0);
        self.idx = 0;
    }
}

pub struct SpaceSection {
    sample_rate: f32,
    delay_buf: Vec<f32>,
    delay_write_idx: usize,
    delay_lp_state: f32,
    combs: [CombFilter; 4],
    allpasses: [AllpassFilter; 2],
}

impl SpaceSection {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8000.0);
        // Pre-allocate 1.0 s delay line
        let delay_len = (sr as usize).max(1024);
        // Freeverb-inspired prime-ish lengths in seconds
        let comb_secs = [0.0297, 0.0371, 0.0411, 0.0437];
        let ap_secs = [0.0050, 0.0017];
        Self {
            sample_rate: sr,
            delay_buf: vec![0.0; delay_len],
            delay_write_idx: 0,
            delay_lp_state: 0.0,
            combs: [
                CombFilter::new((sr * comb_secs[0]) as usize),
                CombFilter::new((sr * comb_secs[1]) as usize),
                CombFilter::new((sr * comb_secs[2]) as usize),
                CombFilter::new((sr * comb_secs[3]) as usize),
            ],
            allpasses: [
                AllpassFilter::new((sr * ap_secs[0]) as usize),
                AllpassFilter::new((sr * ap_secs[1]) as usize),
            ],
        }
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        if (self.sample_rate - sample_rate).abs() > 1.0 {
            *self = Self::new(sample_rate);
        }
    }

    pub fn clear(&mut self) {
        self.delay_buf.fill(0.0);
        self.delay_write_idx = 0;
        self.delay_lp_state = 0.0;
        for c in &mut self.combs {
            c.clear();
        }
        for a in &mut self.allpasses {
            a.clear();
        }
    }

    #[inline]
    pub fn process_block(
        &mut self,
        buffer: &mut [f32],
        enabled: bool,
        delay_ms: f32,
        delay_feedback: f32,
        delay_mix: f32,
        reverb_size: f32,
        reverb_damping: f32,
        reverb_mix: f32,
    ) {
        if !enabled || (delay_mix <= 0.001 && reverb_mix <= 0.001) {
            return;
        }

        let buf_len = self.delay_buf.len();
        let max_delay = (buf_len.saturating_sub(2)) as f32;
        let delay_samples = (delay_ms * 0.001 * self.sample_rate).clamp(1.0, max_delay);
        let d_fb = delay_feedback.clamp(0.0, 0.78);
        let d_mix = delay_mix.clamp(0.0, 1.0);

        // Map size 0.1..0.98 to comb feedback 0.50..0.90
        let r_fb = (0.45 + reverb_size.clamp(0.1, 0.98) * 0.45).clamp(0.45, 0.91);
        let r_damp = reverb_damping.clamp(0.0, 0.95);
        let r_mix = reverb_mix.clamp(0.0, 1.0);

        for s in buffer.iter_mut() {
            let mut x = *s;

            // --- Delay (linear interpolation + warm 1-pole feedback lowpass) ---
            if d_mix > 0.001 {
                let mut read_pos = self.delay_write_idx as f32 - delay_samples;
                if read_pos < 0.0 {
                    read_pos += buf_len as f32;
                }
                let idx0 = read_pos as usize % buf_len;
                let idx1 = (idx0 + 1) % buf_len;
                let frac = read_pos - read_pos.floor();
                let delayed = self.delay_buf[idx0] * (1.0 - frac) + self.delay_buf[idx1] * frac;

                // One-pole lowpass in feedback path (~3.5 kHz warmth)
                self.delay_lp_state = self.delay_lp_state * 0.45 + delayed * 0.55;
                if self.delay_lp_state.abs() < 1e-18 {
                    self.delay_lp_state = 0.0;
                }
                let write_val = x + self.delay_lp_state * d_fb;
                self.delay_buf[self.delay_write_idx] = if write_val.abs() < 1e-18 {
                    0.0
                } else {
                    write_val
                };
                self.delay_write_idx += 1;
                if self.delay_write_idx >= buf_len {
                    self.delay_write_idx = 0;
                }

                x = x * (1.0 - d_mix * 0.4) + delayed * d_mix;
            }

            // --- Reverb (4 parallel combs + 2 series allpasses) ---
            if r_mix > 0.001 {
                let rev_in = x * 0.35;
                let mut acc = 0.0;
                for c in &mut self.combs {
                    acc += c.process(rev_in, r_fb, r_damp);
                }
                acc *= 0.25;
                for a in &mut self.allpasses {
                    acc = a.process(acc);
                }
                x = x * (1.0 - r_mix * 0.45) + acc * (r_mix * 1.6);
            }

            *s = x;
        }
    }
}

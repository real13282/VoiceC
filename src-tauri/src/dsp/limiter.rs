use crate::params::lin_to_db;

/// Fast peak limiter with -0.5 dBFS ceiling, NaN/Inf sanitization, and hard clamp.
pub struct OutputLimiter {
    sample_rate: f32,
    env: f32,
    ceiling: f32,
    max_gr_db: f32,
}

impl OutputLimiter {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            sample_rate: sample_rate.max(8000.0),
            env: 0.0,
            // -0.5 dBFS
            ceiling: 0.944,
            max_gr_db: 0.0,
        }
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(8000.0);
    }

    #[inline]
    pub fn last_gr_db(&self) -> f32 {
        self.max_gr_db
    }

    #[inline]
    pub fn process_block(&mut self, buffer: &mut [f32]) {
        let att = (-1.0 / (0.0005 * self.sample_rate)).exp();
        let rel = (-1.0 / (0.060 * self.sample_rate)).exp();
        let mut min_gain = 1.0_f32;

        for s in buffer.iter_mut() {
            let mut x = *s;
            if !x.is_finite() {
                x = 0.0;
            }
            let abs_x = x.abs();
            let c = if abs_x > self.env { att } else { rel };
            self.env = c * self.env + (1.0 - c) * abs_x;

            let gain = if self.env > self.ceiling {
                self.ceiling / self.env
            } else {
                1.0
            };
            if gain < min_gain {
                min_gain = gain;
            }
            let out = (x * gain).clamp(-0.99, 0.99);
            *s = if out.abs() < 1e-18 { 0.0 } else { out };
        }

        // Report positive dB reduction (0.0 = no limiting)
        self.max_gr_db = if min_gain < 0.999 {
            (-lin_to_db(min_gain)).max(0.0)
        } else {
            0.0
        };
    }
}

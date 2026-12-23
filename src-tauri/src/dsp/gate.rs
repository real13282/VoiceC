use crate::params::db_to_lin;

/// Smooth noise gate with 3 dB hysteresis followed by a feed-forward vocal compressor.
/// Zero heap allocations.
pub struct NoiseGateCompressor {
    sample_rate: f32,
    gate_env: f32,
    gate_open: bool,
    gate_gain: f32,
    comp_env: f32,
}

impl NoiseGateCompressor {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            sample_rate: sample_rate.max(8000.0),
            gate_env: 0.0,
            gate_open: false,
            gate_gain: 0.0,
            comp_env: 0.0,
        }
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(8000.0);
    }

    #[inline]
    pub fn current_gate_gain(&self) -> f32 {
        self.gate_gain
    }

    #[inline]
    fn coeff(ms: f32, sample_rate: f32) -> f32 {
        let secs = (ms * 0.001).max(0.0002);
        (-1.0 / (secs * sample_rate)).exp()
    }

    #[inline]
    pub fn process_block(
        &mut self,
        buffer: &mut [f32],
        gate_enabled: bool,
        gate_threshold_db: f32,
        gate_attack_ms: f32,
        gate_release_ms: f32,
        comp_enabled: bool,
        comp_threshold_db: f32,
        comp_ratio: f32,
    ) {
        let sr = self.sample_rate;

        let open_thresh = db_to_lin(gate_threshold_db);
        // 3 dB hysteresis avoids chattering on keyboard clicks and room hum
        let close_thresh = db_to_lin(gate_threshold_db - 3.0);
        let env_att = Self::coeff(2.0, sr);
        let env_rel = Self::coeff(45.0, sr);
        let g_att = Self::coeff(gate_attack_ms, sr);
        let g_rel = Self::coeff(gate_release_ms, sr);

        let c_att = Self::coeff(5.0, sr);
        let c_rel = Self::coeff(85.0, sr);
        let ratio = comp_ratio.clamp(1.0, 20.0);
        let slope = 1.0 - 1.0 / ratio;
        // Moderate automatic makeup gain based on threshold and ratio
        let makeup = if comp_enabled {
            let expected_gr = (-comp_threshold_db * 0.35 * slope).clamp(0.0, 6.0);
            db_to_lin(expected_gr)
        } else {
            1.0
        };

        for sample in buffer.iter_mut() {
            let mut x = *sample;
            if !x.is_finite() {
                x = 0.0;
            }
            let abs_x = x.abs();

            // --- Noise Gate ---
            if gate_enabled {
                let ec = if abs_x > self.gate_env {
                    env_att
                } else {
                    env_rel
                };
                self.gate_env = ec * self.gate_env + (1.0 - ec) * abs_x;

                if self.gate_open {
                    if self.gate_env < close_thresh {
                        self.gate_open = false;
                    }
                } else if self.gate_env >= open_thresh {
                    self.gate_open = true;
                }

                let target = if self.gate_open { 1.0 } else { 0.0 };
                let gc = if target > self.gate_gain {
                    g_att
                } else {
                    g_rel
                };
                self.gate_gain = gc * self.gate_gain + (1.0 - gc) * target;
                x *= self.gate_gain;
            } else {
                self.gate_open = true;
                self.gate_gain = 1.0;
            }

            // --- Feed-forward Compressor ---
            if comp_enabled {
                let ax = x.abs();
                let cc = if ax > self.comp_env { c_att } else { c_rel };
                self.comp_env = cc * self.comp_env + (1.0 - cc) * ax;

                let env_db = 20.0 * self.comp_env.max(1e-6).log10();
                let gain_db = if env_db > comp_threshold_db {
                    (comp_threshold_db - env_db) * slope
                } else {
                    0.0
                };
                x *= db_to_lin(gain_db) * makeup;
            }

            *sample = if x.abs() < 1e-18 { 0.0 } else { x };
        }
    }
}

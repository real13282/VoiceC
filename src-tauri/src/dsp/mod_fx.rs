use std::f32::consts::TAU;

/// Creative modulation & distortion block: Ring Modulator + Bitcrusher + WaveShaper.
/// Zero heap allocations.
pub struct ModDistSection {
    sample_rate: f32,
    ring_phase: f32,
    hold_counter: f32,
    held_sample: f32,
}

impl ModDistSection {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            sample_rate: sample_rate.max(8000.0),
            ring_phase: 0.0,
            hold_counter: 0.0,
            held_sample: 0.0,
        }
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(8000.0);
    }

    #[inline]
    pub fn process_ring_mod(
        &mut self,
        buffer: &mut [f32],
        enabled: bool,
        freq_hz: f32,
        mix: f32,
    ) {
        if !enabled || mix <= 0.001 {
            return;
        }
        let m = mix.clamp(0.0, 1.0);
        let phase_inc = TAU * freq_hz.clamp(10.0, 1000.0) / self.sample_rate;
        for s in buffer.iter_mut() {
            let dry = *s;
            let wet = dry * self.ring_phase.sin();
            self.ring_phase += phase_inc;
            if self.ring_phase >= TAU {
                self.ring_phase -= TAU;
            }
            *s = dry * (1.0 - m) + wet * m;
        }
    }

    #[inline]
    pub fn process_distortion(
        &mut self,
        buffer: &mut [f32],
        enabled: bool,
        bit_depth: f32,
        downsample: f32,
        drive: f32,
        mix: f32,
    ) {
        if !enabled || mix <= 0.001 {
            return;
        }
        let m = mix.clamp(0.0, 1.0);
        let bits = bit_depth.clamp(2.0, 16.0);
        let steps = 2.0_f32.powf(bits - 1.0);
        let inv_steps = 1.0 / steps;
        let ds = downsample.clamp(1.0, 24.0);
        let drv = drive.clamp(1.0, 20.0);
        let norm = drv.tanh().max(1e-4);
        let use_crush = bits < 15.5 || ds > 1.05;

        for s in buffer.iter_mut() {
            let dry = *s;
            let mut wet = dry;

            if use_crush {
                self.hold_counter += 1.0;
                if self.hold_counter >= ds {
                    self.hold_counter -= ds;
                    let q = (wet * steps).round() * inv_steps;
                    self.held_sample = q;
                }
                wet = self.held_sample;
            }

            // Slight asymmetry adds warm vocal grit for megaphone/demon presets
            wet = ((wet * drv + 0.04 * wet * wet * drv).tanh()) / norm;
            *s = dry * (1.0 - m) + wet * m;
        }
    }
}

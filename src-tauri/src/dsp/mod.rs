pub mod biquad;
pub mod gate;
pub mod limiter;
pub mod mod_fx;
pub mod space;
pub mod stretch;

use std::sync::atomic::Ordering;

use crate::params::{db_to_lin, AudioTelemetry, DspParams};
use biquad::FilterEqSection;
use gate::NoiseGateCompressor;
use limiter::OutputLimiter;
use mod_fx::ModDistSection;
use space::SpaceSection;
use stretch::PitchFormantShifter;

pub const MAX_BLOCK_SIZE: usize = 2048;

/// Complete real-time mono DSP processing chain.
/// Every buffer is pre-allocated at construction time so `process_block` performs
/// zero heap allocations and zero mutex locks.
pub struct DspChain {
    sample_rate: f32,
    gate_comp: NoiseGateCompressor,
    shifter: PitchFormantShifter,
    eq: FilterEqSection,
    mod_dist: ModDistSection,
    space: SpaceSection,
    limiter: OutputLimiter,
    // Pre-allocated scratch buffers (never resized in audio thread)
    dry_buf: Vec<f32>,
    work_buf: Vec<f32>,
    stretch_out_buf: Vec<f32>,
    // Track pitch/formant active state for smooth click-free transitions
    stretch_was_active: bool,
    crossfade_remaining: usize,
    // Smoothed meter ballistics
    in_rms_smooth: f32,
    out_rms_smooth: f32,
    in_peak_smooth: f32,
    out_peak_smooth: f32,
}

impl DspChain {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8000.0);
        Self {
            sample_rate: sr,
            gate_comp: NoiseGateCompressor::new(sr),
            shifter: PitchFormantShifter::new(sr, 0),
            eq: FilterEqSection::new(sr),
            mod_dist: ModDistSection::new(sr),
            space: SpaceSection::new(sr),
            limiter: OutputLimiter::new(sr),
            dry_buf: vec![0.0; MAX_BLOCK_SIZE],
            work_buf: vec![0.0; MAX_BLOCK_SIZE],
            stretch_out_buf: vec![0.0; MAX_BLOCK_SIZE],
            stretch_was_active: false,
            crossfade_remaining: 0,
            in_rms_smooth: 0.0,
            out_rms_smooth: 0.0,
            in_peak_smooth: 0.0,
            out_peak_smooth: 0.0,
        }
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        let sr = sample_rate.max(8000.0);
        self.sample_rate = sr;
        self.gate_comp.set_sample_rate(sr);
        self.shifter.reconfigure(sr, self.shifter.quality());
        self.eq.set_sample_rate(sr);
        self.mod_dist.set_sample_rate(sr);
        self.space.set_sample_rate(sr);
        self.limiter.set_sample_rate(sr);
    }

    #[inline]
    pub fn stretch_latency_ms(&self) -> f32 {
        (self.shifter.latency_samples() as f32) * 1000.0 / self.sample_rate
    }

    /// Processes a block of mono audio (`input.len() == output.len() <= MAX_BLOCK_SIZE`).
    /// Updates lock-free telemetry atomics in-place.
    /// Returns whether the pitch/formant shifter is currently active.
    pub fn process_block(
        &mut self,
        input: &[f32],
        output: &mut [f32],
        params: &DspParams,
        telemetry: &AudioTelemetry,
    ) -> bool {
        let n = input.len().min(output.len()).min(MAX_BLOCK_SIZE);
        if n == 0 {
            return self.stretch_was_active;
        }

        let in_gain = db_to_lin(params.input_gain_db.load());
        let dry = &mut self.dry_buf[..n];
        let work = &mut self.work_buf[..n];

        // 1. Input gain + input metering
        let mut in_peak = 0.0_f32;
        let mut in_sum_sq = 0.0_f32;
        for i in 0..n {
            let raw = input[i];
            let s = if raw.is_finite() { raw * in_gain } else { 0.0 };
            dry[i] = s;
            work[i] = s;
            let a = s.abs();
            if a > in_peak {
                in_peak = a;
            }
            in_sum_sq += s * s;
        }
        let in_rms = (in_sum_sq / n as f32).sqrt();
        self.in_peak_smooth = in_peak.max(self.in_peak_smooth * 0.82);
        self.in_rms_smooth = in_rms * 0.45 + self.in_rms_smooth * 0.55;
        telemetry.input_peak.store(self.in_peak_smooth);
        telemetry.input_rms.store(self.in_rms_smooth);

        // Master bypass: clean input straight to limiter
        if params.master_bypass.load(Ordering::Relaxed) {
            output[..n].copy_from_slice(dry);
            self.limiter.process_block(&mut output[..n]);
            self.update_output_meters(&output[..n], telemetry, 1.0);
            telemetry.stretch_active.store(false, Ordering::Relaxed);
            self.stretch_was_active = false;
            return false;
        }

        // 2. Noise Gate & Compressor
        self.gate_comp.process_block(
            work,
            params.gate_enabled.load(Ordering::Relaxed),
            params.gate_threshold_db.load(),
            params.gate_attack_ms.load(),
            params.gate_release_ms.load(),
            params.comp_enabled.load(Ordering::Relaxed),
            params.comp_threshold_db.load(),
            params.comp_ratio.load(),
        );
        let gate_gain = self.gate_comp.current_gate_gain();

        // 3. Pitch + Formants (Signalsmith Stretch)
        // Automatically bypassed with zero latency when disabled or at neutral settings.
        let pitch_enabled = params.pitch_enabled.load(Ordering::Relaxed);
        let pitch_st = params.pitch_semitones.load();
        let formant_st = params.formant_semitones.load();
        let formant_comp = params.formant_compensate.load(Ordering::Relaxed);
        let quality = params.stretch_quality.load(Ordering::Relaxed).min(1);

        let stretch_active =
            pitch_enabled && (pitch_st.abs() >= 0.05 || formant_st.abs() >= 0.05);

        if stretch_active {
            if self.shifter.quality() != quality {
                self.shifter.reconfigure(self.sample_rate, quality);
                self.crossfade_remaining = 64;
            }
            if !self.stretch_was_active {
                self.shifter.reset();
                self.crossfade_remaining = 64;
            }
            self.shifter.set_params(pitch_st, formant_st, formant_comp);
            let stretch_out = &mut self.stretch_out_buf[..n];
            self.shifter.process(work, stretch_out);

            if self.crossfade_remaining > 0 {
                let total = 64.0_f32;
                for i in 0..n {
                    if self.crossfade_remaining > 0 {
                        let t = 1.0 - (self.crossfade_remaining as f32 / total);
                        work[i] = work[i] * (1.0 - t) + stretch_out[i] * t;
                        self.crossfade_remaining -= 1;
                    } else {
                        work[i] = stretch_out[i];
                    }
                }
            } else {
                work.copy_from_slice(stretch_out);
            }
        } else if self.stretch_was_active {
            self.shifter.reset();
            self.crossfade_remaining = 0;
        }
        self.stretch_was_active = stretch_active;
        telemetry
            .stretch_active
            .store(stretch_active, Ordering::Relaxed);

        // 4. Filters & 3-band EQ (Biquad)
        self.eq.process_block(
            work,
            params.eq_enabled.load(Ordering::Relaxed),
            params.hpf_freq_hz.load(),
            params.lpf_freq_hz.load(),
            params.eq_low_db.load(),
            params.eq_mid_db.load(),
            params.eq_high_db.load(),
        );

        // 5. Ring Modulator (Robot / Alien / Dalek)
        self.mod_dist.process_ring_mod(
            work,
            params.ring_enabled.load(Ordering::Relaxed),
            params.ring_freq_hz.load(),
            params.ring_mix.load(),
        );

        // 6. Bitcrusher & WaveShaper (Megaphone / Demon)
        self.mod_dist.process_distortion(
            work,
            params.dist_enabled.load(Ordering::Relaxed),
            params.bit_depth.load(),
            params.downsample.load(),
            params.drive.load(),
            params.dist_mix.load(),
        );

        // 7. Delay & Reverb (Cave / Stadium / Helmet)
        self.space.process_block(
            work,
            params.space_enabled.load(Ordering::Relaxed),
            params.delay_ms.load(),
            params.delay_feedback.load(),
            params.delay_mix.load(),
            params.reverb_size.load(),
            params.reverb_damping.load(),
            params.reverb_mix.load(),
        );

        // 8. Dry/Wet Mix & Output Gain
        let wet = params.dry_wet.load().clamp(0.0, 1.0);
        let dry_amt = 1.0 - wet;
        let out_gain = db_to_lin(params.output_gain_db.load());
        for i in 0..n {
            output[i] = (dry[i] * dry_amt + work[i] * wet) * out_gain;
        }

        // 9. Output Limiter
        self.limiter.process_block(&mut output[..n]);
        self.update_output_meters(&output[..n], telemetry, gate_gain);

        stretch_active
    }

    #[inline]
    fn update_output_meters(
        &mut self,
        output: &[f32],
        telemetry: &AudioTelemetry,
        gate_gain: f32,
    ) {
        let mut out_peak = 0.0_f32;
        let mut out_sum_sq = 0.0_f32;
        for &s in output {
            let a = s.abs();
            if a > out_peak {
                out_peak = a;
            }
            out_sum_sq += s * s;
        }
        let out_rms = (out_sum_sq / output.len().max(1) as f32).sqrt();
        self.out_peak_smooth = out_peak.max(self.out_peak_smooth * 0.82);
        self.out_rms_smooth = out_rms * 0.45 + self.out_rms_smooth * 0.55;
        telemetry.output_peak.store(self.out_peak_smooth);
        telemetry.output_rms.store(self.out_rms_smooth);
        telemetry.gate_gain.store(gate_gain);
        telemetry.limiter_gr_db.store(self.limiter.last_gr_db());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::params::lin_to_db;
    use std::f32::consts::TAU;

    fn sine_wave(len: usize, freq: f32, sr: f32, amp: f32) -> Vec<f32> {
        (0..len)
            .map(|i| (TAU * freq * (i as f32) / sr).sin() * amp)
            .collect()
    }

    fn rms(xs: &[f32]) -> f32 {
        (xs.iter().map(|v| v * v).sum::<f32>() / xs.len().max(1) as f32).sqrt()
    }

    #[test]
    fn test_signalsmith_stretch_ffi() {
        let sr = 48000.0;
        let mut shifter = PitchFormantShifter::new(sr, 0);
        assert!(shifter.latency_samples() > 0);
        shifter.set_params(7.0, -2.0, true);

        let block = 256;
        let mut out = vec![0.0_f32; block];
        let mut total_energy = 0.0_f32;

        for b in 0..16 {
            let input: Vec<f32> = (0..block)
                .map(|i| {
                    let t = (b * block + i) as f32 / sr;
                    (TAU * 440.0 * t).sin() * 0.5
                })
                .collect();
            shifter.process(&input, &mut out);
            for &s in &out {
                assert!(s.is_finite(), "Non-finite sample from SignalsmithStretch");
                total_energy += s * s;
            }
        }
        assert!(
            total_energy > 1.0,
            "Expected non-zero output energy, got {total_energy}"
        );
    }

    #[test]
    fn test_noise_gate_and_compressor() {
        let sr = 48000.0;
        let mut gc = NoiseGateCompressor::new(sr);
        let block = 512;

        // Low-level noise (-60 dB = 0.001) should be strongly attenuated under -40 dB gate
        let mut quiet = sine_wave(block * 12, 200.0, sr, db_to_lin(-60.0));
        for chunk in quiet.chunks_mut(block) {
            gc.process_block(chunk, true, -40.0, 2.0, 80.0, false, -18.0, 3.0);
        }
        let quiet_tail_rms = rms(&quiet[quiet.len() - block..]);
        assert!(
            quiet_tail_rms < db_to_lin(-65.0),
            "Gate failed to attenuate quiet noise: rms={quiet_tail_rms}"
        );

        // Loud signal (-10 dB) should open gate and pass cleanly
        let mut loud = sine_wave(block * 8, 440.0, sr, db_to_lin(-10.0));
        for chunk in loud.chunks_mut(block) {
            gc.process_block(chunk, true, -40.0, 2.0, 80.0, true, -18.0, 4.0);
        }
        let loud_tail_rms = rms(&loud[loud.len() - block..]);
        assert!(
            loud_tail_rms > db_to_lin(-22.0),
            "Gate blocked loud voice signal: rms={loud_tail_rms}"
        );
    }

    #[test]
    fn test_biquad_hpf_lpf() {
        let sr = 48000.0;
        let len = 4096;

        // HPF at 1000 Hz: attenuate 60 Hz > 20 dB, pass 4000 Hz
        let mut eq_hp = FilterEqSection::new(sr);
        let mut low = sine_wave(len, 60.0, sr, 0.5);
        eq_hp.process_block(&mut low, true, 1000.0, 18000.0, 0.0, 0.0, 0.0);
        let low_att_db = lin_to_db(rms(&low[len / 2..]) / (0.5 * std::f32::consts::FRAC_1_SQRT_2));
        assert!(
            low_att_db < -20.0,
            "HPF should attenuate 60 Hz by >20 dB, got {low_att_db} dB"
        );

        let mut eq_hp2 = FilterEqSection::new(sr);
        let mut high = sine_wave(len, 4000.0, sr, 0.5);
        eq_hp2.process_block(&mut high, true, 1000.0, 18000.0, 0.0, 0.0, 0.0);
        let high_att_db =
            lin_to_db(rms(&high[len / 2..]) / (0.5 * std::f32::consts::FRAC_1_SQRT_2));
        assert!(
            high_att_db > -3.0,
            "HPF should pass 4000 Hz, got {high_att_db} dB"
        );

        // LPF at 1000 Hz: attenuate 8000 Hz > 20 dB, pass 150 Hz
        let mut eq_lp = FilterEqSection::new(sr);
        let mut hf = sine_wave(len, 8000.0, sr, 0.5);
        eq_lp.process_block(&mut hf, true, 20.0, 1000.0, 0.0, 0.0, 0.0);
        let hf_att_db = lin_to_db(rms(&hf[len / 2..]) / (0.5 * std::f32::consts::FRAC_1_SQRT_2));
        assert!(
            hf_att_db < -20.0,
            "LPF should attenuate 8000 Hz by >20 dB, got {hf_att_db} dB"
        );

        let mut eq_lp2 = FilterEqSection::new(sr);
        let mut lf = sine_wave(len, 150.0, sr, 0.5);
        eq_lp2.process_block(&mut lf, true, 20.0, 1000.0, 0.0, 0.0, 0.0);
        let lf_att_db = lin_to_db(rms(&lf[len / 2..]) / (0.5 * std::f32::consts::FRAC_1_SQRT_2));
        assert!(
            lf_att_db > -3.0,
            "LPF should pass 150 Hz, got {lf_att_db} dB"
        );
    }

    #[test]
    fn test_mod_and_space_and_limiter() {
        let sr = 48000.0;
        let mut md = ModDistSection::new(sr);
        let mut buf = sine_wave(1024, 300.0, sr, 0.5);
        let orig = buf.clone();
        md.process_ring_mod(&mut buf, true, 120.0, 1.0);
        let diff: f32 = buf
            .iter()
            .zip(orig.iter())
            .map(|(a, b)| (a - b).abs())
            .sum();
        assert!(diff > 10.0, "Ring modulator did not alter signal");

        md.process_distortion(&mut buf, true, 6.0, 3.0, 5.0, 0.8);
        assert!(buf.iter().all(|v| v.is_finite()));

        let mut space = SpaceSection::new(sr);
        space.process_block(&mut buf, true, 120.0, 0.4, 0.4, 0.7, 0.4, 0.5);
        let mut tail = vec![0.0_f32; 2048];
        space.process_block(&mut tail, true, 120.0, 0.4, 0.4, 0.7, 0.4, 0.5);
        assert!(rms(&tail) > 1e-4, "Space reverb/delay produced empty tail");

        let mut lim = OutputLimiter::new(sr);
        let mut hot = sine_wave(512, 440.0, sr, db_to_lin(12.0));
        hot[10] = f32::NAN;
        hot[11] = f32::INFINITY;
        lim.process_block(&mut hot);
        for &s in &hot {
            assert!(s.is_finite());
            assert!(s.abs() <= 1.0, "Limiter exceeded 1.0: {s}");
        }
        assert_eq!(hot[10], 0.0);
        assert_eq!(hot[11], 0.0);
        assert!(lim.last_gr_db() > 1.0);
    }

    #[test]
    fn test_full_dsp_chain_stability() {
        let sr = 48000.0;
        let mut chain = DspChain::new(sr);
        let params = DspParams::default();
        let telemetry = AudioTelemetry::default();
        let block = 256;
        let mut out = vec![0.0_f32; block];

        for b in 0..100 {
            match b {
                10 => {
                    params.pitch_enabled.store(true, Ordering::Relaxed);
                    params.pitch_semitones.store(-5.0);
                    params.formant_semitones.store(-4.0);
                }
                30 => {
                    params.ring_enabled.store(true, Ordering::Relaxed);
                    params.dist_enabled.store(true, Ordering::Relaxed);
                    params.space_enabled.store(true, Ordering::Relaxed);
                    params.reverb_mix.store(0.5);
                    params.delay_mix.store(0.3);
                }
                50 => {
                    params.master_bypass.store(true, Ordering::Relaxed);
                }
                65 => {
                    params.master_bypass.store(false, Ordering::Relaxed);
                    params.pitch_enabled.store(false, Ordering::Relaxed);
                }
                _ => {}
            }
            let input: Vec<f32> = (0..block)
                .map(|i| {
                    let t = (b * block + i) as f32 / sr;
                    (TAU * 220.0 * t).sin() * 0.4 + (TAU * 660.0 * t).sin() * 0.15
                })
                .collect();
            chain.process_block(&input, &mut out, &params, &telemetry);
            for &s in &out {
                assert!(s.is_finite(), "Non-finite sample at block {b}");
                assert!(s.abs() <= 1.0, "Sample out of bounds at block {b}: {s}");
            }
        }
    }
}

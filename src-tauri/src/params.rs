use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

/// Lock-free atomic f32 wrapper backed by AtomicU32.
#[derive(Debug)]
pub struct AtomicF32(AtomicU32);

impl AtomicF32 {
    pub fn new(value: f32) -> Self {
        Self(AtomicU32::new(value.to_bits()))
    }

    #[inline]
    pub fn load(&self) -> f32 {
        f32::from_bits(self.0.load(Ordering::Relaxed))
    }

    #[inline]
    pub fn store(&self, value: f32) {
        self.0.store(value.to_bits(), Ordering::Relaxed);
    }
}

/// Complete lock-free parameter bank shared between the UI IPC thread and the DSP thread.
#[derive(Debug)]
pub struct DspParams {
    // Global / Master
    pub master_bypass: AtomicBool,
    pub input_gain_db: AtomicF32,
    pub output_gain_db: AtomicF32,
    pub dry_wet: AtomicF32,
    pub monitor_enabled: AtomicBool,
    pub monitor_gain_db: AtomicF32,

    // Noise Gate & Compressor
    pub gate_enabled: AtomicBool,
    pub gate_threshold_db: AtomicF32,
    pub gate_attack_ms: AtomicF32,
    pub gate_release_ms: AtomicF32,
    pub comp_enabled: AtomicBool,
    pub comp_threshold_db: AtomicF32,
    pub comp_ratio: AtomicF32,

    // Pitch + Formants (Signalsmith Stretch)
    pub pitch_enabled: AtomicBool,
    pub pitch_semitones: AtomicF32,
    pub formant_semitones: AtomicF32,
    pub formant_compensate: AtomicBool,
    /// 0 = low-latency voice mode, 1 = high-quality mode
    pub stretch_quality: AtomicU32,

    // Filters & 3-band EQ (Biquad)
    pub eq_enabled: AtomicBool,
    pub hpf_freq_hz: AtomicF32,
    pub lpf_freq_hz: AtomicF32,
    pub eq_low_db: AtomicF32,
    pub eq_mid_db: AtomicF32,
    pub eq_high_db: AtomicF32,

    // Ring Modulator
    pub ring_enabled: AtomicBool,
    pub ring_freq_hz: AtomicF32,
    pub ring_mix: AtomicF32,

    // Bitcrusher & WaveShaper
    pub dist_enabled: AtomicBool,
    pub bit_depth: AtomicF32,
    pub downsample: AtomicF32,
    pub drive: AtomicF32,
    pub dist_mix: AtomicF32,

    // Space (Delay & Reverb)
    pub space_enabled: AtomicBool,
    pub delay_ms: AtomicF32,
    pub delay_feedback: AtomicF32,
    pub delay_mix: AtomicF32,
    pub reverb_size: AtomicF32,
    pub reverb_damping: AtomicF32,
    pub reverb_mix: AtomicF32,
}

impl Default for DspParams {
    fn default() -> Self {
        Self::from_snapshot(&DspParamsSnapshot::default())
    }
}

impl DspParams {
    pub fn from_snapshot(s: &DspParamsSnapshot) -> Self {
        Self {
            master_bypass: AtomicBool::new(s.master_bypass),
            input_gain_db: AtomicF32::new(s.input_gain_db),
            output_gain_db: AtomicF32::new(s.output_gain_db),
            dry_wet: AtomicF32::new(s.dry_wet),
            monitor_enabled: AtomicBool::new(s.monitor_enabled),
            monitor_gain_db: AtomicF32::new(s.monitor_gain_db),

            gate_enabled: AtomicBool::new(s.gate_enabled),
            gate_threshold_db: AtomicF32::new(s.gate_threshold_db),
            gate_attack_ms: AtomicF32::new(s.gate_attack_ms),
            gate_release_ms: AtomicF32::new(s.gate_release_ms),
            comp_enabled: AtomicBool::new(s.comp_enabled),
            comp_threshold_db: AtomicF32::new(s.comp_threshold_db),
            comp_ratio: AtomicF32::new(s.comp_ratio),

            pitch_enabled: AtomicBool::new(s.pitch_enabled),
            pitch_semitones: AtomicF32::new(s.pitch_semitones),
            formant_semitones: AtomicF32::new(s.formant_semitones),
            formant_compensate: AtomicBool::new(s.formant_compensate),
            stretch_quality: AtomicU32::new(s.stretch_quality.min(1)),

            eq_enabled: AtomicBool::new(s.eq_enabled),
            hpf_freq_hz: AtomicF32::new(s.hpf_freq_hz),
            lpf_freq_hz: AtomicF32::new(s.lpf_freq_hz),
            eq_low_db: AtomicF32::new(s.eq_low_db),
            eq_mid_db: AtomicF32::new(s.eq_mid_db),
            eq_high_db: AtomicF32::new(s.eq_high_db),

            ring_enabled: AtomicBool::new(s.ring_enabled),
            ring_freq_hz: AtomicF32::new(s.ring_freq_hz),
            ring_mix: AtomicF32::new(s.ring_mix),

            dist_enabled: AtomicBool::new(s.dist_enabled),
            bit_depth: AtomicF32::new(s.bit_depth),
            downsample: AtomicF32::new(s.downsample),
            drive: AtomicF32::new(s.drive),
            dist_mix: AtomicF32::new(s.dist_mix),

            space_enabled: AtomicBool::new(s.space_enabled),
            delay_ms: AtomicF32::new(s.delay_ms),
            delay_feedback: AtomicF32::new(s.delay_feedback),
            delay_mix: AtomicF32::new(s.delay_mix),
            reverb_size: AtomicF32::new(s.reverb_size),
            reverb_damping: AtomicF32::new(s.reverb_damping),
            reverb_mix: AtomicF32::new(s.reverb_mix),
        }
    }

    pub fn to_snapshot(&self) -> DspParamsSnapshot {
        DspParamsSnapshot {
            master_bypass: self.master_bypass.load(Ordering::Relaxed),
            input_gain_db: self.input_gain_db.load(),
            output_gain_db: self.output_gain_db.load(),
            dry_wet: self.dry_wet.load(),
            monitor_enabled: self.monitor_enabled.load(Ordering::Relaxed),
            monitor_gain_db: self.monitor_gain_db.load(),

            gate_enabled: self.gate_enabled.load(Ordering::Relaxed),
            gate_threshold_db: self.gate_threshold_db.load(),
            gate_attack_ms: self.gate_attack_ms.load(),
            gate_release_ms: self.gate_release_ms.load(),
            comp_enabled: self.comp_enabled.load(Ordering::Relaxed),
            comp_threshold_db: self.comp_threshold_db.load(),
            comp_ratio: self.comp_ratio.load(),

            pitch_enabled: self.pitch_enabled.load(Ordering::Relaxed),
            pitch_semitones: self.pitch_semitones.load(),
            formant_semitones: self.formant_semitones.load(),
            formant_compensate: self.formant_compensate.load(Ordering::Relaxed),
            stretch_quality: self.stretch_quality.load(Ordering::Relaxed),

            eq_enabled: self.eq_enabled.load(Ordering::Relaxed),
            hpf_freq_hz: self.hpf_freq_hz.load(),
            lpf_freq_hz: self.lpf_freq_hz.load(),
            eq_low_db: self.eq_low_db.load(),
            eq_mid_db: self.eq_mid_db.load(),
            eq_high_db: self.eq_high_db.load(),

            ring_enabled: self.ring_enabled.load(Ordering::Relaxed),
            ring_freq_hz: self.ring_freq_hz.load(),
            ring_mix: self.ring_mix.load(),

            dist_enabled: self.dist_enabled.load(Ordering::Relaxed),
            bit_depth: self.bit_depth.load(),
            downsample: self.downsample.load(),
            drive: self.drive.load(),
            dist_mix: self.dist_mix.load(),

            space_enabled: self.space_enabled.load(Ordering::Relaxed),
            delay_ms: self.delay_ms.load(),
            delay_feedback: self.delay_feedback.load(),
            delay_mix: self.delay_mix.load(),
            reverb_size: self.reverb_size.load(),
            reverb_damping: self.reverb_damping.load(),
            reverb_mix: self.reverb_mix.load(),
        }
    }

    pub fn apply_snapshot(&self, s: &DspParamsSnapshot) {
        self.master_bypass.store(s.master_bypass, Ordering::Relaxed);
        self.input_gain_db.store(s.input_gain_db.clamp(-24.0, 24.0));
        self.output_gain_db
            .store(s.output_gain_db.clamp(-24.0, 24.0));
        self.dry_wet.store(s.dry_wet.clamp(0.0, 1.0));
        self.monitor_enabled
            .store(s.monitor_enabled, Ordering::Relaxed);
        self.monitor_gain_db
            .store(s.monitor_gain_db.clamp(-48.0, 12.0));

        self.gate_enabled.store(s.gate_enabled, Ordering::Relaxed);
        self.gate_threshold_db
            .store(s.gate_threshold_db.clamp(-80.0, -5.0));
        self.gate_attack_ms.store(s.gate_attack_ms.clamp(0.5, 50.0));
        self.gate_release_ms
            .store(s.gate_release_ms.clamp(10.0, 500.0));
        self.comp_enabled.store(s.comp_enabled, Ordering::Relaxed);
        self.comp_threshold_db
            .store(s.comp_threshold_db.clamp(-48.0, 0.0));
        self.comp_ratio.store(s.comp_ratio.clamp(1.0, 20.0));

        self.pitch_enabled.store(s.pitch_enabled, Ordering::Relaxed);
        self.pitch_semitones
            .store(s.pitch_semitones.clamp(-12.0, 12.0));
        self.formant_semitones
            .store(s.formant_semitones.clamp(-12.0, 12.0));
        self.formant_compensate
            .store(s.formant_compensate, Ordering::Relaxed);
        self.stretch_quality
            .store(s.stretch_quality.min(1), Ordering::Relaxed);

        self.eq_enabled.store(s.eq_enabled, Ordering::Relaxed);
        self.hpf_freq_hz.store(s.hpf_freq_hz.clamp(20.0, 4000.0));
        self.lpf_freq_hz.store(s.lpf_freq_hz.clamp(400.0, 20000.0));
        self.eq_low_db.store(s.eq_low_db.clamp(-15.0, 15.0));
        self.eq_mid_db.store(s.eq_mid_db.clamp(-15.0, 15.0));
        self.eq_high_db.store(s.eq_high_db.clamp(-15.0, 15.0));

        self.ring_enabled.store(s.ring_enabled, Ordering::Relaxed);
        self.ring_freq_hz.store(s.ring_freq_hz.clamp(10.0, 1000.0));
        self.ring_mix.store(s.ring_mix.clamp(0.0, 1.0));

        self.dist_enabled.store(s.dist_enabled, Ordering::Relaxed);
        self.bit_depth.store(s.bit_depth.clamp(2.0, 16.0));
        self.downsample.store(s.downsample.clamp(1.0, 24.0));
        self.drive.store(s.drive.clamp(1.0, 20.0));
        self.dist_mix.store(s.dist_mix.clamp(0.0, 1.0));

        self.space_enabled.store(s.space_enabled, Ordering::Relaxed);
        self.delay_ms.store(s.delay_ms.clamp(10.0, 800.0));
        self.delay_feedback
            .store(s.delay_feedback.clamp(0.0, 0.78));
        self.delay_mix.store(s.delay_mix.clamp(0.0, 1.0));
        self.reverb_size.store(s.reverb_size.clamp(0.1, 0.98));
        self.reverb_damping
            .store(s.reverb_damping.clamp(0.0, 0.95));
        self.reverb_mix.store(s.reverb_mix.clamp(0.0, 1.0));
    }

    pub fn set_param(&self, key: &str, value: f32) -> Result<(), String> {
        let b = value >= 0.5;
        match key {
            "masterBypass" => self.master_bypass.store(b, Ordering::Relaxed),
            "inputGainDb" => self.input_gain_db.store(value.clamp(-24.0, 24.0)),
            "outputGainDb" => self.output_gain_db.store(value.clamp(-24.0, 24.0)),
            "dryWet" => self.dry_wet.store(value.clamp(0.0, 1.0)),
            "monitorEnabled" => self.monitor_enabled.store(b, Ordering::Relaxed),
            "monitorGainDb" => self.monitor_gain_db.store(value.clamp(-48.0, 12.0)),

            "gateEnabled" => self.gate_enabled.store(b, Ordering::Relaxed),
            "gateThresholdDb" => self.gate_threshold_db.store(value.clamp(-80.0, -5.0)),
            "gateAttackMs" => self.gate_attack_ms.store(value.clamp(0.5, 50.0)),
            "gateReleaseMs" => self.gate_release_ms.store(value.clamp(10.0, 500.0)),
            "compEnabled" => self.comp_enabled.store(b, Ordering::Relaxed),
            "compThresholdDb" => self.comp_threshold_db.store(value.clamp(-48.0, 0.0)),
            "compRatio" => self.comp_ratio.store(value.clamp(1.0, 20.0)),

            "pitchEnabled" => self.pitch_enabled.store(b, Ordering::Relaxed),
            "pitchSemitones" => self.pitch_semitones.store(value.clamp(-12.0, 12.0)),
            "formantSemitones" => self.formant_semitones.store(value.clamp(-12.0, 12.0)),
            "formantCompensate" => self.formant_compensate.store(b, Ordering::Relaxed),
            "stretchQuality" => self
                .stretch_quality
                .store((value.round() as i32).clamp(0, 1) as u32, Ordering::Relaxed),

            "eqEnabled" => self.eq_enabled.store(b, Ordering::Relaxed),
            "hpfFreqHz" => self.hpf_freq_hz.store(value.clamp(20.0, 4000.0)),
            "lpfFreqHz" => self.lpf_freq_hz.store(value.clamp(400.0, 20000.0)),
            "eqLowDb" => self.eq_low_db.store(value.clamp(-15.0, 15.0)),
            "eqMidDb" => self.eq_mid_db.store(value.clamp(-15.0, 15.0)),
            "eqHighDb" => self.eq_high_db.store(value.clamp(-15.0, 15.0)),

            "ringEnabled" => self.ring_enabled.store(b, Ordering::Relaxed),
            "ringFreqHz" => self.ring_freq_hz.store(value.clamp(10.0, 1000.0)),
            "ringMix" => self.ring_mix.store(value.clamp(0.0, 1.0)),

            "distEnabled" => self.dist_enabled.store(b, Ordering::Relaxed),
            "bitDepth" => self.bit_depth.store(value.clamp(2.0, 16.0)),
            "downsample" => self.downsample.store(value.clamp(1.0, 24.0)),
            "drive" => self.drive.store(value.clamp(1.0, 20.0)),
            "distMix" => self.dist_mix.store(value.clamp(0.0, 1.0)),

            "spaceEnabled" => self.space_enabled.store(b, Ordering::Relaxed),
            "delayMs" => self.delay_ms.store(value.clamp(10.0, 800.0)),
            "delayFeedback" => self.delay_feedback.store(value.clamp(0.0, 0.78)),
            "delayMix" => self.delay_mix.store(value.clamp(0.0, 1.0)),
            "reverbSize" => self.reverb_size.store(value.clamp(0.1, 0.98)),
            "reverbDamping" => self.reverb_damping.store(value.clamp(0.0, 0.95)),
            "reverbMix" => self.reverb_mix.store(value.clamp(0.0, 1.0)),
            other => return Err(format!("Parámetro desconocido: {other}")),
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DspParamsSnapshot {
    pub master_bypass: bool,
    pub input_gain_db: f32,
    pub output_gain_db: f32,
    pub dry_wet: f32,
    pub monitor_enabled: bool,
    pub monitor_gain_db: f32,

    pub gate_enabled: bool,
    pub gate_threshold_db: f32,
    pub gate_attack_ms: f32,
    pub gate_release_ms: f32,
    pub comp_enabled: bool,
    pub comp_threshold_db: f32,
    pub comp_ratio: f32,

    pub pitch_enabled: bool,
    pub pitch_semitones: f32,
    pub formant_semitones: f32,
    pub formant_compensate: bool,
    pub stretch_quality: u32,

    pub eq_enabled: bool,
    pub hpf_freq_hz: f32,
    pub lpf_freq_hz: f32,
    pub eq_low_db: f32,
    pub eq_mid_db: f32,
    pub eq_high_db: f32,

    pub ring_enabled: bool,
    pub ring_freq_hz: f32,
    pub ring_mix: f32,

    pub dist_enabled: bool,
    pub bit_depth: f32,
    pub downsample: f32,
    pub drive: f32,
    pub dist_mix: f32,

    pub space_enabled: bool,
    pub delay_ms: f32,
    pub delay_feedback: f32,
    pub delay_mix: f32,
    pub reverb_size: f32,
    pub reverb_damping: f32,
    pub reverb_mix: f32,
}

impl Default for DspParamsSnapshot {
    fn default() -> Self {
        Self {
            master_bypass: false,
            input_gain_db: 0.0,
            output_gain_db: 0.0,
            dry_wet: 1.0,
            monitor_enabled: false,
            monitor_gain_db: -6.0,

            gate_enabled: true,
            gate_threshold_db: -48.0,
            gate_attack_ms: 4.0,
            gate_release_ms: 140.0,
            comp_enabled: true,
            comp_threshold_db: -18.0,
            comp_ratio: 3.0,

            pitch_enabled: false,
            pitch_semitones: 0.0,
            formant_semitones: 0.0,
            formant_compensate: true,
            stretch_quality: 0,

            eq_enabled: true,
            hpf_freq_hz: 80.0,
            lpf_freq_hz: 16000.0,
            eq_low_db: 0.0,
            eq_mid_db: 1.0,
            eq_high_db: 1.5,

            ring_enabled: false,
            ring_freq_hz: 90.0,
            ring_mix: 0.7,

            dist_enabled: false,
            bit_depth: 12.0,
            downsample: 1.0,
            drive: 1.5,
            dist_mix: 0.5,

            space_enabled: false,
            delay_ms: 180.0,
            delay_feedback: 0.25,
            delay_mix: 0.0,
            reverb_size: 0.55,
            reverb_damping: 0.45,
            reverb_mix: 0.0,
        }
    }
}

/// Lock-free audio telemetry written by the DSP thread and polled by the UI.
#[derive(Debug)]
pub struct AudioTelemetry {
    pub input_peak: AtomicF32,
    pub input_rms: AtomicF32,
    pub output_peak: AtomicF32,
    pub output_rms: AtomicF32,
    pub gate_gain: AtomicF32,
    pub limiter_gr_db: AtomicF32,
    pub latency_ms: AtomicF32,
    pub stretch_active: AtomicBool,
    pub sample_rate: AtomicU32,
    pub buffer_frames: AtomicU32,
    pub xruns: AtomicU64,
    pub running: AtomicBool,
}

impl Default for AudioTelemetry {
    fn default() -> Self {
        Self {
            input_peak: AtomicF32::new(0.0),
            input_rms: AtomicF32::new(0.0),
            output_peak: AtomicF32::new(0.0),
            output_rms: AtomicF32::new(0.0),
            gate_gain: AtomicF32::new(0.0),
            limiter_gr_db: AtomicF32::new(0.0),
            latency_ms: AtomicF32::new(0.0),
            stretch_active: AtomicBool::new(false),
            sample_rate: AtomicU32::new(48000),
            buffer_frames: AtomicU32::new(256),
            xruns: AtomicU64::new(0),
            running: AtomicBool::new(false),
        }
    }
}

impl AudioTelemetry {
    pub fn snapshot(&self) -> TelemetrySnapshot {
        TelemetrySnapshot {
            input_peak: self.input_peak.load(),
            input_rms: self.input_rms.load(),
            output_peak: self.output_peak.load(),
            output_rms: self.output_rms.load(),
            gate_gain: self.gate_gain.load(),
            limiter_gr_db: self.limiter_gr_db.load(),
            latency_ms: self.latency_ms.load(),
            stretch_active: self.stretch_active.load(Ordering::Relaxed),
            sample_rate: self.sample_rate.load(Ordering::Relaxed),
            buffer_frames: self.buffer_frames.load(Ordering::Relaxed),
            xruns: self.xruns.load(Ordering::Relaxed),
            running: self.running.load(Ordering::Relaxed),
        }
    }

    pub fn reset_meters(&self) {
        self.input_peak.store(0.0);
        self.input_rms.store(0.0);
        self.output_peak.store(0.0);
        self.output_rms.store(0.0);
        self.gate_gain.store(0.0);
        self.limiter_gr_db.store(0.0);
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TelemetrySnapshot {
    pub input_peak: f32,
    pub input_rms: f32,
    pub output_peak: f32,
    pub output_rms: f32,
    pub gate_gain: f32,
    pub limiter_gr_db: f32,
    pub latency_ms: f32,
    pub stretch_active: bool,
    pub sample_rate: u32,
    pub buffer_frames: u32,
    pub xruns: u64,
    pub running: bool,
}

#[inline]
pub fn db_to_lin(db: f32) -> f32 {
    10.0_f32.powf(db * 0.05)
}

#[inline]
pub fn lin_to_db(lin: f32) -> f32 {
    20.0 * lin.max(1e-6).log10()
}

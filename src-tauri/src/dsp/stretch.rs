use std::ffi::c_void;

#[repr(C)]
struct SignalsmithStretchHandle(c_void);

extern "C" {
    fn ss_create() -> *mut SignalsmithStretchHandle;
    fn ss_destroy(h: *mut SignalsmithStretchHandle);
    fn ss_configure(
        h: *mut SignalsmithStretchHandle,
        channels: i32,
        block_samples: i32,
        interval_samples: i32,
        split_computation: i32,
    );
    fn ss_preset_default(h: *mut SignalsmithStretchHandle, channels: i32, sample_rate: f32);
    fn ss_reset(h: *mut SignalsmithStretchHandle);
    fn ss_set_transpose_semitones(
        h: *mut SignalsmithStretchHandle,
        semitones: f32,
        tonality_limit: f32,
    );
    fn ss_set_formant_semitones(
        h: *mut SignalsmithStretchHandle,
        semitones: f32,
        compensate_pitch: i32,
    );
    fn ss_set_formant_base(h: *mut SignalsmithStretchHandle, normalized_freq: f32);
    fn ss_input_latency(h: *const SignalsmithStretchHandle) -> i32;
    fn ss_output_latency(h: *const SignalsmithStretchHandle) -> i32;
    fn ss_process_mono(
        h: *mut SignalsmithStretchHandle,
        input: *const f32,
        input_len: i32,
        output: *mut f32,
        output_len: i32,
    );
}

/// Safe owned wrapper around a single-channel SignalsmithStretch instance.
///
/// Thread-safety: `SignalsmithStretch` is internally mutable per instance, so this
/// type implements `Send` (can move to the dedicated DSP thread) but NOT `Sync`.
pub struct PitchFormantShifter {
    handle: *mut SignalsmithStretchHandle,
    sample_rate: f32,
    quality: u32,
    last_pitch: f32,
    last_formant: f32,
    last_compensate: bool,
    latency: usize,
}

unsafe impl Send for PitchFormantShifter {}

impl PitchFormantShifter {
    pub fn new(sample_rate: f32, quality: u32) -> Self {
        let handle = unsafe { ss_create() };
        assert!(!handle.is_null(), "Failed to allocate SignalsmithStretch");
        let mut s = Self {
            handle,
            sample_rate,
            quality,
            last_pitch: f32::NAN,
            last_formant: f32::NAN,
            last_compensate: false,
            latency: 0,
        };
        s.apply_config(sample_rate, quality);
        s.set_params(0.0, 0.0, true);
        s
    }

    fn apply_config(&mut self, sample_rate: f32, quality: u32) {
        self.sample_rate = sample_rate;
        self.quality = quality;
        unsafe {
            if quality == 0 {
                // Low-latency voice mode (~45 ms window, ~12 ms hop)
                let block = ((sample_rate * 0.045) as i32).max(512);
                let interval = ((sample_rate * 0.012) as i32).max(128);
                ss_configure(self.handle, 1, block, interval, 0);
            } else {
                // High-quality mode (~120 ms window, ~30 ms hop)
                ss_preset_default(self.handle, 1, sample_rate);
            }
            // 0.0 enables automatic fundamental pitch tracking for formant preservation
            ss_set_formant_base(self.handle, 0.0);
            let in_lat = ss_input_latency(self.handle).max(0) as usize;
            let out_lat = ss_output_latency(self.handle).max(0) as usize;
            self.latency = in_lat + out_lat;
        }
        // Force parameters to be re-pushed after reconfigure
        self.last_pitch = f32::NAN;
        self.last_formant = f32::NAN;
    }

    pub fn reconfigure(&mut self, sample_rate: f32, quality: u32) {
        if (self.sample_rate - sample_rate).abs() > 1.0 || self.quality != quality {
            let p = if self.last_pitch.is_finite() {
                self.last_pitch
            } else {
                0.0
            };
            let f = if self.last_formant.is_finite() {
                self.last_formant
            } else {
                0.0
            };
            let c = self.last_compensate;
            self.apply_config(sample_rate, quality);
            self.set_params(p, f, c);
        }
    }

    pub fn quality(&self) -> u32 {
        self.quality
    }

    pub fn set_params(&mut self, pitch_st: f32, formant_st: f32, compensate: bool) {
        let p = pitch_st.clamp(-24.0, 24.0);
        let f = formant_st.clamp(-24.0, 24.0);

        if (p - self.last_pitch).abs() > 1e-4 {
            unsafe {
                // Mild tonality limit keeps sibilants/consonants crisp on voice
                ss_set_transpose_semitones(self.handle, p, 0.16);
            }
            self.last_pitch = p;
        }

        if (f - self.last_formant).abs() > 1e-4 || compensate != self.last_compensate {
            unsafe {
                ss_set_formant_semitones(self.handle, f, if compensate { 1 } else { 0 });
            }
            self.last_formant = f;
            self.last_compensate = compensate;
        }
    }

    pub fn reset(&mut self) {
        unsafe {
            ss_reset(self.handle);
        }
    }

    pub fn latency_samples(&self) -> usize {
        self.latency
    }

    /// Processes mono audio from `input` into a SEPARATE `output` buffer (no aliasing).
    /// Zero heap allocations.
    #[inline]
    pub fn process(&mut self, input: &[f32], output: &mut [f32]) {
        debug_assert_eq!(input.len(), output.len());
        let len = input.len().min(output.len()) as i32;
        if len <= 0 {
            return;
        }
        unsafe {
            ss_process_mono(self.handle, input.as_ptr(), len, output.as_mut_ptr(), len);
        }
    }
}

impl Drop for PitchFormantShifter {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                ss_destroy(self.handle);
            }
            self.handle = std::ptr::null_mut();
        }
    }
}

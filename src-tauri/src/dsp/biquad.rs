use std::f32::consts::PI;

/// Transposed Direct Form II Biquad filter using RBJ Audio EQ Cookbook formulas.
#[derive(Clone, Copy)]
pub struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Default for Biquad {
    fn default() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
            z1: 0.0,
            z2: 0.0,
        }
    }
}

impl Biquad {
    pub fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }

    pub fn set_highpass(&mut self, sample_rate: f32, freq: f32, q: f32) {
        let f = freq.clamp(20.0, sample_rate * 0.45);
        let w0 = 2.0 * PI * f / sample_rate;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q.max(0.1));
        let a0 = 1.0 + alpha;
        let inv = 1.0 / a0;
        self.b0 = ((1.0 + cos_w0) * 0.5) * inv;
        self.b1 = -(1.0 + cos_w0) * inv;
        self.b2 = ((1.0 + cos_w0) * 0.5) * inv;
        self.a1 = (-2.0 * cos_w0) * inv;
        self.a2 = (1.0 - alpha) * inv;
    }

    pub fn set_lowpass(&mut self, sample_rate: f32, freq: f32, q: f32) {
        let f = freq.clamp(20.0, sample_rate * 0.45);
        let w0 = 2.0 * PI * f / sample_rate;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q.max(0.1));
        let a0 = 1.0 + alpha;
        let inv = 1.0 / a0;
        self.b0 = ((1.0 - cos_w0) * 0.5) * inv;
        self.b1 = (1.0 - cos_w0) * inv;
        self.b2 = ((1.0 - cos_w0) * 0.5) * inv;
        self.a1 = (-2.0 * cos_w0) * inv;
        self.a2 = (1.0 - alpha) * inv;
    }

    pub fn set_low_shelf(&mut self, sample_rate: f32, freq: f32, db_gain: f32) {
        let f = freq.clamp(20.0, sample_rate * 0.45);
        let a = 10.0_f32.powf(db_gain / 40.0);
        let w0 = 2.0 * PI * f / sample_rate;
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 * 0.5 * 2.0_f32.sqrt();
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;
        let a0 = (a + 1.0) + (a - 1.0) * cos_w0 + two_sqrt_a_alpha;
        let inv = 1.0 / a0;
        self.b0 = a * ((a + 1.0) - (a - 1.0) * cos_w0 + two_sqrt_a_alpha) * inv;
        self.b1 = 2.0 * a * ((a - 1.0) - (a + 1.0) * cos_w0) * inv;
        self.b2 = a * ((a + 1.0) - (a - 1.0) * cos_w0 - two_sqrt_a_alpha) * inv;
        self.a1 = -2.0 * ((a - 1.0) + (a + 1.0) * cos_w0) * inv;
        self.a2 = ((a + 1.0) + (a - 1.0) * cos_w0 - two_sqrt_a_alpha) * inv;
    }

    pub fn set_high_shelf(&mut self, sample_rate: f32, freq: f32, db_gain: f32) {
        let f = freq.clamp(20.0, sample_rate * 0.45);
        let a = 10.0_f32.powf(db_gain / 40.0);
        let w0 = 2.0 * PI * f / sample_rate;
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 * 0.5 * 2.0_f32.sqrt();
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;
        let a0 = (a + 1.0) - (a - 1.0) * cos_w0 + two_sqrt_a_alpha;
        let inv = 1.0 / a0;
        self.b0 = a * ((a + 1.0) + (a - 1.0) * cos_w0 + two_sqrt_a_alpha) * inv;
        self.b1 = -2.0 * a * ((a - 1.0) + (a + 1.0) * cos_w0) * inv;
        self.b2 = a * ((a + 1.0) + (a - 1.0) * cos_w0 - two_sqrt_a_alpha) * inv;
        self.a1 = 2.0 * ((a - 1.0) - (a + 1.0) * cos_w0) * inv;
        self.a2 = ((a + 1.0) - (a - 1.0) * cos_w0 - two_sqrt_a_alpha) * inv;
    }

    pub fn set_peaking(&mut self, sample_rate: f32, freq: f32, q: f32, db_gain: f32) {
        let f = freq.clamp(20.0, sample_rate * 0.45);
        let a = 10.0_f32.powf(db_gain / 40.0);
        let w0 = 2.0 * PI * f / sample_rate;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q.max(0.1));
        let a0 = 1.0 + alpha / a;
        let inv = 1.0 / a0;
        self.b0 = (1.0 + alpha * a) * inv;
        self.b1 = (-2.0 * cos_w0) * inv;
        self.b2 = (1.0 - alpha * a) * inv;
        self.a1 = (-2.0 * cos_w0) * inv;
        self.a2 = (1.0 - alpha / a) * inv;
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        let z1 = self.b1 * x - self.a1 * y + self.z2;
        let z2 = self.b2 * x - self.a2 * y;
        self.z1 = if z1.abs() < 1e-18 { 0.0 } else { z1 };
        self.z2 = if z2.abs() < 1e-18 { 0.0 } else { z2 };
        y
    }
}

/// Filter & 3-band EQ chain: HPF -> LPF -> Low Shelf -> Mid Peak -> High Shelf.
/// Recomputes coefficients only when parameters change.
pub struct FilterEqSection {
    sample_rate: f32,
    hpf: Biquad,
    lpf: Biquad,
    low: Biquad,
    mid: Biquad,
    high: Biquad,
    last_hpf: f32,
    last_lpf: f32,
    last_low: f32,
    last_mid: f32,
    last_high: f32,
}

impl FilterEqSection {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8000.0);
        let mut s = Self {
            sample_rate: sr,
            hpf: Biquad::default(),
            lpf: Biquad::default(),
            low: Biquad::default(),
            mid: Biquad::default(),
            high: Biquad::default(),
            last_hpf: f32::NAN,
            last_lpf: f32::NAN,
            last_low: f32::NAN,
            last_mid: f32::NAN,
            last_high: f32::NAN,
        };
        s.update_coeffs(80.0, 16000.0, 0.0, 0.0, 0.0);
        s
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(8000.0);
        self.last_hpf = f32::NAN;
        self.last_lpf = f32::NAN;
        self.last_low = f32::NAN;
        self.last_mid = f32::NAN;
        self.last_high = f32::NAN;
        self.hpf.reset();
        self.lpf.reset();
        self.low.reset();
        self.mid.reset();
        self.high.reset();
    }

    #[inline]
    fn update_coeffs(&mut self, hpf_hz: f32, lpf_hz: f32, low_db: f32, mid_db: f32, high_db: f32) {
        const Q: f32 = std::f32::consts::FRAC_1_SQRT_2;
        if (hpf_hz - self.last_hpf).abs() > 0.1 || self.last_hpf.is_nan() {
            self.hpf.set_highpass(self.sample_rate, hpf_hz, Q);
            self.last_hpf = hpf_hz;
        }
        if (lpf_hz - self.last_lpf).abs() > 0.5 || self.last_lpf.is_nan() {
            self.lpf.set_lowpass(self.sample_rate, lpf_hz, Q);
            self.last_lpf = lpf_hz;
        }
        if (low_db - self.last_low).abs() > 0.01 || self.last_low.is_nan() {
            self.low.set_low_shelf(self.sample_rate, 160.0, low_db);
            self.last_low = low_db;
        }
        if (mid_db - self.last_mid).abs() > 0.01 || self.last_mid.is_nan() {
            self.mid.set_peaking(self.sample_rate, 1200.0, 1.0, mid_db);
            self.last_mid = mid_db;
        }
        if (high_db - self.last_high).abs() > 0.01 || self.last_high.is_nan() {
            self.high.set_high_shelf(self.sample_rate, 5500.0, high_db);
            self.last_high = high_db;
        }
    }

    #[inline]
    pub fn process_block(
        &mut self,
        buffer: &mut [f32],
        enabled: bool,
        hpf_hz: f32,
        lpf_hz: f32,
        low_db: f32,
        mid_db: f32,
        high_db: f32,
    ) {
        if !enabled {
            return;
        }
        self.update_coeffs(hpf_hz, lpf_hz, low_db, mid_db, high_db);
        let use_hpf = hpf_hz > 21.0;
        let use_lpf = lpf_hz < (self.sample_rate * 0.44).min(19800.0);
        let use_low = low_db.abs() > 0.05;
        let use_mid = mid_db.abs() > 0.05;
        let use_high = high_db.abs() > 0.05;

        for s in buffer.iter_mut() {
            let mut x = *s;
            if use_hpf {
                x = self.hpf.process(x);
            }
            if use_lpf {
                x = self.lpf.process(x);
            }
            if use_low {
                x = self.low.process(x);
            }
            if use_mid {
                x = self.mid.process(x);
            }
            if use_high {
                x = self.high.process(x);
            }
            *s = x;
        }
    }
}

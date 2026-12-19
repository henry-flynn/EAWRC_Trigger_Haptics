/// Maps normalized intensity `x` (`0.0..=1.0`) through a power-law gamma curve.
pub fn apply_gamma(x: f32, gamma: f32) -> f32 {
    let clamped = x.clamp(0.0, 1.0);
    if clamped == 0.0 {
        return 0.0;
    }
    let g = if gamma.is_finite() && gamma > 0.0 {
        gamma
    } else {
        1.0
    };
    clamped.powf(g).clamp(0.0, 1.0)
}

/// First-order asymmetric attack/release envelope follower.
#[derive(Debug, Clone)]
pub struct AsymmetricSmoother {
    pub attack_ms: f32,
    pub release_ms: f32,
    pub value: f32,
}

impl AsymmetricSmoother {
    pub fn new(attack_ms: f32, release_ms: f32) -> Self {
        Self {
            attack_ms,
            release_ms,
            value: 0.0,
        }
    }

    pub fn set_times(&mut self, attack_ms: f32, release_ms: f32) {
        self.attack_ms = attack_ms;
        self.release_ms = release_ms;
    }

    pub fn update(&mut self, target: f32, dt_ms: f32) -> f32 {
        let target = target.clamp(0.0, 1.0);
        let tau = if target >= self.value {
            self.attack_ms
        } else {
            self.release_ms
        };

        if !dt_ms.is_finite() || dt_ms <= 0.0 {
            return self.value;
        }

        if !tau.is_finite() || tau <= 0.0 {
            self.value = target;
        } else {
            let alpha = 1.0 - (-dt_ms / tau).exp();
            self.value += (target - self.value) * alpha;
        }

        self.value = self.value.clamp(0.0, 1.0);
        if target == 0.0 && self.value < 0.005 {
            self.value = 0.0;
        }
        self.value
    }

    pub fn reset(&mut self) {
        self.value = 0.0;
    }
}

/// Crisp trapezoidal pulse oscillator in `0.0..=1.0` (8% rise, 42% high, 8% fall, 42% low).
#[derive(Debug, Clone, Default)]
pub struct TrapezoidOscillator {
    pub phase: f32,
}

impl TrapezoidOscillator {
    pub fn new() -> Self {
        Self { phase: 0.0 }
    }

    pub fn step(&mut self, freq_hz: f32, dt_s: f32) -> f32 {
        if freq_hz.is_finite() && freq_hz > 0.0 && dt_s.is_finite() && dt_s > 0.0 {
            self.phase = (self.phase + freq_hz * dt_s).rem_euclid(1.0);
        }

        let p = self.phase;
        if p < 0.08 {
            (p / 0.08).clamp(0.0, 1.0)
        } else if p < 0.50 {
            1.0
        } else if p < 0.58 {
            (1.0 - (p - 0.50) / 0.08).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    pub fn reset(&mut self) {
        self.phase = 0.0;
    }
}

/// Short decaying pulse used for gear upshift thumps.
#[derive(Debug, Clone, Default)]
pub struct ShiftPulse {
    remaining_ms: f32,
    duration_ms: f32,
}

impl ShiftPulse {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn trigger(&mut self, duration_ms: f32) {
        let d = duration_ms.max(0.0);
        self.duration_ms = d;
        self.remaining_ms = d;
    }

    pub fn step(&mut self, dt_ms: f32) -> f32 {
        if self.remaining_ms <= 0.0 || self.duration_ms <= 0.0 {
            return 0.0;
        }
        let env = (self.remaining_ms / self.duration_ms).clamp(0.0, 1.0);
        if dt_ms.is_finite() && dt_ms > 0.0 {
            self.remaining_ms = (self.remaining_ms - dt_ms).max(0.0);
        }
        env
    }

    pub fn reset(&mut self) {
        self.remaining_ms = 0.0;
    }
}

/// Punchy front-loaded transient pulse for collisions, wall scrapes, and hard landings.
#[derive(Debug, Clone, Default)]
pub struct ImpactPulse {
    remaining_ms: f32,
    duration_ms: f32,
    peak: f32,
}

impl ImpactPulse {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn current(&self) -> f32 {
        if self.remaining_ms <= 0.0 || self.duration_ms <= 0.0 {
            return 0.0;
        }
        // Pure full-power square kick + instant cliff cutoff at expiration:
        // maximizes ERM rotor peak momentum while letting mechanical inertia supply crisp decay.
        self.peak.clamp(0.0, 1.0)
    }

    pub fn trigger(&mut self, strength: f32, duration_ms: f32) {
        let s = strength.clamp(0.0, 1.0);
        let d = duration_ms.max(10.0);
        let cur = self.current();
        if s > cur || (s >= cur - 1e-4 && d > self.remaining_ms) {
            self.peak = s;
            self.duration_ms = d;
            self.remaining_ms = d;
        }
    }

    pub fn step(&mut self, dt_ms: f32) -> f32 {
        let val = self.current();
        if val > 0.0 && dt_ms.is_finite() && dt_ms > 0.0 {
            self.remaining_ms = (self.remaining_ms - dt_ms).max(0.0);
        }
        val
    }

    pub fn reset(&mut self) {
        self.remaining_ms = 0.0;
        self.duration_ms = 0.0;
        self.peak = 0.0;
    }
}

/// Speed-coupled dual-layer surface texture synthesizer with deterministic pebble amplitude jitter.
/// Morphs between smooth dual-cosine micro-texture (`sharpness = 0.0`) and crisp irregular pebble
/// pulses (`sharpness = 1.0`).
#[derive(Debug, Clone)]
pub struct RoadTextureSynth {
    phase1: f32,
    phase2: f32,
    rng_state: u32,
    pebble1_amp: f32,
    pebble2_amp: f32,
}

impl Default for RoadTextureSynth {
    fn default() -> Self {
        Self::new()
    }
}

impl RoadTextureSynth {
    const SEED: u32 = 0x9E37_79B9;

    pub fn new() -> Self {
        Self {
            phase1: 0.0,
            phase2: 0.0,
            rng_state: Self::SEED,
            pebble1_amp: 0.8,
            pebble2_amp: 0.65,
        }
    }

    pub fn reset(&mut self) {
        self.phase1 = 0.0;
        self.phase2 = 0.0;
        self.rng_state = Self::SEED;
        self.pebble1_amp = 0.8;
        self.pebble2_amp = 0.65;
    }

    fn next_unit(&mut self) -> f32 {
        let mut x = self.rng_state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng_state = if x == 0 { Self::SEED } else { x };
        (self.rng_state as f32) / (u32::MAX as f32)
    }

    fn crisp_pulse(phase: f32, width: f32, amp: f32) -> f32 {
        if phase < width && width > 0.0 {
            let u = phase / width;
            let env = if u < 0.20 {
                u / 0.20
            } else {
                1.0 - (u - 0.20) / 0.80
            };
            (env * amp).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    pub fn step(
        &mut self,
        speed_mps: f32,
        spacing_m: f32,
        min_hz: f32,
        max_hz: f32,
        sharpness: f32,
        dt_s: f32,
    ) -> f32 {
        let min_f = min_hz.max(1.0);
        let max_f = max_hz.max(min_f);
        let freq1 = (speed_mps.max(0.0) / spacing_m.max(0.05)).clamp(min_f, max_f);
        let freq2 = (freq1 * 1.618_034).min(75.0);

        if dt_s.is_finite() && dt_s > 0.0 {
            self.phase1 += freq1 * dt_s;
            if self.phase1 >= 1.0 {
                self.phase1 = self.phase1.rem_euclid(1.0);
                self.pebble1_amp = 0.35 + 0.65 * self.next_unit();
            }

            self.phase2 += freq2 * dt_s;
            if self.phase2 >= 1.0 {
                self.phase2 = self.phase2.rem_euclid(1.0);
                self.pebble2_amp = 0.35 + 0.60 * self.next_unit();
            }
        }

        let s1 = 0.5 - 0.5 * (self.phase1 * std::f32::consts::TAU).cos();
        let s2 = 0.5 - 0.5 * (self.phase2 * std::f32::consts::TAU).cos();
        let smooth_grain = 0.68 * s1 + 0.32 * s2;

        let p2_amp = if self.pebble2_amp > 0.55 {
            self.pebble2_amp * 0.60
        } else {
            0.0
        };
        let crisp_grain = Self::crisp_pulse(self.phase1, 0.36, self.pebble1_amp)
            .max(Self::crisp_pulse(self.phase2, 0.28, p2_amp))
            .clamp(0.0, 1.0);

        let sharp = sharpness.clamp(0.0, 1.0);
        (smooth_grain * (1.0 - sharp) + crisp_grain * sharp).clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gamma_behaves_correctly() {
        assert_eq!(apply_gamma(0.0, 0.8), 0.0);
        assert_eq!(apply_gamma(1.0, 0.8), 1.0);
        assert!(apply_gamma(0.5, 0.5) > 0.5);
        assert!(apply_gamma(0.5, 2.0) < 0.5);
    }

    #[test]
    fn smoother_attack_is_faster_than_release() {
        let mut s = AsymmetricSmoother::new(10.0, 80.0);
        let after_attack = s.update(1.0, 10.0);
        assert!(after_attack > 0.55 && after_attack < 0.70);

        s.value = 1.0;
        let after_release = s.update(0.0, 10.0);
        assert!(after_release > 0.80);
    }

    #[test]
    fn oscillator_stays_bounded_and_completes_cycles() {
        let mut osc = TrapezoidOscillator::new();
        let mut seen_high = false;
        let mut seen_low = false;
        for _ in 0..20 {
            let v = osc.step(20.0, 0.005);
            assert!((0.0..=1.0).contains(&v));
            if v > 0.9 {
                seen_high = true;
            }
            if v < 0.1 {
                seen_low = true;
            }
        }
        assert!(seen_high && seen_low);
    }

    #[test]
    fn shift_pulse_decays_to_zero() {
        let mut pulse = ShiftPulse::new();
        pulse.trigger(40.0);
        let first = pulse.step(10.0);
        assert!((first - 1.0).abs() < 1e-5);
        let second = pulse.step(20.0);
        assert!(second < first && second > 0.0);
        let _ = pulse.step(20.0);
        assert_eq!(pulse.step(5.0), 0.0);
    }

    #[test]
    fn impact_pulse_retains_stronger_hit_and_decays() {
        let mut pulse = ImpactPulse::new();
        pulse.trigger(0.45, 100.0);
        let first = pulse.step(25.0);
        assert!((first - 0.45).abs() < 1e-4);

        // Weaker hit must not override active stronger pulse
        pulse.trigger(0.10, 100.0);
        assert!(pulse.current() > 0.25);

        // Stronger hit overrides immediately
        pulse.trigger(0.85, 100.0);
        assert!((pulse.current() - 0.85).abs() < 1e-4);

        let _ = pulse.step(120.0);
        assert_eq!(pulse.step(5.0), 0.0);
    }

    #[test]
    fn road_texture_synth_scales_with_speed_and_distinguishes_sharpness() {
        let count_crossings = |speed: f32, sharpness: f32| -> (usize, f32, f32) {
            let mut synth = RoadTextureSynth::new();
            let mut crossings = 0usize;
            let mut prev = 0.0f32;
            let mut sum = 0.0f32;
            let mut max_v = 0.0f32;
            let n = 200; // 1.0s at 200Hz
            for i in 0..n {
                let v = synth.step(speed, 0.85, 10.0, 45.0, sharpness, 0.005);
                assert!((0.0..=1.0).contains(&v));
                if i > 0 && ((prev < 0.35 && v >= 0.35) || (prev >= 0.35 && v < 0.35)) {
                    crossings += 1;
                }
                prev = v;
                sum += v;
                max_v = max_v.max(v);
            }
            (crossings, sum / n as f32, max_v)
        };

        let (slow_x, _, _) = count_crossings(10.0, 0.05);
        let (fast_x, _, _) = count_crossings(30.0, 0.05);
        assert!(
            fast_x > slow_x,
            "expected higher speed to yield more crossings: slow={slow_x}, fast={fast_x}"
        );

        let (_, smooth_mean, smooth_max) = count_crossings(22.0, 0.05);
        let (_, crisp_mean, crisp_max) = count_crossings(22.0, 0.90);
        let smooth_contrast = smooth_max - smooth_mean;
        let crisp_contrast = crisp_max - crisp_mean;
        assert!(
            crisp_contrast > smooth_contrast,
            "expected crisp pebble grain to have stronger peak-to-mean contrast: crisp={crisp_contrast} (mean={crisp_mean}, max={crisp_max}), smooth={smooth_contrast} (mean={smooth_mean}, max={smooth_max})"
        );
    }
}

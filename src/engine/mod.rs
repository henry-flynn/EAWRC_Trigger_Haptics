pub mod dsp;

use crate::config::{HapticsConfig, SurfacePreset};
use crate::engine::dsp::{
    apply_gamma, AsymmetricSmoother, ImpactPulse, RoadTextureSynth, ShiftPulse, TrapezoidOscillator,
};
use crate::telemetry::{CarTelemetry, SurfaceType};

const GRAVITY_MPS2: f32 = 9.80665;

/// Normalized motor intensity command (`0.0..=1.0` per motor).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct RumbleCommand {
    pub low: f32,
    pub high: f32,
    pub left_trigger: f32,
    pub right_trigger: f32,
}

impl RumbleCommand {
    pub const ZERO: Self = Self {
        low: 0.0,
        high: 0.0,
        left_trigger: 0.0,
        right_trigger: 0.0,
    };

    pub fn clamped(self) -> Self {
        Self {
            low: self.low.clamp(0.0, 1.0),
            high: self.high.clamp(0.0, 1.0),
            left_trigger: self.left_trigger.clamp(0.0, 1.0),
            right_trigger: self.right_trigger.clamp(0.0, 1.0),
        }
    }
}

/// Metadata emitted when a new or stronger collision/hard-landing impact triggers.
#[derive(Debug, Clone, Copy)]
pub struct ImpactEvent {
    pub shock_g: f32,
    pub speed_drop_g: f32,
    pub strength: f32,
    pub speed_mps: f32,
    pub surface: SurfaceType,
}

/// Diagnostic snapshot produced on every fixed-step engine tick.
#[derive(Debug, Clone)]
pub struct EngineSnapshot {
    pub frame: CarTelemetry,
    pub brake_slip: f32,
    pub drive_slip: f32,
    pub active_surface: SurfaceType,
    pub watchdog_active: bool,
    pub gated: bool,
    pub output: RumbleCommand,
    pub impact_event: Option<ImpactEvent>,
}

/// Game-agnostic fixed-step haptic physical engine.
pub struct HapticEngine {
    config: HapticsConfig,
    last_frame: Option<CarTelemetry>,
    prev_gear: Option<i8>,
    prev_g: Option<[f32; 3]>,
    prev_timestamp_ms: Option<u64>,
    prev_speed_mps: f32,
    susp_baseline: f32,
    susp_avg_baseline: f32,
    airborne_ms: f32,
    landing_armed: bool,
    rebound_suppress_ms: f32,
    impact_cooldown_ms: f32,
    water_drag_ms: f32,
    water_drag_smoother: AsymmetricSmoother,
    wall_scrape_env: f32,
    wall_chatter_energy: f32,
    wall_scrape_osc: TrapezoidOscillator,
    ms_since_last_frame: f32,
    lt_osc: TrapezoidOscillator,
    rt_osc: TrapezoidOscillator,
    rev_osc: TrapezoidOscillator,
    road_synth: RoadTextureSynth,
    water_osc: TrapezoidOscillator,
    shift_pulse: ShiftPulse,
    impact_pulse: ImpactPulse,
    impact_trigger_pulse: ImpactPulse,
    pending_impact_event: Option<ImpactEvent>,
    low_smoother: AsymmetricSmoother,
    high_smoother: AsymmetricSmoother,
    road_roughness_smoother: AsymmetricSmoother,
    road_seam_smoother: AsymmetricSmoother,
    slip_low_smoother: AsymmetricSmoother,
    slip_high_smoother: AsymmetricSmoother,
    roadside_obstacle_low_smoother: AsymmetricSmoother,
    roadside_obstacle_high_smoother: AsymmetricSmoother,
    lt_smoother: AsymmetricSmoother,
    rt_smoother: AsymmetricSmoother,
}

impl HapticEngine {
    pub fn new(config: HapticsConfig) -> Self {
        let default_preset = &config.presets.gravel;
        let attack = default_preset.attack_ms;
        let release = default_preset.release_ms;
        Self {
            config,
            last_frame: None,
            prev_gear: None,
            prev_g: None,
            prev_timestamp_ms: None,
            prev_speed_mps: 0.0,
            susp_baseline: 0.0,
            susp_avg_baseline: 0.0,
            airborne_ms: 0.0,
            landing_armed: false,
            rebound_suppress_ms: 0.0,
            impact_cooldown_ms: 0.0,
            water_drag_ms: 0.0,
            water_drag_smoother: AsymmetricSmoother::new(50.0, 160.0),
            wall_scrape_env: 0.0,
            wall_chatter_energy: 0.0,
            wall_scrape_osc: TrapezoidOscillator::new(),
            ms_since_last_frame: f32::INFINITY,
            lt_osc: TrapezoidOscillator::new(),
            rt_osc: TrapezoidOscillator::new(),
            rev_osc: TrapezoidOscillator::new(),
            road_synth: RoadTextureSynth::new(),
            water_osc: TrapezoidOscillator::new(),
            shift_pulse: ShiftPulse::new(),
            impact_pulse: ImpactPulse::new(),
            impact_trigger_pulse: ImpactPulse::new(),
            pending_impact_event: None,
            low_smoother: AsymmetricSmoother::new(attack, release),
            high_smoother: AsymmetricSmoother::new(attack, release),
            road_roughness_smoother: AsymmetricSmoother::new(25.0, 60.0),
            road_seam_smoother: AsymmetricSmoother::new(5.0, 18.0),
            slip_low_smoother: AsymmetricSmoother::new(55.0, 90.0),
            slip_high_smoother: AsymmetricSmoother::new(55.0, 90.0),
            roadside_obstacle_low_smoother: AsymmetricSmoother::new(20.0, 75.0),
            roadside_obstacle_high_smoother: AsymmetricSmoother::new(20.0, 75.0),
            lt_smoother: AsymmetricSmoother::new(attack, release),
            rt_smoother: AsymmetricSmoother::new(attack, release),
        }
    }

    /// Updates parameters in place (for live TOML hot-reload) without resetting phase/smoothers.
    pub fn update_config(&mut self, config: HapticsConfig) {
        self.config = config;
    }

    pub fn config(&self) -> &HapticsConfig {
        &self.config
    }

    /// Feeds the latest telemetry frame into the engine and resets the watchdog timer.
    pub fn ingest(&mut self, frame: CarTelemetry) {
        if frame.is_paused_or_in_menu {
            self.prev_g = None;
            self.prev_timestamp_ms = None;
            self.impact_pulse.reset();
            self.impact_trigger_pulse.reset();
            self.pending_impact_event = None;
            self.airborne_ms = 0.0;
            self.landing_armed = false;
            self.rebound_suppress_ms = 0.0;
            self.impact_cooldown_ms = 0.0;
            self.water_drag_ms = 0.0;
            self.water_drag_smoother.reset();
            self.wall_scrape_env = 0.0;
            self.wall_chatter_energy = 0.0;
        } else {
            if let Some(prev_gear) = self.prev_gear {
                if frame.gear > prev_gear && prev_gear >= 1 && frame.throttle > 0.3 {
                    self.shift_pulse.trigger(self.config.engine.shift_pulse_ms);
                }
            }

            let max_ws_now = frame
                .wheel_speed_mps
                .iter()
                .copied()
                .fold(0.0f32, f32::max);
            let is_reset_zero_frame = frame.speed_mps < 0.01
                && max_ws_now < 0.01
                && frame.g_lon.abs() < 0.01
                && frame.g_lat.abs() < 0.01
                && frame.g_vert.abs() < 0.01;

            if is_reset_zero_frame {
                self.prev_g = None;
                self.prev_timestamp_ms = None;
                self.prev_speed_mps = 0.0;
                self.airborne_ms = 0.0;
                self.landing_armed = false;
                self.rebound_suppress_ms = 0.0;
                self.impact_cooldown_ms = 0.0;
                self.wall_scrape_env = 0.0;
                self.wall_chatter_energy = 0.0;
            } else {
                if let (Some(pg), Some(prev_ts)) = (self.prev_g, self.prev_timestamp_ms) {
                    let dt_frame_ms = frame.timestamp_ms.saturating_sub(prev_ts);
                    if dt_frame_ms > 0
                        && dt_frame_ms <= 100
                        && (frame.speed_mps > 2.5 || self.prev_speed_mps > 2.5)
                    {
                        let d_lon = frame.g_lon - pg[0];
                        let d_lat = frame.g_lat - pg[1];
                        let d_vert = frame.g_vert - pg[2];

                        // Ignore positive forward launch accel spikes; catch braking/wall taps and vertical hits.
                        let horiz_shock = ((-d_lon).max(0.0).powi(2) + d_lat.powi(2)).sqrt();
                        let vert_shock = d_vert.abs() * 0.75;

                        // Fallback for rigid-body crashes (e.g. hitting a rock) where speed drops abruptly.
                        let impact_thresh = self.config.engine.impact_threshold_g.clamp(0.30, 1.50);
                        let dt_s = (dt_frame_ms as f32 / 1000.0).max(0.005);
                        let speed_drop_g = ((self.prev_speed_mps - frame.speed_mps) / dt_s / GRAVITY_MPS2).max(0.0);
                        let speed_shock = if speed_drop_g > 4.5 {
                            impact_thresh + 0.15 + ((speed_drop_g - 4.5) / 6.0).clamp(0.0, 1.0) * 0.85
                        } else {
                            0.0
                        };

                        let shock = horiz_shock.max(vert_shock).max(speed_shock);

                        if shock > impact_thresh
                            && (self.impact_cooldown_ms <= 0.0 || speed_drop_g > 5.5)
                        {
                            let norm = ((shock - impact_thresh) / 1.10).clamp(0.0, 1.0);
                            let is_crash_stop = speed_drop_g >= 10.0;
                            let (strength, duration_ms, trig_strength, trig_dur_ms) = if is_crash_stop {
                                let stop_sev = ((speed_drop_g - 10.0) / 30.0).clamp(0.0, 1.0);
                                let s = self.config.engine.impact_gain.max(0.0);
                                let d = 220.0 + 50.0 * stop_sev;
                                (s, d, (s * 0.80).clamp(0.0, 1.0), (d * 0.80).clamp(140.0, 215.0))
                            } else {
                                let s = (0.45 + 0.55 * norm.powf(0.75))
                                    * self.config.engine.impact_gain.max(0.0);
                                let d = 90.0 + 70.0 * norm;
                                let ts = if norm > 0.55 {
                                    (s * 0.35).clamp(0.0, 1.0)
                                } else {
                                    0.0
                                };
                                (s, d, ts, 80.0)
                            };
                            let (_, active_surface) = self
                                .config
                                .presets
                                .select(frame.surface_type, self.config.engine.default_surface);
                            if strength > self.impact_pulse.current() || is_crash_stop {
                                self.pending_impact_event = Some(ImpactEvent {
                                    shock_g: shock,
                                    speed_drop_g,
                                    strength: strength.clamp(0.0, 1.0),
                                    speed_mps: frame.speed_mps,
                                    surface: active_surface,
                                });
                            }
                            self.impact_pulse.trigger(strength, duration_ms);
                            if trig_strength > 0.0 {
                                self.impact_trigger_pulse
                                    .trigger(trig_strength, trig_dur_ms);
                            }
                        }
                    }

                    // Wall-scrape detection (controlled by `wall_scrape_gain`):
                    // catches external non-tire wall drag and sub-impact sidewall contact chatter.
                    let ground_now = ((frame.g_vert + 0.80) / 0.35).clamp(0.0, 1.0);
                    if dt_frame_ms >= 5
                        && dt_frame_ms <= 50
                        && ground_now >= 0.35
                        && self.impact_cooldown_ms <= 0.0
                        && self.rebound_suppress_ms <= 0.0
                        && (frame.speed_mps > 1.2 || self.prev_speed_mps > 1.2)
                    {
                        let dt_s = (dt_frame_ms as f32 / 1000.0).max(0.005);
                        let d_lon = frame.g_lon - pg[0];
                        let d_lat = frame.g_lat - pg[1];
                        let horiz_shock = ((-d_lon).max(0.0).powi(2) + d_lat.powi(2)).sqrt();

                        // 1. External non-tire drag (forward gears only; higher threshold under braking/handbrake)
                        if frame.gear >= 1 && self.prev_gear.unwrap_or(0) >= 1 {
                            let actual_g = (frame.speed_mps - self.prev_speed_mps) / dt_s / GRAVITY_MPS2;
                            let g_horiz_mag = (frame.g_lon.powi(2) + frame.g_lat.powi(2)).sqrt();
                            let ext_drag = (-actual_g) - g_horiz_mag;
                            let ext_thresh = if frame.brake < 0.05 && frame.handbrake < 0.10 {
                                0.45
                            } else {
                                1.55
                            };
                            if ext_drag > ext_thresh {
                                let e_norm = ((ext_drag - ext_thresh) / 1.50).clamp(0.0, 1.0);
                                self.wall_scrape_env = self.wall_scrape_env.max(0.40 + 0.60 * e_norm);
                            }
                        }

                        // 2. Repeated sidewall contact chatter bursts (sub-impact 0.36g+ horizontal jerks)
                        if horiz_shock > 0.36 {
                            self.wall_chatter_energy =
                                (self.wall_chatter_energy + (horiz_shock - 0.32)).min(2.0);
                            if self.wall_chatter_energy > 0.32 {
                                let c_norm = ((self.wall_chatter_energy - 0.32) / 0.70).clamp(0.0, 1.0);
                                self.wall_scrape_env = self.wall_scrape_env.max(0.32 + 0.58 * c_norm);
                            }
                        }
                    }
                }

                self.prev_g = Some([frame.g_lon, frame.g_lat, frame.g_vert]);
                self.prev_timestamp_ms = Some(frame.timestamp_ms);
                self.prev_speed_mps = frame.speed_mps;
            }
        }

        self.prev_gear = Some(frame.gear);
        self.last_frame = Some(frame);
        self.ms_since_last_frame = 0.0;
    }

    /// Advances the state machine by `dt_s` seconds and computes the smoothed motor command.
    pub fn tick(&mut self, dt_s: f32) -> EngineSnapshot {
        let dt_ms = (dt_s * 1000.0).max(0.0);
        if self.ms_since_last_frame.is_finite() {
            self.ms_since_last_frame += dt_ms;
        }

        let watchdog_active = self.last_frame.is_none()
            || self.ms_since_last_frame >= self.config.engine.watchdog_timeout_ms;

        if watchdog_active {
            self.impact_pulse.reset();
            self.impact_trigger_pulse.reset();
            self.pending_impact_event = None;
            self.susp_baseline = 0.0;
            self.susp_avg_baseline = 0.0;
            self.road_synth.reset();
            self.road_roughness_smoother.reset();
            self.road_seam_smoother.reset();
            self.airborne_ms = 0.0;
            self.landing_armed = false;
            self.rebound_suppress_ms = 0.0;
            self.impact_cooldown_ms = 0.0;
            self.water_drag_ms = 0.0;
            self.water_drag_smoother.reset();
            self.wall_scrape_env = 0.0;
            self.wall_chatter_energy = 0.0;
            let rel = self.config.engine.watchdog_release_ms;
            let output = self.decay_to_zero(dt_ms, rel);
            let frame = self.last_frame.clone().unwrap_or_default();
            let (_, active_surface) = self
                .config
                .presets
                .select(frame.surface_type, self.config.engine.default_surface);
            return EngineSnapshot {
                frame,
                brake_slip: 0.0,
                drive_slip: 0.0,
                active_surface,
                watchdog_active: true,
                gated: true,
                output,
                impact_event: None,
            };
        }

        let frame = self.last_frame.clone().unwrap();
        let (preset, active_surface) = self
            .config
            .presets
            .select(frame.surface_type, self.config.engine.default_surface);
        let preset = preset.clone();

        if frame.is_paused_or_in_menu {
            self.shift_pulse.reset();
            self.impact_pulse.reset();
            self.impact_trigger_pulse.reset();
            self.pending_impact_event = None;
            self.susp_baseline = 0.0;
            self.susp_avg_baseline = 0.0;
            self.road_synth.reset();
            self.road_roughness_smoother.reset();
            self.road_seam_smoother.reset();
            self.airborne_ms = 0.0;
            self.landing_armed = false;
            self.rebound_suppress_ms = 0.0;
            self.impact_cooldown_ms = 0.0;
            self.water_drag_ms = 0.0;
            self.water_drag_smoother.reset();
            self.wall_scrape_env = 0.0;
            self.wall_chatter_energy = 0.0;
            let output = self.decay_to_zero(dt_ms, preset.release_ms);
            return EngineSnapshot {
                frame,
                brake_slip: 0.0,
                drive_slip: 0.0,
                active_surface,
                watchdog_active: false,
                gated: true,
                output,
                impact_event: None,
            };
        }

        let master_gain = self.config.engine.master_gain.max(0.0);

        // Always mute in pause/menu; when stationary, stay silent only if idle (no wheelspin/pedal input).
        // Preserve any active ImpactPulse so a rock crash that stops the car dead still delivers its full jolt.
        let max_ws = frame
            .wheel_speed_mps
            .iter()
            .copied()
            .fold(0.0f32, f32::max);
        let is_truly_idle = frame.speed_mps < self.config.engine.min_speed_mps
            && max_ws < self.config.engine.min_speed_mps
            && frame.throttle <= preset.throttle_pedal_deadzone
            && frame.brake <= preset.brake_pedal_deadzone;

        if is_truly_idle {
            self.shift_pulse.reset();
            self.susp_baseline = 0.0;
            self.susp_avg_baseline = 0.0;
            self.road_synth.reset();
            self.road_roughness_smoother.reset();
            self.road_seam_smoother.reset();
            self.airborne_ms = 0.0;
            self.landing_armed = false;
            self.rebound_suppress_ms = 0.0;
            self.impact_cooldown_ms = 0.0;
            self.water_drag_ms = 0.0;
            self.water_drag_smoother.reset();
            self.wall_scrape_env = 0.0;
            self.wall_chatter_energy = 0.0;
            let decayed = self.decay_to_zero(dt_ms, preset.release_ms);
            let impact_val = self.impact_pulse.step(dt_ms);
            let impact_trig_val = self.impact_trigger_pulse.step(dt_ms);
            let output = RumbleCommand {
                low: decayed.low.max(impact_val * master_gain),
                high: decayed.high.max(impact_val * master_gain),
                left_trigger: decayed.left_trigger.max(impact_trig_val * master_gain),
                right_trigger: decayed.right_trigger.max(impact_trig_val * master_gain),
            }
            .clamped();
            return EngineSnapshot {
                frame,
                brake_slip: 0.0,
                drive_slip: 0.0,
                active_surface,
                watchdog_active: false,
                gated: impact_val <= 0.0 && impact_trig_val <= 0.0,
                output,
                impact_event: self.pending_impact_event.take(),
            };
        }

        let moving = frame.speed_mps >= self.config.engine.min_speed_mps
            || max_ws >= self.config.engine.min_speed_mps;

        let brake_slip = if moving {
            compute_brake_slip(&frame)
        } else {
            0.0
        };
        let drive_slip = if moving {
            compute_drive_slip(&frame)
        } else {
            0.0
        };

        // 1.0 when planted (g_vert >= -0.45g), smoothly fades to 0.0 in freefall (g_vert <= -0.80g).
        let ground_contact = ((frame.g_vert + 0.80) / 0.35).clamp(0.0, 1.0);

        if self.rebound_suppress_ms > 0.0 {
            self.rebound_suppress_ms = (self.rebound_suppress_ms - dt_ms).max(0.0);
        }
        if self.impact_cooldown_ms > 0.0 {
            self.impact_cooldown_ms = (self.impact_cooldown_ms - dt_ms).max(0.0);
        }

        let has_susp_pos = frame.susp_pos.iter().any(|&p| p.abs() > 1e-4);
        let max_susp_pos = frame
            .susp_pos
            .iter()
            .copied()
            .fold(f32::NEG_INFINITY, f32::max);
        let all_wheels_drooped = !has_susp_pos || max_susp_pos < -0.11;

        if moving && frame.speed_mps >= 8.0 && ground_contact < 0.20 && all_wheels_drooped {
            self.airborne_ms = (self.airborne_ms + dt_ms).min(3000.0);
            if self.airborne_ms >= 100.0 {
                self.landing_armed = true;
            }
        } else if self.landing_armed && (ground_contact >= 0.35 || frame.g_vert > 0.50) {
            let air_scale = ((self.airborne_ms - 100.0) / 400.0).clamp(0.0, 1.0);
            let g_scale = ((frame.g_vert - 0.50) / 2.50).clamp(0.0, 1.0);
            let severity = air_scale.max(g_scale);
            let landing_strength = self.config.engine.impact_gain.max(0.0);
            let landing_dur_ms = 175.0 + 55.0 * severity;
            if landing_strength > self.impact_pulse.current() {
                self.pending_impact_event = Some(ImpactEvent {
                    shock_g: frame.g_vert.abs().max(1.0),
                    speed_drop_g: 0.0,
                    strength: landing_strength.clamp(0.0, 1.0),
                    speed_mps: frame.speed_mps,
                    surface: active_surface,
                });
            }
            self.impact_pulse.trigger(landing_strength, landing_dur_ms);
            self.impact_trigger_pulse.trigger(
                (landing_strength * 0.55).clamp(0.0, 1.0),
                (landing_dur_ms * 0.70).clamp(110.0, 160.0),
            );
            self.low_smoother.reset();
            self.high_smoother.reset();
            self.road_seam_smoother.reset();
            self.slip_low_smoother.reset();
            self.slip_high_smoother.reset();
            self.roadside_obstacle_low_smoother.reset();
            self.roadside_obstacle_high_smoother.reset();
            self.wall_scrape_env = 0.0;
            self.wall_chatter_energy = 0.0;
            self.landing_armed = false;
            self.airborne_ms = 0.0;
            self.rebound_suppress_ms = landing_dur_ms + 110.0;
            self.impact_cooldown_ms = landing_dur_ms + 110.0;
        } else if ground_contact >= 0.65 {
            self.airborne_ms = 0.0;
        }

        // 0.0 for the first 160ms after landing, then ramps smoothly 0.0 -> 1.0 over the final 80ms.
        let road_gate = if self.rebound_suppress_ms > 80.0 {
            0.0
        } else if self.rebound_suppress_ms > 0.0 {
            1.0 - (self.rebound_suppress_ms / 80.0)
        } else {
            1.0
        };

        // Compute unmodulated envelopes BEFORE oscillator modulation so 16-24Hz pulses stay razor-crisp.
        let lt_base_target = if moving {
            compute_lt_base(&frame, brake_slip, &preset) * ground_contact * master_gain
        } else {
            0.0
        };
        let rt_slip_base_target = if moving {
            compute_rt_slip_base(&frame, drive_slip, &preset) * ground_contact * master_gain
        } else {
            0.0
        };

        self.lt_smoother
            .set_times(preset.attack_ms, preset.release_ms);
        self.rt_smoother
            .set_times(preset.attack_ms, preset.release_ms);

        let lt_env = self.lt_smoother.update(lt_base_target, dt_ms);
        let rt_slip_env = self.rt_smoother.update(rt_slip_base_target, dt_ms);

        let lt_out = if lt_env > 0.0 {
            let wave = self.lt_osc.step(preset.abs_freq_hz, dt_s);
            let depth = preset.abs_pulse_depth.clamp(0.0, 1.0);
            lt_env * ((1.0 - depth) + depth * wave)
        } else {
            0.0
        };

        let rt_slip_out = if rt_slip_env > 0.0 {
            let wave = self.rt_osc.step(preset.grit_freq_hz, dt_s);
            let depth = preset.grit_pulse_depth.clamp(0.0, 1.0);
            rt_slip_env * ((1.0 - depth) + depth * wave)
        } else {
            0.0
        };

        let (rt_rev_out, high_redline_companion) = compute_redline_feedback(
            &frame,
            &preset,
            &mut self.rev_osc,
            dt_s,
            self.config.engine.redline_rpm_ratio,
            self.config.engine.engine_rev_gain,
            master_gain,
        );

        let shift_env = self.shift_pulse.step(dt_ms);
        let impact_val = self.impact_pulse.step(dt_ms);
        let impact_trig_val = self.impact_trigger_pulse.step(dt_ms);
        let lt_out = lt_out.max(impact_trig_val * master_gain);
        let rt_out = (rt_slip_out.max(rt_rev_out) + shift_env * preset.shift_pulse_gain * master_gain)
            .max(impact_trig_val * master_gain);

        let grip_low_gain = self.config.engine.grip_low_gain.max(0.0);
        let grip_high_gain = self.config.engine.grip_high_gain.max(0.0);

        let susp_abs: [f32; 4] = frame.susp_vel.map(f32::abs);
        let susp_max = susp_abs.iter().copied().fold(0.0f32, f32::max);
        let susp_avg = susp_abs.iter().sum::<f32>() / 4.0;

        let base_alpha = 1.0 - (-dt_ms / 250.0).exp();
        let susp_transient = (susp_max - self.susp_baseline).max(0.0);
        self.susp_baseline += (susp_max - self.susp_baseline) * base_alpha;

        let avg_alpha = 1.0 - (-dt_ms / 60.0).exp();
        let susp_hf = (susp_avg - self.susp_avg_baseline).abs();
        self.susp_avg_baseline += (susp_avg - self.susp_avg_baseline) * avg_alpha;

        // Left Grip fires ONLY on extreme discrete macro-bumps/potholes (zero continuous low-freq mud).
        let road_moving = frame.speed_mps >= self.config.engine.min_speed_mps;
        let low_road_target = if road_moving {
            let bump_norm = ((susp_transient - preset.road_bump_threshold) / 0.32)
                .clamp(0.0, 1.0)
                .powf(0.95);
            (bump_norm
                * preset.road_bump_gain
                * road_gate
                * ground_contact
                * grip_low_gain
                * master_gain)
                .clamp(0.0, 1.0)
        } else {
            0.0
        };

        let (low_attack, low_release) = match active_surface {
            SurfaceType::Snow => (15.0, 40.0),
            _ => (8.0, 25.0),
        };
        self.low_smoother.set_times(low_attack, low_release);
        let smoothed_low_road = self.low_smoother.update(low_road_target, dt_ms);

        // Right Grip carries continuous speed-coupled high-frequency surface texture across the entire drive.
        // Smooth ONLY the macro engagement envelope (speed/airborne/landing ramp), NOT the grain oscillator.
        let speed_ramp = if road_moving {
            ((frame.speed_mps - self.config.engine.min_speed_mps) / 14.0)
                .clamp(0.0, 1.0)
                .powf(0.60)
        } else {
            0.0
        };
        let high_speed_lift = if road_moving {
            1.0 + 0.18 * ((frame.speed_mps - 18.0) / 32.0).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let raw_roughness = if road_moving {
            (susp_avg / 0.14).clamp(0.0, 1.25)
        } else {
            0.0
        };
        let smoothed_roughness = self.road_roughness_smoother.update(raw_roughness, dt_ms);
        let raw_seam = if road_moving {
            ((susp_hf - 0.025) / 0.16).clamp(0.0, 1.0) * preset.road_susp_gain
        } else {
            0.0
        };
        let smoothed_seam = self.road_seam_smoother.update(raw_seam, dt_ms);

        let road_env_target = if road_moving {
            (speed_ramp * road_gate * ground_contact).clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.high_smoother.set_times(12.0, 35.0);
        let road_env = self.high_smoother.update(road_env_target, dt_ms);

        let textured_high_road = if road_env > 0.0 {
            let grain = self.road_synth.step(
                frame.speed_mps,
                preset.road_grain_spacing_m,
                preset.road_grain_min_hz,
                preset.road_grain_max_hz,
                preset.road_grain_sharpness,
                dt_s,
            );
            let rough_scale = 0.72 + 0.45 * smoothed_roughness;
            let base_layer = preset.road_base_gain * high_speed_lift;
            let grain_layer = preset.road_grain_gain * rough_scale * grain;
            let seam_layer = smoothed_seam;
            ((base_layer + grain_layer + seam_layer).clamp(0.0, 1.0)
                * road_env
                * grip_high_gain
                * master_gain)
                .clamp(0.0, 1.0)
        } else {
            0.0
        };

        let (low_slip_target, high_slip_target) = compute_slip_grip_targets(
            &frame,
            active_surface,
            &preset,
            drive_slip,
            ground_contact,
            grip_low_gain,
            grip_high_gain,
            master_gain,
        );
        self.slip_low_smoother.set_times(55.0, 90.0);
        self.slip_high_smoother.set_times(55.0, 90.0);
        let smoothed_low_slip = self.slip_low_smoother.update(low_slip_target, dt_ms);
        let smoothed_high_slip = self.slip_high_smoother.update(high_slip_target, dt_ms);

        let low_base = (smoothed_low_road + smoothed_low_slip).clamp(0.0, 1.0);
        let high_road_and_slip = (smoothed_high_slip.max(textured_high_road)
            + 0.30 * smoothed_high_slip.min(textured_high_road))
        .clamp(0.0, 1.0);
        let high_base = (high_road_and_slip + high_redline_companion * master_gain).clamp(0.0, 1.0);

        // Sustained water/mud splash drag: high throttle, zero brake/handbrake, strong straight-ish decel.
        let in_water_drag = moving
            && frame.speed_mps >= 3.0
            && frame.throttle > 0.45
            && frame.brake < 0.05
            && frame.handbrake < 0.10
            && frame.g_lon < -0.45
            && frame.g_lat.abs() < 0.45
            && ground_contact > 0.5;
        if in_water_drag {
            self.water_drag_ms = (self.water_drag_ms + dt_ms).min(500.0);
        } else {
            self.water_drag_ms = 0.0;
        }
        let water_drag_target = if self.water_drag_ms >= 40.0 {
            ((-frame.g_lon - 0.40) / 0.75).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let water_drag_env = self.water_drag_smoother.update(water_drag_target, dt_ms);

        let water_low = water_drag_env * 0.72 * master_gain;
        let water_high = if water_drag_env > 0.0 {
            let w = self.water_osc.step(14.0, dt_s);
            water_drag_env * 0.44 * (0.72 + 0.28 * w) * master_gain
        } else {
            0.0
        };

        let roadside_obstacle_gain = self.config.engine.roadside_obstacle_gain.max(0.0);
        let (obs_low_target, obs_high_target) = compute_roadside_obstacle_targets(
            &frame,
            active_surface,
            roadside_obstacle_gain,
            grip_low_gain,
            grip_high_gain,
            master_gain,
        );
        self.roadside_obstacle_low_smoother.set_times(20.0, 75.0);
        self.roadside_obstacle_high_smoother.set_times(20.0, 75.0);
        let smoothed_obs_low = self
            .roadside_obstacle_low_smoother
            .update(obs_low_target, dt_ms);
        let smoothed_obs_high = self
            .roadside_obstacle_high_smoother
            .update(obs_high_target, dt_ms);

        // Decay wall-scrape state and synthesize restrained Left Grip (large-rotor) high-frequency scrape.
        if dt_s.is_finite() && dt_s > 0.0 {
            self.wall_chatter_energy *= (-dt_s / 0.18).exp();
            if self.wall_chatter_energy < 0.005 {
                self.wall_chatter_energy = 0.0;
            }
            self.wall_scrape_env *= (-dt_s / 0.10).exp();
            if self.wall_scrape_env < 0.005 {
                self.wall_scrape_env = 0.0;
            }
        }
        let wall_scrape_gain = self.config.engine.wall_scrape_gain.max(0.0);
        let scrape_low =
            if wall_scrape_gain > 0.0 && self.wall_scrape_env > 0.0 && ground_contact > 0.25 {
                let w = self.wall_scrape_osc.step(55.0, dt_s);
                let env = (self.wall_scrape_env * ground_contact).clamp(0.0, 1.0);
                (env.powf(0.65)
                    * (0.80 + 0.20 * w)
                    * 0.34
                    * wall_scrape_gain
                    * grip_low_gain
                    * master_gain)
                    .clamp(0.0, 1.0)
            } else {
                0.0
            };

        // Impact transients bypass road smoothers for instant collision response and full ERM spin-up.
        // Roadside obstacle overrun bypasses ground_contact and road_gate so single-side lifts read clearly.
        let low_out = low_base
            .max(smoothed_obs_low)
            .max(scrape_low)
            .max(water_low)
            .max(impact_val * master_gain);
        let high_out = high_base
            .max(smoothed_obs_high)
            .max(water_high)
            .max(impact_val * master_gain);

        let output = RumbleCommand {
            low: low_out,
            high: high_out,
            left_trigger: lt_out,
            right_trigger: rt_out,
        }
        .clamped();

        EngineSnapshot {
            frame,
            brake_slip,
            drive_slip,
            active_surface,
            watchdog_active: false,
            gated: false,
            output,
            impact_event: self.pending_impact_event.take(),
        }
    }

    fn decay_to_zero(&mut self, dt_ms: f32, release_ms: f32) -> RumbleCommand {
        self.low_smoother.set_times(0.0, release_ms);
        self.high_smoother.set_times(0.0, release_ms);
        self.slip_low_smoother.set_times(0.0, release_ms);
        self.slip_high_smoother.set_times(0.0, release_ms);
        self.roadside_obstacle_low_smoother.set_times(0.0, release_ms);
        self.roadside_obstacle_high_smoother.set_times(0.0, release_ms);
        self.lt_smoother.set_times(0.0, release_ms);
        self.rt_smoother.set_times(0.0, release_ms);

        let low = (self.low_smoother.update(0.0, dt_ms)
            + self.slip_low_smoother.update(0.0, dt_ms))
        .max(self.roadside_obstacle_low_smoother.update(0.0, dt_ms))
        .clamp(0.0, 1.0);
        let high = (self.high_smoother.update(0.0, dt_ms)
            + self.slip_high_smoother.update(0.0, dt_ms))
        .max(self.roadside_obstacle_high_smoother.update(0.0, dt_ms))
        .clamp(0.0, 1.0);

        RumbleCommand {
            low,
            high,
            left_trigger: self.lt_smoother.update(0.0, dt_ms),
            right_trigger: self.rt_smoother.update(0.0, dt_ms),
        }
        .clamped()
    }
}

fn normalize_slip(slip: f32, deadzone: f32, max_slip: f32) -> f32 {
    let span = (max_slip - deadzone).max(0.01);
    ((slip - deadzone) / span).clamp(0.0, 1.0)
}

fn compute_axle_brake_slips(frame: &CarTelemetry) -> (f32, f32, f32) {
    let speed = frame.speed_mps.max(2.0);
    let mut per_wheel = [0.0f32; 4];
    for i in 0..4 {
        per_wheel[i] = match frame.wheel_slip[i] {
            Some(s) => s.abs().clamp(0.0, 1.0),
            None => (1.0 - frame.wheel_speed_mps[i] / speed).clamp(0.0, 1.0),
        };
    }
    let front_max = per_wheel[0].max(per_wheel[1]);
    let rear_max = per_wheel[2].max(per_wheel[3]);
    let rear_avg = 0.5 * (per_wheel[2] + per_wheel[3]);
    (front_max, rear_max, rear_avg)
}

fn compute_brake_slip(frame: &CarTelemetry) -> f32 {
    let (front_max, rear_max, _) = compute_axle_brake_slips(frame);
    if frame.handbrake > 0.15 {
        front_max
    } else {
        front_max.max(rear_max * 0.85)
    }
}

fn compute_drive_slip(frame: &CarTelemetry) -> f32 {
    let speed = frame.speed_mps.max(0.0);
    let mut per_wheel = [0.0f32; 4];
    for i in 0..4 {
        per_wheel[i] = match frame.wheel_slip[i] {
            Some(s) => s.max(0.0).clamp(0.0, 1.0),
            None => {
                let ws = frame.wheel_speed_mps[i];
                ((ws - speed) / ws.max(3.0)).clamp(0.0, 1.0)
            }
        };
    }
    per_wheel.sort_by(|a, b| b.total_cmp(a));
    (0.65 * per_wheel[0] + 0.35 * per_wheel[1]).clamp(0.0, 1.0)
}

fn compute_lt_base(frame: &CarTelemetry, brake_slip: f32, preset: &SurfacePreset) -> f32 {
    if frame.brake <= preset.brake_pedal_deadzone {
        return 0.0;
    }
    let norm = normalize_slip(brake_slip, preset.brake_slip_deadzone, preset.brake_slip_max);
    let mut base = apply_gamma(norm, preset.brake_gamma) * frame.brake.clamp(0.0, 1.0).powf(0.6);
    if frame.abs_active {
        base = base.max(preset.abs_active_floor * frame.brake.clamp(0.0, 1.0));
    }
    (base * preset.lt_gain).clamp(0.0, 1.0)
}

fn compute_rt_slip_base(frame: &CarTelemetry, drive_slip: f32, preset: &SurfacePreset) -> f32 {
    if frame.throttle <= preset.throttle_pedal_deadzone {
        return 0.0;
    }
    let norm = normalize_slip(drive_slip, preset.drive_slip_deadzone, preset.drive_slip_max);
    let mut base = apply_gamma(norm, preset.drive_gamma) * frame.throttle.clamp(0.0, 1.0).powf(0.7);
    if frame.tc_active {
        base = base.max(0.25 * frame.throttle.clamp(0.0, 1.0));
    }
    (base * preset.rt_gain).clamp(0.0, 1.0)
}

fn compute_rpm_ratio(frame: &CarTelemetry) -> f32 {
    if frame.max_rpm > 500.0 {
        (frame.rpm / frame.max_rpm).clamp(0.0, 1.15)
    } else {
        0.0
    }
}

/// Forza Horizon-style redline-only RPM feedback:
/// crisp RT pulse above `redline_rpm_ratio` + subtle Right Grip `HighFreq` buzz above 92% RPM.
fn compute_redline_feedback(
    frame: &CarTelemetry,
    preset: &SurfacePreset,
    osc: &mut TrapezoidOscillator,
    dt_s: f32,
    redline_rpm_ratio: f32,
    engine_rev_gain: f32,
    master_gain: f32,
) -> (f32, f32) {
    if engine_rev_gain <= 0.0 || frame.throttle <= preset.throttle_pedal_deadzone {
        return (0.0, 0.0);
    }
    let rpm_ratio = compute_rpm_ratio(frame);
    let redline_start = redline_rpm_ratio.clamp(0.50, 0.98);
    if rpm_ratio < redline_start {
        return (0.0, 0.0);
    }

    let throttle = frame.throttle.clamp(0.0, 1.0);
    let span = (1.0 - redline_start).max(0.05);
    let norm = ((rpm_ratio - redline_start) / span).clamp(0.0, 1.0);

    let rt_base = (0.32 + 0.68 * apply_gamma(norm, 1.05)) * throttle.powf(0.6) * engine_rev_gain;
    let freq_hz = 22.0 + 8.0 * norm;
    let depth = if rpm_ratio >= 0.94 { 0.78 } else { 0.55 };
    let wave = osc.step(freq_hz, dt_s);
    let rt_rev_out = (rt_base * ((1.0 - depth) + depth * wave) * master_gain).clamp(0.0, 1.0);

    let high_companion = if rpm_ratio >= 0.92 {
        ((rpm_ratio - 0.92) / 0.08).clamp(0.0, 1.0) * 0.14 * throttle
    } else {
        0.0
    };

    (rt_rev_out, high_companion)
}

/// Decoupled smooth tire-slip and progressive handbrake drag synthesis (never chopped by `RoadTextureSynth`).
#[allow(clippy::too_many_arguments)]
fn compute_slip_grip_targets(
    frame: &CarTelemetry,
    surface: SurfaceType,
    preset: &SurfacePreset,
    drive_slip: f32,
    ground_contact: f32,
    grip_low_gain: f32,
    grip_high_gain: f32,
    master_gain: f32,
) -> (f32, f32) {
    if frame.speed_mps < 2.0 || ground_contact <= 0.0 {
        return (0.0, 0.0);
    }

    let speed_scale = ((frame.speed_mps - 2.0) / 10.0).clamp(0.0, 1.0);
    let (front_max, rear_max, rear_avg) = compute_axle_brake_slips(frame);

    // Cornering / drift tire scrub (Right Grip only — keeps Left Grip clean for bumps/water/handbrake).
    let (lat_onset, lat_span, lat_gamma, lat_gain) = match surface {
        SurfaceType::Asphalt => (0.42, 0.70, 1.25, 0.98),
        SurfaceType::Gravel | SurfaceType::Unknown => (0.52, 0.53, 1.30, 0.88),
        SurfaceType::Snow => (0.42, 0.53, 1.25, 0.75),
    };
    let lat_norm = ((frame.g_lat.abs() - lat_onset) / lat_span)
        .clamp(0.0, 1.0)
        .powf(lat_gamma);
    let yaw_deficit = if frame.brake <= preset.brake_pedal_deadzone
        && frame.handbrake <= 0.10
        && frame.g_lat.abs() > 0.35
        && frame.speed_mps >= 4.0
    {
        let avg_ws = frame.wheel_speed_mps.iter().sum::<f32>() / 4.0;
        (((1.0 - avg_ws / frame.speed_mps.max(2.0)) - 0.08) / 0.28).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let drift_norm = lat_norm
        .max(lat_norm * 0.65 + yaw_deficit * 0.45)
        .clamp(0.0, 1.0);
    let lat_scrub_high = drift_norm * lat_gain * speed_scale;

    let drift_low_gain = match surface {
        SurfaceType::Asphalt => 0.29,
        SurfaceType::Gravel | SurfaceType::Unknown => 0.25,
        SurfaceType::Snow => 0.19,
    };
    let drift_low = if frame.g_lat.abs() > 0.55 {
        ((yaw_deficit - 0.25) / 0.75).clamp(0.0, 1.0) * drift_low_gain * speed_scale
    } else {
        0.0
    };

    // Smooth progressive handbrake rear-lock drag (no artificial onset kick).
    let (hb_low_gain, hb_high_gain) = match surface {
        SurfaceType::Asphalt => (0.69, 0.98),
        SurfaceType::Gravel | SurfaceType::Unknown => (0.56, 0.85),
        SurfaceType::Snow => (0.44, 0.69),
    };
    let (hb_low, hb_high) = if frame.handbrake > 0.10 && frame.speed_mps >= 2.5 {
        let hb_engage = ((frame.handbrake - 0.10) / 0.90).clamp(0.0, 1.0).powf(0.5);
        let hb_lock = ((rear_avg - 0.12) / 0.88).clamp(0.0, 1.0);
        let hb_intensity = hb_lock * hb_engage * speed_scale;
        (hb_intensity * hb_low_gain, hb_intensity * hb_high_gain)
    } else {
        (0.0, 0.0)
    };

    // Foot-brake lockup body (ignores rear wheels while handbrake is pulled).
    let (brake_low, brake_high) = if frame.brake > preset.brake_pedal_deadzone && frame.speed_mps >= 3.0 {
        let foot_slip = if frame.handbrake > 0.15 {
            front_max
        } else {
            front_max.max(rear_max * 0.85)
        };
        let brake_lock = ((foot_slip - 0.28) / 0.55).clamp(0.0, 1.0) * speed_scale;
        (brake_lock * 0.35, brake_lock * 0.44)
    } else {
        (0.0, 0.0)
    };

    // Drive wheelspin is already rendered crisply on RT; keep grips quiet on normal acceleration
    // and add only light Right Grip body under extreme wheelspin (> 45% normalized).
    let (spin_low, spin_high) = if frame.throttle > preset.throttle_pedal_deadzone && frame.speed_mps >= 2.0 {
        let spin_norm = normalize_slip(drive_slip, preset.drive_slip_deadzone, preset.drive_slip_max);
        let heavy_spin = ((spin_norm - 0.45) / 0.55).clamp(0.0, 1.0);
        (0.0, heavy_spin * 0.10)
    } else {
        (0.0, 0.0)
    };

    let raw_low_slip = (hb_low.max(brake_low).max(drift_low) + spin_low).clamp(0.0, 0.85);
    let primary_high_slip = hb_high.max(lat_scrub_high) + 0.25 * hb_high.min(lat_scrub_high);
    let secondary_high_slip = brake_high.max(spin_high);
    let raw_high_slip = (primary_high_slip.max(secondary_high_slip)
        + 0.20 * primary_high_slip.min(secondary_high_slip))
    .clamp(0.0, 1.00);

    let low = (raw_low_slip * ground_contact * grip_low_gain * master_gain).clamp(0.0, 1.0);
    let high = (raw_high_slip * ground_contact * grip_high_gain * master_gain).clamp(0.0, 1.0);
    (low, high)
}

/// Unified roadside obstacle overrun category: detects tire stacks, high curbs, berms, ditches,
/// and snowbanks causing chassis diagonal twist (`warp`) or excess single-side lift (`excess_roll`).
fn compute_roadside_obstacle_targets(
    frame: &CarTelemetry,
    surface: SurfaceType,
    roadside_obstacle_gain: f32,
    grip_low_gain: f32,
    grip_high_gain: f32,
    master_gain: f32,
) -> (f32, f32) {
    let max_ws = frame
        .wheel_speed_mps
        .iter()
        .copied()
        .fold(0.0f32, f32::max);
    let eff_speed = frame.speed_mps.max(max_ws);
    if eff_speed < 1.5 || roadside_obstacle_gain <= 0.0 {
        return (0.0, 0.0);
    }

    let [fl, fr, rl, rr] = frame.susp_pos;
    let warp = ((fl - fr) - (rl - rr)).abs();
    let asym_lr = (fl - fr).abs().max((rl - rr).abs());

    let (warp_dz, warp_span, roll_per_g, ex_dz, ex_span) = match surface {
        SurfaceType::Asphalt => (0.024, 0.071, 0.032, 0.016, 0.049),
        SurfaceType::Gravel | SurfaceType::Unknown => (0.040, 0.135, 0.070, 0.032, 0.083),
        SurfaceType::Snow => (0.068, 0.132, 0.070, 0.045, 0.080),
    };

    let excess_roll = (asym_lr - roll_per_g * frame.g_lat.abs()).max(0.0);
    let warp_norm = ((warp - warp_dz) / warp_span).clamp(0.0, 1.0);
    let ex_norm = ((excess_roll - ex_dz) / ex_span).clamp(0.0, 1.0);
    let obstacle_norm = warp_norm.max(ex_norm).powf(0.85);
    let speed_scale = ((eff_speed - 1.5) / 3.5).clamp(0.0, 1.0);

    let low = (obstacle_norm * 0.72 * speed_scale * roadside_obstacle_gain * grip_low_gain * master_gain)
        .clamp(0.0, 1.0);
    let high = (obstacle_norm * 0.42 * speed_scale * roadside_obstacle_gain * grip_high_gain * master_gain)
        .clamp(0.0, 1.0);
    (low, high)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default_engine() -> HapticEngine {
        HapticEngine::new(HapticsConfig::default())
    }

    #[test]
    fn menu_gating_forces_zero_output() {
        let mut engine = default_engine();
        engine.ingest(CarTelemetry {
            speed_mps: 35.0,
            brake: 0.95,
            wheel_speed_mps: [10.0, 10.0, 12.0, 12.0],
            surface_type: SurfaceType::Asphalt,
            abs_active: true,
            is_paused_or_in_menu: true,
            ..Default::default()
        });
        let snap = engine.tick(0.005);
        assert!(snap.gated);
        assert_eq!(snap.output, RumbleCommand::ZERO);
    }

    #[test]
    fn low_speed_gating_forces_zero_output() {
        let mut engine = default_engine();
        engine.ingest(CarTelemetry {
            speed_mps: 0.5,
            throttle: 0.0,
            brake: 0.0,
            wheel_speed_mps: [0.5, 0.5, 0.5, 0.5],
            surface_type: SurfaceType::Gravel,
            ..Default::default()
        });
        let snap = engine.tick(0.005);
        assert!(snap.gated);
        assert_eq!(snap.output, RumbleCommand::ZERO);
    }

    #[test]
    fn redline_only_rpm_feedback_for_standing_start_and_driving() {
        let mut engine = default_engine();

        // Standing start at 60% RPM must stay completely silent on all motors
        let mid_rpm = CarTelemetry {
            speed_mps: 0.0,
            handbrake: 1.0,
            throttle: 1.0,
            rpm: 4500.0,
            max_rpm: 7500.0,
            gear: 1,
            surface_type: SurfaceType::Gravel,
            ..Default::default()
        };
        for _ in 0..20 {
            engine.ingest(mid_rpm.clone());
            let snap = engine.tick(0.005);
            assert_eq!(snap.output, RumbleCommand::ZERO);
        }

        // Standing start at 95% RPM triggers crisp RT pulse + subtle Right Grip buzz (zero Left Grip)
        let redline = CarTelemetry {
            speed_mps: 0.0,
            handbrake: 1.0,
            throttle: 1.0,
            rpm: 7125.0,
            max_rpm: 7500.0,
            gear: 1,
            surface_type: SurfaceType::Gravel,
            ..Default::default()
        };
        let mut max_rt = 0.0f32;
        let mut max_h = 0.0f32;
        for _ in 0..30 {
            engine.ingest(redline.clone());
            let snap = engine.tick(0.005);
            assert_eq!(snap.output.left_trigger, 0.0);
            assert_eq!(snap.output.low, 0.0);
            max_rt = max_rt.max(snap.output.right_trigger);
            max_h = max_h.max(snap.output.high);
        }
        assert!(max_rt > 0.30, "expected redline RT > 0.30, got {max_rt}");
        assert!(
            max_h > 0.03 && max_h <= 0.14,
            "expected palpable subtle HighFreq companion in (0.03, 0.14], got {max_h}"
        );
    }

    #[test]
    fn watchdog_cuts_output_after_timeout_and_release() {
        let mut engine = default_engine();
        engine.ingest(CarTelemetry {
            speed_mps: 30.0,
            brake: 0.9,
            wheel_speed_mps: [10.0, 10.0, 12.0, 12.0],
            surface_type: SurfaceType::Asphalt,
            abs_active: true,
            ..Default::default()
        });

        let mut active_snap = engine.tick(0.005);
        for _ in 0..15 {
            active_snap = engine.tick(0.005);
        }
        assert!(!active_snap.watchdog_active);
        assert!(
            active_snap.output.left_trigger > 0.2,
            "expected active LT > 0.2, got {}",
            active_snap.output.left_trigger
        );

        let mut final_snap = active_snap;
        for _ in 0..100 {
            final_snap = engine.tick(0.005);
        }
        assert!(final_snap.watchdog_active);
        assert_eq!(final_snap.output, RumbleCommand::ZERO);
    }

    #[test]
    fn heavy_asphalt_braking_pulses_lt_with_zero_rt() {
        let mut engine = default_engine();
        let frame = CarTelemetry {
            speed_mps: 40.0,
            brake: 0.92,
            wheel_speed_mps: [15.0, 15.0, 26.0, 26.0],
            surface_type: SurfaceType::Asphalt,
            abs_active: true,
            gear: 3,
            ..Default::default()
        };

        let mut max_lt = 0.0f32;
        let mut min_lt = 1.0f32;
        for _ in 0..40 {
            engine.ingest(frame.clone());
            let snap = engine.tick(0.005);
            max_lt = max_lt.max(snap.output.left_trigger);
            if snap.output.left_trigger > 0.05 {
                min_lt = min_lt.min(snap.output.left_trigger);
            }
            assert_eq!(snap.output.right_trigger, 0.0);
        }
        assert!(max_lt > 0.65, "expected crisp peak LT > 0.65, got {max_lt}");
        assert!(
            max_lt - min_lt > 0.35,
            "expected deep pulsing modulation > 0.35, got min={min_lt}, max={max_lt}"
        );
    }

    #[test]
    fn gravel_spin_drives_rt_while_snow_drift_below_deadzone_stays_zero() {
        let mut engine = default_engine();

        // Controlled snow slip (~0.08) below snow drive_slip_deadzone (0.12)
        let snow_frame = CarTelemetry {
            speed_mps: 20.0,
            throttle: 0.85,
            wheel_speed_mps: [20.5, 20.5, 21.7, 21.7],
            surface_type: SurfaceType::Snow,
            gear: 3,
            ..Default::default()
        };
        for _ in 0..20 {
            engine.ingest(snow_frame.clone());
            let snap = engine.tick(0.005);
            assert_eq!(snap.output.right_trigger, 0.0);
        }

        // Heavy gravel wheelspin (~0.25-0.45)
        let gravel_frame = CarTelemetry {
            speed_mps: 22.0,
            throttle: 0.90,
            wheel_speed_mps: [28.0, 28.0, 32.0, 32.0],
            surface_type: SurfaceType::Gravel,
            gear: 3,
            ..Default::default()
        };
        let mut max_rt = 0.0f32;
        for _ in 0..30 {
            engine.ingest(gravel_frame.clone());
            let snap = engine.tick(0.005);
            max_rt = max_rt.max(snap.output.right_trigger);
        }
        assert!(
            max_rt > 0.35,
            "expected RT > 0.35 on gravel spin, got {max_rt}"
        );
    }

    #[test]
    fn upshift_under_throttle_triggers_transient_rt_thump() {
        let mut engine = default_engine();
        let mut frame = CarTelemetry {
            speed_mps: 25.0,
            throttle: 0.85,
            wheel_speed_mps: [25.0, 25.0, 25.0, 25.0],
            surface_type: SurfaceType::Asphalt,
            gear: 2,
            ..Default::default()
        };

        engine.ingest(frame.clone());
        let before = engine.tick(0.005);
        assert_eq!(before.output.right_trigger, 0.0);

        frame.gear = 3;
        engine.ingest(frame.clone());
        let after_shift = engine.tick(0.005);
        assert!(after_shift.output.right_trigger > 0.15);

        let mut last = after_shift;
        for _ in 0..100 {
            engine.ingest(frame.clone());
            last = engine.tick(0.005);
        }
        assert_eq!(last.output.right_trigger, 0.0);
    }

    #[test]
    fn surfaces_have_distinct_grip_signatures() {
        fn settle_surface(surface: SurfaceType, susp_vel: [f32; 4]) -> (f32, f32, f32) {
            let mut engine = default_engine();
            let frame = CarTelemetry {
                speed_mps: 25.0,
                throttle: 0.5,
                rpm: 4000.0,
                max_rpm: 7500.0,
                wheel_speed_mps: [25.0; 4],
                susp_vel,
                surface_type: surface,
                gear: 3,
                ..Default::default()
            };
            let mut steady_l = 0.0f32;
            let mut min_h = 1.0f32;
            let mut max_h = 0.0f32;
            // Let macro envelope and baselines settle first (first 120 ticks = 600ms)
            for i in 0..200 {
                let mut f = frame.clone();
                f.timestamp_ms = i * 5;
                engine.ingest(f);
                let snap = engine.tick(0.005);
                if i >= 120 {
                    steady_l = steady_l.max(snap.output.low);
                    min_h = min_h.min(snap.output.high);
                    max_h = max_h.max(snap.output.high);
                }
            }
            (steady_l, min_h, max_h)
        }

        // Realistic p50 cruising susp_vel from captures:
        // 1. Left Grip stays completely silent on all 3 surfaces (zero low-freq mud).
        // 2. Right Grip stays continuously active across all 3 surfaces.
        // 3. Grain contrast cleanly separates asphalt (tight), snow (soft), and gravel (pebbly).
        let (l_asph, min_asph, max_asph) = settle_surface(SurfaceType::Asphalt, [0.02, 0.04, 0.03, 0.07]);
        let (l_grav, min_grav, max_grav) = settle_surface(SurfaceType::Gravel, [0.07, 0.10, 0.07, 0.20]);
        let (l_snow, min_snow, max_snow) = settle_surface(SurfaceType::Snow, [0.09, 0.12, 0.07, 0.24]);
        assert!(l_asph < 0.01, "asphalt cruise should keep L silent, got L={l_asph}");
        assert!(l_grav < 0.01, "gravel cruise should keep L silent, got L={l_grav}");
        assert!(l_snow < 0.01, "snow cruise should keep L silent, got L={l_snow}");
        assert!(min_asph > 0.08, "asphalt continuous H too low: min={min_asph}");
        assert!(min_grav > 0.05, "gravel continuous H too low: min={min_grav}");
        assert!(min_snow > 0.07, "snow continuous H too low: min={min_snow}");

        let asph_swing = max_asph - min_asph;
        let snow_swing = max_snow - min_snow;
        let grav_swing = max_grav - min_grav;
        assert!(asph_swing < 0.05, "asphalt texture should be tight/silky, got swing={asph_swing}");
        assert!(
            snow_swing < 0.08 && max_snow < 0.18,
            "snow texture should feel silky and damped: snow=({min_snow}..{max_snow}, swing={snow_swing})"
        );
        assert!(
            grav_swing > 0.14 && grav_swing > snow_swing * 2.0 && max_grav > 0.26,
            "gravel pebble texture should stand far coarser above snow: grav=({min_grav}..{max_grav}, swing={grav_swing}), snow=({min_snow}..{max_snow}, swing={snow_swing})"
        );

        // Extreme discrete gravel pothole still pops Left Grip crisply
        let mut engine = default_engine();
        let cruise = CarTelemetry {
            speed_mps: 25.0,
            throttle: 0.5,
            rpm: 4000.0,
            max_rpm: 7500.0,
            wheel_speed_mps: [25.0; 4],
            susp_vel: [0.07, 0.10, 0.07, 0.20],
            surface_type: SurfaceType::Gravel,
            gear: 3,
            ..Default::default()
        };
        for i in 0..120 {
            let mut f = cruise.clone();
            f.timestamp_ms = i * 16;
            engine.ingest(f);
            let _ = engine.tick(0.005);
        }
        let mut bump = cruise.clone();
        bump.timestamp_ms = 120 * 16;
        bump.susp_vel = [0.40, 0.50, 0.35, 0.85];
        engine.ingest(bump);
        let mut max_pop_l = 0.0f32;
        for _ in 0..6 {
            max_pop_l = max_pop_l.max(engine.tick(0.005).output.low);
        }
        assert!(max_pop_l > 0.05, "expected extreme gravel pothole pop L > 0.05, got {max_pop_l}");
    }

    #[test]
    fn simultaneous_wheelspin_and_redline_preserve_rt_pulse_depth() {
        let mut engine = default_engine();
        let frame = CarTelemetry {
            speed_mps: 20.0,
            throttle: 1.0,
            rpm: 7200.0,
            max_rpm: 7500.0,
            wheel_speed_mps: [28.0, 28.0, 32.0, 32.0],
            surface_type: SurfaceType::Gravel,
            gear: 2,
            ..Default::default()
        };
        let mut max_rt = 0.0f32;
        let mut min_rt = 1.0f32;
        for i in 0..60 {
            let mut f = frame.clone();
            f.timestamp_ms = i * 5;
            engine.ingest(f);
            let snap = engine.tick(0.005);
            if i >= 12 {
                max_rt = max_rt.max(snap.output.right_trigger);
                min_rt = min_rt.min(snap.output.right_trigger);
            }
        }
        assert!(
            max_rt - min_rt > 0.35,
            "expected preserved RT pulse depth > 0.35 with simultaneous spin+redline, got min={min_rt}, max={max_rt}"
        );
    }

    #[test]
    fn small_collision_pops_above_road_baseline() {
        let mut engine = default_engine();
        let base_frame = CarTelemetry {
            speed_mps: 22.0,
            throttle: 0.5,
            rpm: 4000.0,
            max_rpm: 7500.0,
            wheel_speed_mps: [22.0; 4],
            susp_vel: [0.07, 0.10, 0.07, 0.20],
            g_lat: 0.10,
            g_lon: 0.10,
            surface_type: SurfaceType::Gravel,
            gear: 3,
            ..Default::default()
        };

        for i in 0..120 {
            let mut f = base_frame.clone();
            f.timestamp_ms = i * 16;
            engine.ingest(f);
            let _ = engine.tick(0.005);
        }

        // Normal rut jitter (d_lat = 0.35g < 0.62g threshold) must NOT trigger false impact
        let mut jitter = base_frame.clone();
        jitter.timestamp_ms = 120 * 16;
        jitter.g_lat = 0.45;
        engine.ingest(jitter);
        assert!(engine.tick(0.005).impact_event.is_none());

        // Real lateral tap/hit (d_lat = 0.75g > 0.62g threshold) triggers crisp ImpactEvent + L > 0.35
        let mut tap = base_frame.clone();
        tap.timestamp_ms = 121 * 16;
        tap.g_lat = 1.20;
        engine.ingest(tap);
        let impact_snap = engine.tick(0.005);
        assert!(impact_snap.impact_event.is_some());
        assert!(
            impact_snap.output.low > 0.35,
            "expected collision pop L > 0.35, got {}",
            impact_snap.output.low
        );

        // Decays cleanly back to quiet baseline
        let mut settled = impact_snap;
        for i in 122..180 {
            let mut f = base_frame.clone();
            f.timestamp_ms = i * 16;
            engine.ingest(f);
            settled = engine.tick(0.005);
        }
        assert!(settled.output.low < 0.08, "expected decay back to quiet baseline, got {}", settled.output.low);
    }

    #[test]
    fn crash_to_stop_completes_impact_pulse_even_when_idle() {
        let mut engine = default_engine();
        let cruising = CarTelemetry {
            timestamp_ms: 1000,
            speed_mps: 16.0,
            throttle: 0.6,
            wheel_speed_mps: [16.0; 4],
            surface_type: SurfaceType::Snow,
            gear: 3,
            ..Default::default()
        };
        engine.ingest(cruising);
        let _ = engine.tick(0.005);

        // Sudden rock crash stops the car dead with hands off pedals
        let crashed = CarTelemetry {
            timestamp_ms: 1016,
            speed_mps: 0.2,
            throttle: 0.0,
            brake: 0.0,
            wheel_speed_mps: [0.0; 4],
            surface_type: SurfaceType::Snow,
            gear: 1,
            ..Default::default()
        };
        engine.ingest(crashed.clone());
        let hit = engine.tick(0.005);
        assert!(hit.impact_event.is_some(), "expected speed-drop crash ImpactEvent");
        assert!(
            hit.output.low > 0.95 && hit.output.high > 0.95,
            "expected full unattenuated crash pulse L/H > 0.95, got L={}, H={}",
            hit.output.low,
            hit.output.high
        );
        assert!(
            hit.output.left_trigger > 0.60 && hit.output.right_trigger > 0.60,
            "expected 4-motor crash trigger shock LT/RT > 0.60, got LT={}, RT={}",
            hit.output.left_trigger,
            hit.output.right_trigger
        );

        // Continue full-power 4-motor smash at 180ms (tick 36) even while completely stationary & idle
        let mut after_180ms = hit;
        for i in 1..=36 {
            let mut f = crashed.clone();
            f.timestamp_ms = 1016 + i * 5;
            engine.ingest(f);
            after_180ms = engine.tick(0.005);
        }
        assert!(
            after_180ms.output.low > 0.95 && after_180ms.output.high > 0.95,
            "expected full crash smash still active at 180ms, got L={}, H={}",
            after_180ms.output.low,
            after_180ms.output.high
        );
        assert!(
            after_180ms.output.left_trigger > 0.60 && after_180ms.output.right_trigger > 0.60,
            "expected trigger crash shock still active at 180ms, got LT={}, RT={}",
            after_180ms.output.left_trigger,
            after_180ms.output.right_trigger
        );

        // Eventually decays cleanly to 0.0 by 300ms (tick 60)
        let mut end = after_180ms;
        for i in 37..=60 {
            let mut f = crashed.clone();
            f.timestamp_ms = 1016 + i * 5;
            engine.ingest(f);
            end = engine.tick(0.005);
        }
        assert_eq!(end.output.low, 0.0);
        assert_eq!(end.output.high, 0.0);
        assert_eq!(end.output.left_trigger, 0.0);
        assert_eq!(end.output.right_trigger, 0.0);
    }

    #[test]
    fn stage_end_all_zero_reset_frame_does_not_trigger_false_impact() {
        let mut engine = default_engine();
        let cruising = CarTelemetry {
            timestamp_ms: 1000,
            speed_mps: 20.2,
            g_lon: -0.49,
            wheel_speed_mps: [16.5; 4],
            surface_type: SurfaceType::Gravel,
            gear: 3,
            ..Default::default()
        };
        engine.ingest(cruising);
        let _ = engine.tick(0.005);

        let reset_zero = CarTelemetry {
            timestamp_ms: 1030,
            speed_mps: 0.0,
            g_lon: 0.0,
            g_lat: 0.0,
            g_vert: 0.0,
            wheel_speed_mps: [0.0; 4],
            surface_type: SurfaceType::Gravel,
            gear: 1,
            ..Default::default()
        };
        engine.ingest(reset_zero);
        let snap = engine.tick(0.005);
        assert!(snap.impact_event.is_none(), "stage-end reset frame must not trigger impact");
        assert!(snap.output.low < 0.05, "expected quiet output on reset frame, got {}", snap.output.low);
    }

    #[test]
    fn airborne_weightlessness_mutes_slip_and_road_but_preserves_landing_impact() {
        let mut engine = default_engine();
        let airborne = CarTelemetry {
            speed_mps: 25.0,
            throttle: 1.0,
            rpm: 5000.0,
            max_rpm: 7500.0,
            wheel_speed_mps: [34.0; 4],
            susp_vel: [0.6; 4],
            g_vert: -1.05,
            surface_type: SurfaceType::Gravel,
            gear: 4,
            ..Default::default()
        };
        let mut last = engine.tick(0.005);
        for i in 0..40 {
            let mut f = airborne.clone();
            f.timestamp_ms = i * 5;
            engine.ingest(f);
            last = engine.tick(0.005);
        }
        assert_eq!(last.output.left_trigger, 0.0);
        assert_eq!(last.output.right_trigger, 0.0);
        assert!(last.output.low < 0.02, "airborne L too high: {}", last.output.low);
        assert!(last.output.high < 0.02, "airborne H too high: {}", last.output.high);

        let mut landing = airborne;
        landing.timestamp_ms = 216;
        landing.g_vert = 2.2;
        landing.susp_vel = [1.4; 4];
        engine.ingest(landing);
        let hit = engine.tick(0.005);
        assert!(hit.impact_event.is_some(), "expected landing ImpactEvent");
        assert!(hit.output.low > 0.40, "expected crisp landing thud L > 0.40, got {}", hit.output.low);
    }

    #[test]
    fn sustained_water_drag_drives_muffled_grip_surge_without_corner_false_positives() {
        let mut engine = default_engine();
        let corner = CarTelemetry {
            speed_mps: 16.0,
            throttle: 0.9,
            brake: 0.0,
            handbrake: 0.0,
            g_lon: -0.50,
            g_lat: 0.95,
            g_vert: 0.0,
            wheel_speed_mps: [14.0; 4],
            susp_vel: [0.05; 4],
            surface_type: SurfaceType::Gravel,
            gear: 2,
            ..Default::default()
        };
        let mut last_corner = engine.tick(0.005);
        for i in 0..30 {
            let mut f = corner.clone();
            f.timestamp_ms = i * 5;
            engine.ingest(f);
            last_corner = engine.tick(0.005);
        }
        assert!(
            last_corner.output.low < 0.05,
            "high-G corner must not trigger water drag: L={}",
            last_corner.output.low
        );

        let mut engine = default_engine();
        let splash = CarTelemetry {
            speed_mps: 13.0,
            throttle: 1.0,
            brake: 0.0,
            handbrake: 0.0,
            g_lon: -1.15,
            g_lat: 0.02,
            g_vert: 0.0,
            wheel_speed_mps: [10.0; 4],
            susp_vel: [0.05; 4],
            surface_type: SurfaceType::Gravel,
            gear: 2,
            ..Default::default()
        };
        let mut last_splash = engine.tick(0.005);
        for i in 0..40 {
            let mut f = splash.clone();
            f.timestamp_ms = i * 5;
            engine.ingest(f);
            last_splash = engine.tick(0.005);
        }
        assert!(
            last_splash.output.low > 0.45,
            "expected sustained water drag L > 0.45, got {}",
            last_splash.output.low
        );
        assert!(
            last_splash.output.high > 0.20,
            "expected sustained water drag H > 0.20, got {}",
            last_splash.output.high
        );
    }

    #[test]
    fn airborne_landing_sustains_erm_spinup_thud() {
        let mut engine = default_engine();
        let airborne = CarTelemetry {
            speed_mps: 25.0,
            throttle: 1.0,
            rpm: 5000.0,
            max_rpm: 7500.0,
            wheel_speed_mps: [34.0; 4],
            susp_vel: [0.2; 4],
            g_vert: -1.05,
            surface_type: SurfaceType::Gravel,
            gear: 4,
            ..Default::default()
        };
        for i in 0..60 {
            let mut f = airborne.clone();
            f.timestamp_ms = i * 5;
            engine.ingest(f);
            let _ = engine.tick(0.005);
        }

        let mut touchdown = airborne;
        touchdown.timestamp_ms = 310;
        touchdown.g_vert = 1.8;
        touchdown.wheel_speed_mps = [25.0; 4];
        touchdown.susp_vel = [1.2; 4];
        engine.ingest(touchdown.clone());
        let hit = engine.tick(0.005);
        assert!(hit.output.low > 0.90, "expected landing thud L > 0.90, got {}", hit.output.low);
        assert!(hit.output.high > 0.90, "expected landing thud H > 0.90, got {}", hit.output.high);
        assert!(
            hit.output.left_trigger > 0.40 && hit.output.right_trigger > 0.40,
            "expected touchdown trigger jolt LT/RT > 0.40, got LT={}, RT={}",
            hit.output.left_trigger,
            hit.output.right_trigger
        );

        // At 150ms (30 ticks), extended pure square kick still holds full ERM torque
        let mut mid = hit;
        for i in 1..=30 {
            let mut f = touchdown.clone();
            f.timestamp_ms = 310 + i * 5;
            f.g_vert = 0.2;
            engine.ingest(f);
            mid = engine.tick(0.005);
        }
        assert!(
            mid.output.low > 0.90,
            "expected full square-kick L > 0.90 at 150ms, got {}",
            mid.output.low
        );

        // By 245ms (49 ticks), software output cuts cleanly to zero (instant cliff cutoff)
        let mut end = mid;
        for i in 31..=49 {
            let mut f = touchdown.clone();
            f.timestamp_ms = 310 + i * 5;
            f.g_vert = 0.2;
            engine.ingest(f);
            end = engine.tick(0.005);
        }
        assert!(
            end.output.low < 0.05,
            "expected crisp cutoff L < 0.05 by 245ms, got {}",
            end.output.low
        );
    }

    #[test]
    fn post_landing_rebound_suppression_prevents_stutter_after_landing() {
        let mut engine = default_engine();
        let airborne = CarTelemetry {
            speed_mps: 25.0,
            throttle: 0.5,
            rpm: 5000.0,
            max_rpm: 7500.0,
            wheel_speed_mps: [25.0; 4],
            susp_vel: [0.0; 4],
            g_vert: -1.05,
            surface_type: SurfaceType::Gravel,
            gear: 4,
            ..Default::default()
        };
        for i in 0..40 {
            let mut f = airborne.clone();
            f.timestamp_ms = i * 5;
            engine.ingest(f);
            let _ = engine.tick(0.005);
        }

        // Touchdown triggers single crisp slam
        let mut td = airborne;
        td.timestamp_ms = 210;
        td.g_vert = 2.0;
        td.susp_vel = [0.0; 4];
        engine.ingest(td.clone());
        let hit = engine.tick(0.005);
        assert!(hit.output.low > 0.90, "expected landing slam L > 0.90, got {}", hit.output.low);

        // At 230ms (tick 46) after landing, heavy suspension rebound must stay muted
        let mut after_rebound = hit;
        for i in 1..=46 {
            let mut f = td.clone();
            f.timestamp_ms = 210 + i * 5;
            f.g_vert = 0.0;
            if i >= 40 {
                f.susp_vel = [0.65; 4];
            }
            engine.ingest(f);
            after_rebound = engine.tick(0.005);
        }
        assert!(
            after_rebound.output.low < 0.05,
            "rebound road pop must be suppressed at 230ms, got L={}",
            after_rebound.output.low
        );
        assert!(
            after_rebound.output.high < 0.05,
            "rebound chatter must be suppressed at 230ms, got H={}",
            after_rebound.output.high
        );

        // Past 360ms (tick 72), continuous high-frequency road texture recovers cleanly
        for i in 47..=72 {
            let mut f = td.clone();
            f.timestamp_ms = 210 + i * 5;
            f.g_vert = 0.0;
            f.susp_vel = [0.65; 4];
            engine.ingest(f);
            after_rebound = engine.tick(0.005);
        }
        assert!(
            after_rebound.output.high > 0.10,
            "expected continuous road texture to recover after blanking window, got H={}",
            after_rebound.output.high
        );
    }

    #[test]
    fn lateral_drift_and_handbrake_skid_drive_grip_slip_feedback() {
        let mut engine = default_engine();
        let corner = CarTelemetry {
            speed_mps: 20.0,
            throttle: 0.4,
            g_lat: 0.95,
            wheel_speed_mps: [20.0; 4],
            surface_type: SurfaceType::Gravel,
            gear: 3,
            ..Default::default()
        };
        let mut max_h = 0.0f32;
        for i in 0..30 {
            let mut f = corner.clone();
            f.timestamp_ms = i * 5;
            engine.ingest(f);
            max_h = max_h.max(engine.tick(0.005).output.high);
        }
        assert!(
            max_h > 0.16,
            "expected lateral drift peak H > 0.16 on gravel, got {max_h}"
        );

        let mut engine = default_engine();
        let skid = CarTelemetry {
            speed_mps: 16.0,
            throttle: 0.0,
            brake: 0.0,
            handbrake: 1.0,
            wheel_speed_mps: [3.0; 4],
            surface_type: SurfaceType::Gravel,
            gear: 2,
            ..Default::default()
        };
        let mut max_skid_l = 0.0f32;
        let mut max_skid_h = 0.0f32;
        for i in 0..30 {
            let mut f = skid.clone();
            f.timestamp_ms = i * 5;
            engine.ingest(f);
            let snap = engine.tick(0.005);
            max_skid_l = max_skid_l.max(snap.output.low);
            max_skid_h = max_skid_h.max(snap.output.high);
        }
        assert!(
            max_skid_l > 0.15,
            "expected handbrake skid peak L > 0.15, got {max_skid_l}"
        );
        assert!(
            max_skid_h > 0.20,
            "expected handbrake skid peak H > 0.20, got {max_skid_h}"
        );
    }

    #[test]
    fn asphalt_heavy_braking_speed_drop_does_not_trigger_false_impact() {
        let mut engine = default_engine();
        let cruising = CarTelemetry {
            timestamp_ms: 1000,
            speed_mps: 31.3,
            brake: 1.0,
            g_lon: -1.45,
            wheel_speed_mps: [22.0; 4],
            surface_type: SurfaceType::Asphalt,
            gear: 5,
            ..Default::default()
        };
        engine.ingest(cruising);
        let _ = engine.tick(0.005);

        // Simulated heavy braking quantization spike: speed_drop_g ≈ 3.1g (must NOT trigger impact)
        let heavy_brake = CarTelemetry {
            timestamp_ms: 1016,
            speed_mps: 30.81,
            brake: 1.0,
            g_lon: -1.52,
            wheel_speed_mps: [21.5; 4],
            surface_type: SurfaceType::Asphalt,
            gear: 5,
            ..Default::default()
        };
        engine.ingest(heavy_brake);
        let brake_snap = engine.tick(0.005);
        assert!(
            brake_snap.impact_event.is_none(),
            "heavy asphalt braking (~3.1g speed drop) must not trigger false impact"
        );

        // Real rigid crash: speed_drop_g ≈ 7.5g (MUST trigger impact)
        let crash = CarTelemetry {
            timestamp_ms: 1032,
            speed_mps: 29.63,
            brake: 1.0,
            g_lon: -1.55,
            wheel_speed_mps: [20.0; 4],
            surface_type: SurfaceType::Asphalt,
            gear: 5,
            ..Default::default()
        };
        engine.ingest(crash);
        let crash_snap = engine.tick(0.005);
        assert!(
            crash_snap.impact_event.is_some(),
            "real crash (~7.5g speed drop) must trigger ImpactEvent"
        );
    }

    #[test]
    fn gravel_drift_and_handbrake_are_smooth_unchopped_and_keep_triggers_silent() {
        // 1. Gravel cornering drift with zero road susp_vel must stay smooth (not chopped by 20Hz osc)
        let mut engine = default_engine();
        let drift = CarTelemetry {
            speed_mps: 22.0,
            throttle: 0.4,
            g_lat: 0.95,
            wheel_speed_mps: [22.0; 4],
            susp_vel: [0.0; 4],
            surface_type: SurfaceType::Gravel,
            gear: 3,
            ..Default::default()
        };
        let mut min_h = 1.0f32;
        let mut max_h = 0.0f32;
        for i in 0..80 {
            let mut f = drift.clone();
            f.timestamp_ms = i * 5;
            engine.ingest(f);
            let snap = engine.tick(0.005);
            if i >= 40 {
                min_h = min_h.min(snap.output.high);
                max_h = max_h.max(snap.output.high);
            }
        }
        assert!(max_h > 0.30, "expected strong gravel drift H > 0.30, got {max_h}");
        assert!(
            min_h > 0.30 && max_h - min_h < 0.08,
            "gravel drift H must stay strong with only subtle road grain riding on top, got min={min_h}, max={max_h}"
        );

        // 2. Pure handbrake: progressive onset (no step kick), strong steady drag, silent triggers
        let mut engine = default_engine();
        let hb = CarTelemetry {
            speed_mps: 16.0,
            throttle: 0.0,
            brake: 0.0,
            handbrake: 1.0,
            wheel_speed_mps: [16.0, 16.0, 0.0, 0.0],
            susp_vel: [0.0; 4],
            surface_type: SurfaceType::Gravel,
            gear: 2,
            ..Default::default()
        };
        let mut first_l = 0.0f32;
        let mut steady_l = 0.0f32;
        let mut steady_h = 0.0f32;
        for i in 0..80 {
            let mut f = hb.clone();
            f.timestamp_ms = i * 5;
            engine.ingest(f);
            let snap = engine.tick(0.005);
            assert_eq!(snap.output.left_trigger, 0.0, "pure handbrake must keep LT silent");
            assert_eq!(snap.output.right_trigger, 0.0, "pure handbrake must keep RT silent");
            if i == 0 {
                first_l = snap.output.low;
            }
            if i == 79 {
                steady_l = snap.output.low;
                steady_h = snap.output.high;
            }
        }
        assert!(first_l < 0.08, "expected progressive handbrake onset L < 0.08 on tick 1, got {first_l}");
        assert!(steady_l > 0.22, "expected steady handbrake L > 0.22, got {steady_l}");
        assert!(steady_h > 0.35, "expected steady handbrake H > 0.35, got {steady_h}");

        // 3. Trail-braking + handbrake: locked rear wheels must not falsely spike LT
        let mut engine = default_engine();
        let trail_hb = CarTelemetry {
            speed_mps: 16.0,
            throttle: 0.0,
            brake: 0.5,
            handbrake: 1.0,
            wheel_speed_mps: [15.5, 15.5, 0.0, 0.0],
            susp_vel: [0.0; 4],
            surface_type: SurfaceType::Gravel,
            gear: 2,
            ..Default::default()
        };
        for i in 0..30 {
            let mut f = trail_hb.clone();
            f.timestamp_ms = i * 5;
            engine.ingest(f);
            let snap = engine.tick(0.005);
            assert_eq!(
                snap.output.left_trigger, 0.0,
                "handbrake rear lock must not falsely spike LT when front wheels are rolling"
            );
        }
    }

    #[test]
    fn roadside_obstacle_overrun_drives_chassis_feedback_without_false_jump_or_corner_noise() {
        // 1. Normal hard gravel cornering roll must NOT trigger false obstacle heave on Left Grip
        let mut engine = default_engine();
        let corner = CarTelemetry {
            speed_mps: 22.0,
            throttle: 0.5,
            g_lat: 1.0,
            wheel_speed_mps: [22.0; 4],
            susp_pos: [0.005, -0.055, -0.040, -0.100],
            susp_vel: [0.0; 4],
            surface_type: SurfaceType::Gravel,
            gear: 3,
            ..Default::default()
        };
        let mut max_corner_l = 0.0f32;
        for i in 0..40 {
            let mut f = corner.clone();
            f.timestamp_ms = i * 5;
            engine.ingest(f);
            max_corner_l = max_corner_l.max(engine.tick(0.005).output.low);
        }
        assert!(
            max_corner_l < 0.02,
            "normal gravel cornering roll must not trigger obstacle heave: L={max_corner_l}"
        );

        // 2. Low-speed tire-stack climb drives strong chassis twist feedback even at negative g_vert
        //    and does NOT arm/fire a false jump-landing ImpactEvent.
        let mut engine = default_engine();
        let climb = CarTelemetry {
            speed_mps: 6.0,
            throttle: 0.3,
            g_vert: -0.95,
            wheel_speed_mps: [6.0; 4],
            susp_pos: [-0.081, -0.170, -0.141, 0.006],
            susp_vel: [0.0; 4],
            surface_type: SurfaceType::Gravel,
            gear: 1,
            ..Default::default()
        };
        let mut max_lift_l = 0.0f32;
        let mut max_lift_h = 0.0f32;
        for i in 0..30 {
            let mut f = climb.clone();
            f.timestamp_ms = i * 5;
            engine.ingest(f);
            let snap = engine.tick(0.005);
            assert!(
                snap.impact_event.is_none(),
                "tire-stack climb must not fire false impact while climbing"
            );
            max_lift_l = max_lift_l.max(snap.output.low);
            max_lift_h = max_lift_h.max(snap.output.high);
        }
        assert!(
            max_lift_l > 0.45,
            "expected strong tire-stack heave L > 0.45, got {max_lift_l}"
        );
        assert!(
            max_lift_h > 0.25,
            "expected strong tire-stack heave H > 0.25, got {max_lift_h}"
        );

        // Ramp g_vert smoothly back to +0.50g (each step <= 0.40g) so we specifically test
        // that no false jump-landing was armed during the low-speed climb.
        for (idx, gv) in [-0.55f32, -0.15, 0.20, 0.50].into_iter().enumerate() {
            let mut settle = climb.clone();
            settle.timestamp_ms = 155 + (idx as u64) * 16;
            settle.g_vert = gv;
            engine.ingest(settle);
            let settle_snap = engine.tick(0.005);
            assert!(
                settle_snap.impact_event.is_none(),
                "low-speed tire-stack climb must not arm/fire a false jump-landing ImpactEvent at g_vert={gv}"
            );
        }
    }

    #[test]
    fn wall_scrape_detects_external_drag_with_restrained_left_grip_and_respects_zero_gain() {
        // 1. Normal gravel cruise with consistent acceleration stays quiet on Left Grip
        let mut engine = default_engine();
        for i in 0..10 {
            engine.ingest(CarTelemetry {
                timestamp_ms: i * 16,
                speed_mps: 16.0 + (i as f32) * 0.07,
                throttle: 1.0,
                g_lon: 0.45,
                wheel_speed_mps: [18.0; 4],
                surface_type: SurfaceType::Gravel,
                gear: 2,
                ..Default::default()
            });
            let snap = engine.tick(0.005);
            assert!(snap.output.low < 0.01, "normal acceleration must not trigger wall scrape: L={}", snap.output.low);
        }

        // 2. Hidden wall scrape: throttle=1.0, reported g_lon=+0.47g, actual speed drops 16.7 -> 16.1 m/s in 16ms
        //    (delta_g ≈ 0.02g < 0.62g impact threshold, speed_drop_g ≈ 3.8g < 4.5g fallback threshold)
        engine.ingest(CarTelemetry {
            timestamp_ms: 160,
            speed_mps: 16.7,
            throttle: 1.0,
            g_lon: 0.47,
            wheel_speed_mps: [18.5; 4],
            surface_type: SurfaceType::Gravel,
            gear: 2,
            ..Default::default()
        });
        let _ = engine.tick(0.005);
        engine.ingest(CarTelemetry {
            timestamp_ms: 176,
            speed_mps: 16.1,
            throttle: 1.0,
            g_lon: 0.47,
            wheel_speed_mps: [18.0; 4],
            surface_type: SurfaceType::Gravel,
            gear: 2,
            ..Default::default()
        });
        let mut max_l = 0.0f32;
        for _ in 0..8 {
            let snap = engine.tick(0.005);
            assert!(snap.impact_event.is_none(), "wall scrape must not emit false ImpactEvent");
            max_l = max_l.max(snap.output.low);
        }
        assert!(
            max_l > 0.16 && max_l <= 0.32,
            "expected restrained Left Grip wall scrape L in (0.16, 0.32], got {max_l}"
        );

        // Decays cleanly back to quiet after ~800ms
        let mut last_l = 1.0f32;
        for _ in 0..160 {
            last_l = engine.tick(0.005).output.low;
        }
        assert!(last_l < 0.02, "expected wall scrape to decay cleanly, got L={last_l}");

        // 3. Reverse gear stop must NOT trigger wall scrape false positive
        let mut rev_engine = default_engine();
        rev_engine.ingest(CarTelemetry {
            timestamp_ms: 1000,
            speed_mps: 3.8,
            g_lon: 0.80,
            wheel_speed_mps: [3.8; 4],
            surface_type: SurfaceType::Gravel,
            gear: -1,
            ..Default::default()
        });
        let _ = rev_engine.tick(0.005);
        rev_engine.ingest(CarTelemetry {
            timestamp_ms: 1016,
            speed_mps: 3.5,
            g_lon: 0.80,
            wheel_speed_mps: [3.5; 4],
            surface_type: SurfaceType::Gravel,
            gear: -1,
            ..Default::default()
        });
        let rev_snap = rev_engine.tick(0.005);
        assert!(rev_snap.output.low < 0.02, "reverse-gear stop must not trigger wall scrape: L={}", rev_snap.output.low);

        // 4. Setting wall_scrape_gain = 0.0 disables the experimental channel cleanly
        let mut cfg = HapticsConfig::default();
        cfg.engine.wall_scrape_gain = 0.0;
        let mut off_engine = HapticEngine::new(cfg);
        off_engine.ingest(CarTelemetry {
            timestamp_ms: 160,
            speed_mps: 16.7,
            throttle: 1.0,
            g_lon: 0.47,
            wheel_speed_mps: [18.5; 4],
            surface_type: SurfaceType::Gravel,
            gear: 2,
            ..Default::default()
        });
        let _ = off_engine.tick(0.005);
        off_engine.ingest(CarTelemetry {
            timestamp_ms: 176,
            speed_mps: 16.1,
            throttle: 1.0,
            g_lon: 0.47,
            wheel_speed_mps: [18.0; 4],
            surface_type: SurfaceType::Gravel,
            gear: 2,
            ..Default::default()
        });
        let off_snap = off_engine.tick(0.005);
        assert!(off_snap.output.low < 0.02, "wall_scrape_gain=0.0 must disable scrape L: {}", off_snap.output.low);
    }
}

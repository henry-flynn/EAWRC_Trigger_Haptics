use crate::telemetry::{CarTelemetry, SurfaceType, TelemetryEvent, TelemetrySource};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyntheticScenario {
    Demo,
    BrakeLock,
    GravelSpin,
    Watchdog,
}

impl SyntheticScenario {
    pub fn cycle_duration_s(self) -> f32 {
        match self {
            Self::Demo => 20.0,
            Self::BrakeLock => 8.0,
            Self::GravelSpin => 8.0,
            Self::Watchdog => 6.0,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Demo => "demo",
            Self::BrakeLock => "brake-lock",
            Self::GravelSpin => "gravel-spin",
            Self::Watchdog => "watchdog",
        }
    }
}

/// Deterministic 60Hz synthetic rally telemetry generator for offline testing and tuning.
pub struct SyntheticSource {
    scenario: SyntheticScenario,
    loop_playback: bool,
    start: Option<Instant>,
    next_emit_idx: u64,
    emit_period: Duration,
    source_name: String,
}

impl SyntheticSource {
    pub fn new(scenario: SyntheticScenario, loop_playback: bool) -> Self {
        Self {
            scenario,
            loop_playback,
            start: None,
            next_emit_idx: 0,
            emit_period: Duration::from_secs_f64(1.0 / 60.0),
            source_name: format!("synthetic:{}", scenario.label()),
        }
    }

    /// Generates the telemetry frame (or `None` during a simulated packet dropout) at `elapsed_s`.
    pub fn sample_at(scenario: SyntheticScenario, elapsed_s: f32) -> Option<CarTelemetry> {
        let cycle = scenario.cycle_duration_s();
        let t = elapsed_s.rem_euclid(cycle);
        let ts_ms = (elapsed_s.max(0.0) * 1000.0) as u64;

        match scenario {
            SyntheticScenario::Demo => sample_demo(t, ts_ms),
            SyntheticScenario::BrakeLock => Some(sample_brake_lock(t, ts_ms)),
            SyntheticScenario::GravelSpin => Some(sample_gravel_spin(t, ts_ms)),
            SyntheticScenario::Watchdog => sample_watchdog(t, ts_ms),
        }
    }
}

impl TelemetrySource for SyntheticSource {
    fn name(&self) -> &str {
        &self.source_name
    }

    fn poll(&mut self) -> Result<TelemetryEvent, String> {
        let start = *self.start.get_or_insert_with(Instant::now);
        let elapsed = start.elapsed();
        let target = self.emit_period.saturating_mul(self.next_emit_idx as u32);

        if elapsed < target {
            return Ok(TelemetryEvent::None);
        }

        let elapsed_s = elapsed.as_secs_f32();
        if !self.loop_playback && elapsed_s >= self.scenario.cycle_duration_s() {
            return Ok(TelemetryEvent::Finished);
        }

        self.next_emit_idx += 1;

        match Self::sample_at(self.scenario, elapsed_s) {
            Some(frame) => Ok(TelemetryEvent::Frame(frame)),
            None => Ok(TelemetryEvent::None),
        }
    }
}

fn sample_demo(t: f32, ts_ms: u64) -> Option<CarTelemetry> {
    if t < 3.0 {
        // 0..3s: Asphalt launch + upshifts 1 -> 2 -> 3
        let p = t / 3.0;
        let speed = 10.0 + 35.0 * p;
        let gear = if t < 1.0 {
            1
        } else if t < 2.0 {
            2
        } else {
            3
        };
        let phase = (t % 1.0).clamp(0.0, 1.0);
        let rpm = 3800.0 + 3400.0 * phase;
        Some(CarTelemetry {
            timestamp_ms: ts_ms,
            speed_mps: speed,
            g_lon: 0.75,
            throttle: 0.88,
            wheel_speed_mps: [speed, speed, speed * 1.03, speed * 1.03],
            gear,
            rpm,
            max_rpm: 7500.0,
            surface_type: SurfaceType::Asphalt,
            ..Default::default()
        })
    } else if t < 7.0 {
        // 3..7s: Heavy asphalt braking (45 -> 12 m/s, front lockup + ABS)
        let p = (t - 3.0) / 4.0;
        let speed = 45.0 - 33.0 * p;
        let front_lock = 0.52 + 0.12 * (t * 6.0).sin();
        let rear_lock = 0.28;
        Some(CarTelemetry {
            timestamp_ms: ts_ms,
            speed_mps: speed,
            g_lon: -1.25,
            brake: 0.92,
            wheel_speed_mps: [
                speed * (1.0 - front_lock),
                speed * (1.0 - front_lock * 0.94),
                speed * (1.0 - rear_lock),
                speed * (1.0 - rear_lock * 0.95),
            ],
            susp_vel: [0.15, 0.14, -0.10, -0.10],
            gear: if p < 0.5 { 3 } else { 2 },
            rpm: 5200.0 - 1500.0 * p,
            max_rpm: 7500.0,
            surface_type: SurfaceType::Asphalt,
            abs_active: true,
            ..Default::default()
        })
    } else if t < 12.0 {
        // 7..12s: Gravel exit acceleration (22 m/s, 25-45% wheelspin)
        let p = (t - 7.0) / 5.0;
        let speed = 18.0 + 8.0 * p;
        let spin_ratio = 0.30 + 0.14 * (t * 3.5).sin();
        let driven_ws = speed / (1.0 - spin_ratio);
        let front_ws = speed / (1.0 - spin_ratio * 0.55);
        let susp_osc = (t * 28.0).sin() * 0.45;
        Some(CarTelemetry {
            timestamp_ms: ts_ms,
            speed_mps: speed,
            g_lat: 0.65,
            g_lon: 0.55,
            g_vert: 0.25 * (t * 19.0).cos(),
            throttle: 0.85,
            wheel_speed_mps: [front_ws, front_ws * 1.02, driven_ws, driven_ws * 0.98],
            susp_vel: [susp_osc, -susp_osc * 0.8, susp_osc * 0.9, -susp_osc],
            gear: 3,
            rpm: 6100.0,
            max_rpm: 7500.0,
            surface_type: SurfaceType::Gravel,
            ..Default::default()
        })
    } else if t < 15.0 {
        // 12..15s: Snow stage - first controlled drift (~0.16 slip below deadzone), then heavy spin (~0.55)
        let speed = 20.0;
        let spin_ratio = if t < 13.5 { 0.16 } else { 0.55 };
        let ws = speed / (1.0 - spin_ratio);
        Some(CarTelemetry {
            timestamp_ms: ts_ms,
            speed_mps: speed,
            g_lat: 0.4,
            throttle: 0.88,
            wheel_speed_mps: [speed * 1.05, speed * 1.05, ws, ws],
            gear: 3,
            rpm: 6400.0,
            max_rpm: 7500.0,
            surface_type: SurfaceType::Snow,
            ..Default::default()
        })
    } else if t < 17.5 {
        // 15..17.5s: Watchdog dropout
        None
    } else {
        // 17.5..20s: Menu / pause gating even with non-zero brake/slip
        Some(CarTelemetry {
            timestamp_ms: ts_ms,
            speed_mps: 30.0,
            brake: 0.95,
            wheel_speed_mps: [10.0, 10.0, 12.0, 12.0],
            gear: 3,
            rpm: 4000.0,
            max_rpm: 7500.0,
            surface_type: SurfaceType::Asphalt,
            abs_active: true,
            is_paused_or_in_menu: true,
            ..Default::default()
        })
    }
}

fn sample_brake_lock(t: f32, ts_ms: u64) -> CarTelemetry {
    let p = (t / 8.0).clamp(0.0, 1.0);
    let speed = 35.0;
    let lock_slip = 0.75 * p;
    let front_ws = speed * (1.0 - lock_slip);
    let rear_ws = speed * (1.0 - lock_slip * 0.7);
    CarTelemetry {
        timestamp_ms: ts_ms,
        speed_mps: speed,
        g_lon: -1.1 * p,
        brake: 0.9,
        wheel_speed_mps: [front_ws, front_ws, rear_ws, rear_ws],
        gear: 3,
        rpm: 4500.0,
        max_rpm: 7500.0,
        surface_type: SurfaceType::Asphalt,
        abs_active: lock_slip > 0.12,
        ..Default::default()
    }
}

fn sample_gravel_spin(t: f32, ts_ms: u64) -> CarTelemetry {
    let p = (t / 8.0).clamp(0.0, 1.0);
    let speed = 22.0;
    let drive_slip = (0.75 * p).min(0.85);
    let rear_ws = speed / (1.0 - drive_slip);
    let front_ws = speed / (1.0 - drive_slip * 0.5);
    CarTelemetry {
        timestamp_ms: ts_ms,
        speed_mps: speed,
        g_lon: 0.5,
        throttle: 0.9,
        wheel_speed_mps: [front_ws, front_ws, rear_ws, rear_ws],
        susp_vel: [0.2, -0.2, 0.25, -0.25],
        gear: 2,
        rpm: 6200.0,
        max_rpm: 7500.0,
        surface_type: SurfaceType::Gravel,
        ..Default::default()
    }
}

fn sample_watchdog(t: f32, ts_ms: u64) -> Option<CarTelemetry> {
    if t < 2.5 {
        let speed = 28.0;
        Some(CarTelemetry {
            timestamp_ms: ts_ms,
            speed_mps: speed,
            throttle: 0.9,
            brake: 0.85,
            wheel_speed_mps: [speed * 0.4, speed * 0.4, speed * 1.6, speed * 1.6],
            gear: 3,
            rpm: 6000.0,
            max_rpm: 7500.0,
            surface_type: SurfaceType::Gravel,
            abs_active: true,
            ..Default::default()
        })
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_scenario_covers_dropout_and_menu() {
        let launch = SyntheticSource::sample_at(SyntheticScenario::Demo, 0.5).unwrap();
        assert_eq!(launch.surface_type, SurfaceType::Asphalt);
        assert_eq!(launch.gear, 1);

        let brake = SyntheticSource::sample_at(SyntheticScenario::Demo, 4.5).unwrap();
        assert!(brake.abs_active);
        assert!(brake.brake > 0.8);

        let gravel = SyntheticSource::sample_at(SyntheticScenario::Demo, 9.0).unwrap();
        assert_eq!(gravel.surface_type, SurfaceType::Gravel);

        let dropout = SyntheticSource::sample_at(SyntheticScenario::Demo, 16.0);
        assert!(dropout.is_none());

        let menu = SyntheticSource::sample_at(SyntheticScenario::Demo, 18.5).unwrap();
        assert!(menu.is_paused_or_in_menu);
    }
}

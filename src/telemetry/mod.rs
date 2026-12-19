pub mod ea_wrc;
pub mod ea_wrc_setup;
pub mod synthetic;
pub mod trcap;

use serde::{Deserialize, Serialize};

/// Track/road surface classification used to select rally-tuned haptic presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SurfaceType {
    #[default]
    Unknown,
    Asphalt,
    Gravel,
    Snow,
}

impl SurfaceType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Asphalt => "asphalt",
            Self::Gravel => "gravel",
            Self::Snow => "snow",
        }
    }
}

/// Canonical game-agnostic telemetry frame consumed by [`crate::engine::HapticEngine`].
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CarTelemetry {
    pub timestamp_ms: u64,
    pub speed_mps: f32,
    pub g_lat: f32,
    pub g_lon: f32,
    pub g_vert: f32,
    pub throttle: f32,
    pub brake: f32,
    pub clutch: f32,
    pub handbrake: f32,
    /// Wheel linear speeds in m/s: [FL, FR, RL, RR].
    pub wheel_speed_mps: [f32; 4],
    /// Suspension displacement in meters: [FL, FR, RL, RR].
    pub susp_pos: [f32; 4],
    /// Suspension velocity in m/s: [FL, FR, RL, RR].
    pub susp_vel: [f32; 4],
    /// Optional game-reported longitudinal wheel slip ratio: [FL, FR, RL, RR].
    pub wheel_slip: [Option<f32>; 4],
    /// Gear (-1 = Reverse, 0 = Neutral, 1+ = Forward).
    pub gear: i8,
    pub rpm: f32,
    pub max_rpm: f32,
    pub surface_type: SurfaceType,
    pub abs_active: bool,
    pub tc_active: bool,
    pub is_paused_or_in_menu: bool,
}

/// Output from polling a [`TelemetrySource`].
#[derive(Debug, Clone)]
pub enum TelemetryEvent {
    Frame(CarTelemetry),
    RawAndFrame {
        raw: Vec<u8>,
        frame: CarTelemetry,
    },
    None,
    Finished,
}

/// Common interface for live game adapters, synthetic generators, and `.trcap` replayers.
pub trait TelemetrySource {
    fn name(&self) -> &str;
    fn poll(&mut self) -> Result<TelemetryEvent, String>;
}

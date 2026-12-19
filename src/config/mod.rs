use crate::telemetry::SurfaceType;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputMode {
    /// Do not intervene; release gamepad rumble arbitration and sleep engine thread.
    Disabled,
    /// Keep native game grip rumble; overlay LT/RT impulse triggers only.
    #[default]
    TriggerOverlay,
    /// Drive all 4 motors (LowFreq, HighFreq, LeftTrigger, RightTrigger).
    FullTakeover,
}

impl OutputMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Disabled => "disabled",
            Self::TriggerOverlay => "trigger_overlay",
            Self::FullTakeover => "full_takeover",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OutputConfig {
    pub mode: OutputMode,
    pub reconnect_interval_ms: u64,
}

impl Default for OutputConfig {
    fn default() -> Self {
        Self {
            mode: OutputMode::TriggerOverlay,
            reconnect_interval_ms: 1000,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EngineConfig {
    pub tick_hz: u32,
    pub master_gain: f32,
    pub min_speed_mps: f32,
    pub watchdog_timeout_ms: f32,
    pub watchdog_release_ms: f32,
    pub shift_pulse_ms: f32,
    pub redline_rpm_ratio: f32,
    pub engine_rev_gain: f32,
    pub grip_low_gain: f32,
    pub grip_high_gain: f32,
    pub impact_gain: f32,
    pub impact_threshold_g: f32,
    pub roadside_obstacle_gain: f32,
    pub wall_scrape_gain: f32,
    pub default_surface: SurfaceType,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            tick_hz: 200,
            master_gain: 1.0,
            min_speed_mps: 2.0,
            watchdog_timeout_ms: 300.0,
            watchdog_release_ms: 40.0,
            shift_pulse_ms: 40.0,
            redline_rpm_ratio: 0.85,
            engine_rev_gain: 0.58,
            grip_low_gain: 0.85,
            grip_high_gain: 0.85,
            impact_gain: 1.0,
            impact_threshold_g: 0.62,
            roadside_obstacle_gain: 1.0,
            wall_scrape_gain: 1.0,
            default_surface: SurfaceType::Gravel,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LoggingConfig {
    pub enabled: bool,
    pub path: String,
}

impl Default for LoggingConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            path: "haptics.log".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SurfacePreset {
    pub brake_pedal_deadzone: f32,
    pub brake_slip_deadzone: f32,
    pub brake_slip_max: f32,
    pub brake_gamma: f32,
    pub abs_freq_hz: f32,
    pub abs_pulse_depth: f32,
    pub abs_active_floor: f32,
    pub lt_gain: f32,

    pub throttle_pedal_deadzone: f32,
    pub drive_slip_deadzone: f32,
    pub drive_slip_max: f32,
    pub drive_gamma: f32,
    pub grit_freq_hz: f32,
    pub grit_pulse_depth: f32,
    pub shift_pulse_gain: f32,
    pub rt_gain: f32,

    pub attack_ms: f32,
    pub release_ms: f32,

    pub road_base_gain: f32,
    pub road_grain_gain: f32,
    pub road_grain_spacing_m: f32,
    pub road_grain_min_hz: f32,
    pub road_grain_max_hz: f32,
    pub road_grain_sharpness: f32,
    pub road_susp_gain: f32,
    pub road_bump_threshold: f32,
    pub road_bump_gain: f32,
}

impl Default for SurfacePreset {
    fn default() -> Self {
        Self::gravel()
    }
}

impl SurfacePreset {
    pub fn asphalt() -> Self {
        Self {
            brake_pedal_deadzone: 0.05,
            brake_slip_deadzone: 0.16,
            brake_slip_max: 0.58,
            brake_gamma: 0.82,
            abs_freq_hz: 18.0,
            abs_pulse_depth: 0.80,
            abs_active_floor: 0.45,
            lt_gain: 1.00,
            throttle_pedal_deadzone: 0.06,
            drive_slip_deadzone: 0.10,
            drive_slip_max: 0.23,
            drive_gamma: 0.90,
            grit_freq_hz: 22.0,
            grit_pulse_depth: 0.50,
            shift_pulse_gain: 0.45,
            rt_gain: 0.95,
            attack_ms: 10.0,
            release_ms: 35.0,
            road_base_gain: 0.135,
            road_grain_gain: 0.035,
            road_grain_spacing_m: 0.45,
            road_grain_min_hz: 28.0,
            road_grain_max_hz: 60.0,
            road_grain_sharpness: 0.05,
            road_susp_gain: 0.18,
            road_bump_threshold: 0.28,
            road_bump_gain: 0.24,
        }
    }

    pub fn gravel() -> Self {
        Self {
            brake_pedal_deadzone: 0.05,
            brake_slip_deadzone: 0.17,
            brake_slip_max: 0.62,
            brake_gamma: 0.82,
            abs_freq_hz: 17.0,
            abs_pulse_depth: 0.78,
            abs_active_floor: 0.42,
            lt_gain: 0.94,
            throttle_pedal_deadzone: 0.06,
            drive_slip_deadzone: 0.13,
            drive_slip_max: 0.29,
            drive_gamma: 0.88,
            grit_freq_hz: 24.0,
            grit_pulse_depth: 0.68,
            shift_pulse_gain: 0.45,
            rt_gain: 0.92,
            attack_ms: 12.0,
            release_ms: 40.0,
            road_base_gain: 0.085,
            road_grain_gain: 0.34,
            road_grain_spacing_m: 1.35,
            road_grain_min_hz: 11.0,
            road_grain_max_hz: 26.0,
            road_grain_sharpness: 0.95,
            road_susp_gain: 0.34,
            road_bump_threshold: 0.42,
            road_bump_gain: 0.28,
        }
    }

    pub fn snow() -> Self {
        Self {
            brake_pedal_deadzone: 0.05,
            brake_slip_deadzone: 0.21,
            brake_slip_max: 0.64,
            brake_gamma: 0.88,
            abs_freq_hz: 16.0,
            abs_pulse_depth: 0.74,
            abs_active_floor: 0.38,
            lt_gain: 0.92,
            throttle_pedal_deadzone: 0.06,
            drive_slip_deadzone: 0.14,
            drive_slip_max: 0.32,
            drive_gamma: 0.90,
            grit_freq_hz: 20.0,
            grit_pulse_depth: 0.52,
            shift_pulse_gain: 0.40,
            rt_gain: 0.88,
            attack_ms: 14.0,
            release_ms: 45.0,
            road_base_gain: 0.105,
            road_grain_gain: 0.060,
            road_grain_spacing_m: 0.65,
            road_grain_min_hz: 22.0,
            road_grain_max_hz: 44.0,
            road_grain_sharpness: 0.08,
            road_susp_gain: 0.07,
            road_bump_threshold: 0.60,
            road_bump_gain: 0.20,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SurfacePresets {
    pub asphalt: SurfacePreset,
    pub gravel: SurfacePreset,
    pub snow: SurfacePreset,
}

impl Default for SurfacePresets {
    fn default() -> Self {
        Self {
            asphalt: SurfacePreset::asphalt(),
            gravel: SurfacePreset::gravel(),
            snow: SurfacePreset::snow(),
        }
    }
}

impl SurfacePresets {
    pub fn select(&self, surface: SurfaceType, fallback: SurfaceType) -> (&SurfacePreset, SurfaceType) {
        let resolved = match surface {
            SurfaceType::Unknown => match fallback {
                SurfaceType::Unknown => SurfaceType::Gravel,
                other => other,
            },
            other => other,
        };
        let preset = match resolved {
            SurfaceType::Asphalt => &self.asphalt,
            SurfaceType::Gravel | SurfaceType::Unknown => &self.gravel,
            SurfaceType::Snow => &self.snow,
        };
        (preset, resolved)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EaWrcConfig {
    pub bind_addr: String,
}

impl Default for EaWrcConfig {
    fn default() -> Self {
        Self {
            bind_addr: "127.0.0.1:20789".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TriggerOverlayProfile {
    pub master_gain: f32,
    pub lt_scale: f32,
    pub rt_scale: f32,
    pub engine_rev_gain: f32,
    pub redline_rpm_ratio: f32,
    pub shift_pulse_scale: f32,
    pub trigger_impact_gain: f32,
}

impl Default for TriggerOverlayProfile {
    fn default() -> Self {
        Self {
            master_gain: 1.0,
            lt_scale: 1.0,
            rt_scale: 1.0,
            engine_rev_gain: 0.58,
            redline_rpm_ratio: 0.85,
            shift_pulse_scale: 1.0,
            trigger_impact_gain: 1.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FullTakeoverProfile {
    pub master_gain: f32,
    pub lt_scale: f32,
    pub rt_scale: f32,
    pub grip_low_gain: f32,
    pub grip_high_gain: f32,
    pub road_texture_scale: f32,
    pub engine_rev_gain: f32,
    pub impact_gain: f32,
    pub roadside_obstacle_gain: f32,
    pub wall_scrape_gain: f32,
}

impl Default for FullTakeoverProfile {
    fn default() -> Self {
        Self {
            master_gain: 1.0,
            lt_scale: 1.0,
            rt_scale: 1.0,
            grip_low_gain: 0.85,
            grip_high_gain: 0.85,
            road_texture_scale: 1.0,
            engine_rev_gain: 0.58,
            impact_gain: 1.0,
            roadside_obstacle_gain: 1.0,
            wall_scrape_gain: 1.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ModeProfiles {
    pub trigger_overlay: TriggerOverlayProfile,
    pub full_takeover: FullTakeoverProfile,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct HapticsConfig {
    pub output: OutputConfig,
    pub engine: EngineConfig,
    pub logging: LoggingConfig,
    pub presets: SurfacePresets,
    pub ea_wrc: EaWrcConfig,
    pub profiles: ModeProfiles,
}

impl HapticsConfig {
    pub fn load_from_file(path: impl AsRef<Path>) -> Result<Self, String> {
        let path_ref = path.as_ref();
        let text = std::fs::read_to_string(path_ref)
            .map_err(|e| format!("Failed to read config {}: {e}", path_ref.display()))?;
        toml::from_str(&text)
            .map_err(|e| format!("Failed to parse TOML config {}: {e}", path_ref.display()))
    }

    pub fn save_to_file(&self, path: impl AsRef<Path>) -> Result<(), String> {
        let path_ref = path.as_ref();
        let text = toml::to_string_pretty(self)
            .map_err(|e| format!("Failed to serialize TOML config: {e}"))?;
        if let Some(parent) = path_ref.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|e| {
                    format!("Failed to create config dir {}: {e}", parent.display())
                })?;
            }
        }
        let tmp_path = path_ref.with_extension("toml.tmp");
        if std::fs::write(&tmp_path, &text).is_ok() {
            if std::fs::rename(&tmp_path, path_ref).is_ok() {
                return Ok(());
            }
            let _ = std::fs::remove_file(&tmp_path);
        }
        std::fs::write(path_ref, text)
            .map_err(|e| format!("Failed to write config {}: {e}", path_ref.display()))
    }

    pub fn effective_config_for_mode(&self, mode: OutputMode) -> HapticsConfig {
        let mut cfg = self.clone();
        cfg.output.mode = mode;
        match mode {
            OutputMode::Disabled => cfg,
            OutputMode::TriggerOverlay => {
                let p = &self.profiles.trigger_overlay;
                cfg.engine.master_gain = p.master_gain.clamp(0.0, 2.0);
                cfg.engine.engine_rev_gain = p.engine_rev_gain.clamp(0.0, 1.5);
                cfg.engine.redline_rpm_ratio = p.redline_rpm_ratio.clamp(0.70, 0.98);
                cfg.engine.impact_gain = p.trigger_impact_gain.clamp(0.0, 2.0);
                let lt_s = p.lt_scale.clamp(0.0, 2.0);
                let rt_s = p.rt_scale.clamp(0.0, 2.0);
                let shift_s = p.shift_pulse_scale.clamp(0.0, 2.0);
                for preset in [
                    &mut cfg.presets.asphalt,
                    &mut cfg.presets.gravel,
                    &mut cfg.presets.snow,
                ] {
                    preset.lt_gain *= lt_s;
                    preset.rt_gain *= rt_s;
                    preset.shift_pulse_gain *= shift_s;
                }
                cfg
            }
            OutputMode::FullTakeover => {
                let p = &self.profiles.full_takeover;
                cfg.engine.master_gain = p.master_gain.clamp(0.0, 2.0);
                cfg.engine.grip_low_gain = p.grip_low_gain.clamp(0.0, 2.0);
                cfg.engine.grip_high_gain = p.grip_high_gain.clamp(0.0, 2.0);
                cfg.engine.engine_rev_gain = p.engine_rev_gain.clamp(0.0, 1.5);
                cfg.engine.impact_gain = p.impact_gain.clamp(0.0, 2.0);
                cfg.engine.roadside_obstacle_gain = p.roadside_obstacle_gain.clamp(0.0, 2.0);
                cfg.engine.wall_scrape_gain = p.wall_scrape_gain.clamp(0.0, 2.0);
                let lt_s = p.lt_scale.clamp(0.0, 2.0);
                let rt_s = p.rt_scale.clamp(0.0, 2.0);
                let road_s = p.road_texture_scale.clamp(0.0, 2.0);
                for preset in [
                    &mut cfg.presets.asphalt,
                    &mut cfg.presets.gravel,
                    &mut cfg.presets.snow,
                ] {
                    preset.lt_gain *= lt_s;
                    preset.rt_gain *= rt_s;
                    preset.road_base_gain *= road_s;
                    preset.road_grain_gain *= road_s;
                    preset.road_susp_gain *= road_s;
                    preset.road_bump_gain *= road_s;
                }
                cfg
            }
        }
    }

    pub fn default_toml_string() -> String {
        DEFAULT_CONFIG_TOML.to_string()
    }
}

/// Polls a TOML config file's modified timestamp and reloads it automatically on change.
pub struct ConfigWatcher {
    path: PathBuf,
    last_modified: Option<SystemTime>,
    last_poll: Instant,
    poll_interval: Duration,
}

impl ConfigWatcher {
    pub fn new(path: impl AsRef<Path>) -> Self {
        let path_buf = path.as_ref().to_path_buf();
        let last_modified = std::fs::metadata(&path_buf).and_then(|m| m.modified()).ok();
        Self {
            path: path_buf,
            last_modified,
            last_poll: Instant::now(),
            poll_interval: Duration::from_millis(500),
        }
    }

    pub fn poll(&mut self) -> Option<Result<HapticsConfig, String>> {
        if self.last_poll.elapsed() < self.poll_interval {
            return None;
        }
        self.last_poll = Instant::now();

        let modified = match std::fs::metadata(&self.path).and_then(|m| m.modified()) {
            Ok(m) => m,
            Err(_) => return None,
        };

        if self.last_modified == Some(modified) {
            return None;
        }

        self.last_modified = Some(modified);
        Some(HapticsConfig::load_from_file(&self.path))
    }
}

const DEFAULT_CONFIG_TOML: &str = include_str!("../../config.default.toml");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_toml_parses_and_matches_defaults() {
        let parsed: HapticsConfig = toml::from_str(&HapticsConfig::default_toml_string()).unwrap();
        let def = HapticsConfig::default();

        assert_eq!(parsed, def);
    }

    #[test]
    fn partial_toml_fills_missing_fields_with_defaults() {
        let partial = r#"
[output]
mode = "full_takeover"

[presets.gravel]
rt_gain = 0.99
"#;
        let parsed: HapticsConfig = toml::from_str(partial).unwrap();
        assert_eq!(parsed.output.mode, OutputMode::FullTakeover);
        assert_eq!(parsed.output.reconnect_interval_ms, 1000);
        assert_eq!(parsed.engine.tick_hz, 200);
        assert_eq!(parsed.presets.gravel.rt_gain, 0.99);
        assert_eq!(parsed.presets.gravel.grit_freq_hz, 24.0);
        assert_eq!(parsed.presets.gravel.road_grain_sharpness, 0.95);
        assert_eq!(parsed.presets.snow.road_bump_threshold, 0.60);
        assert_eq!(parsed.presets.gravel.road_base_gain, 0.085);
        assert_eq!(parsed.presets.asphalt.road_grain_spacing_m, 0.45);
        assert_eq!(parsed.presets.asphalt.lt_gain, 1.00);
        assert_eq!(parsed.engine.redline_rpm_ratio, 0.85);
        assert_eq!(parsed.engine.impact_gain, 1.0);
        assert_eq!(parsed.engine.impact_threshold_g, 0.62);
        assert_eq!(parsed.engine.roadside_obstacle_gain, 1.0);
        assert_eq!(parsed.engine.wall_scrape_gain, 1.0);
        assert!(!parsed.logging.enabled);
        assert_eq!(parsed.logging.path, "haptics.log");
    }

    #[test]
    fn default_profiles_are_identity_for_both_active_modes() {
        let base = HapticsConfig::default();

        let overlay = base.effective_config_for_mode(OutputMode::TriggerOverlay);
        assert_eq!(overlay.output.mode, OutputMode::TriggerOverlay);
        assert_eq!(overlay.engine, base.engine);
        assert_eq!(overlay.presets, base.presets);

        let takeover = base.effective_config_for_mode(OutputMode::FullTakeover);
        assert_eq!(takeover.output.mode, OutputMode::FullTakeover);
        assert_eq!(takeover.engine, base.engine);
        assert_eq!(takeover.presets, base.presets);
    }

    #[test]
    fn mode_profiles_are_strictly_isolated() {
        let mut cfg = HapticsConfig::default();
        cfg.profiles.trigger_overlay.master_gain = 1.4;
        cfg.profiles.trigger_overlay.lt_scale = 0.7;
        cfg.profiles.trigger_overlay.redline_rpm_ratio = 0.90;
        cfg.profiles.trigger_overlay.shift_pulse_scale = 1.5;

        cfg.profiles.full_takeover.master_gain = 0.8;
        cfg.profiles.full_takeover.grip_low_gain = 1.1;
        cfg.profiles.full_takeover.road_texture_scale = 1.25;
        cfg.profiles.full_takeover.wall_scrape_gain = 0.3;

        let overlay = cfg.effective_config_for_mode(OutputMode::TriggerOverlay);
        assert_eq!(overlay.engine.master_gain, 1.4);
        assert_eq!(overlay.engine.redline_rpm_ratio, 0.90);
        assert_eq!(overlay.engine.grip_low_gain, cfg.engine.grip_low_gain);
        assert_eq!(overlay.engine.wall_scrape_gain, cfg.engine.wall_scrape_gain);
        assert!((overlay.presets.gravel.lt_gain - cfg.presets.gravel.lt_gain * 0.7).abs() < 1e-6);
        assert!((overlay.presets.gravel.shift_pulse_gain - cfg.presets.gravel.shift_pulse_gain * 1.5).abs() < 1e-6);
        assert_eq!(overlay.presets.gravel.road_grain_gain, cfg.presets.gravel.road_grain_gain);

        let takeover = cfg.effective_config_for_mode(OutputMode::FullTakeover);
        assert_eq!(takeover.engine.master_gain, 0.8);
        assert_eq!(takeover.engine.grip_low_gain, 1.1);
        assert_eq!(takeover.engine.wall_scrape_gain, 0.3);
        assert_eq!(takeover.engine.redline_rpm_ratio, cfg.engine.redline_rpm_ratio);
        assert_eq!(takeover.presets.gravel.lt_gain, cfg.presets.gravel.lt_gain);
        assert!((takeover.presets.gravel.road_grain_gain - cfg.presets.gravel.road_grain_gain * 1.25).abs() < 1e-6);
    }

    #[test]
    fn disabled_mode_parses_from_toml() {
        let toml_str = r#"
[output]
mode = "disabled"
"#;
        let parsed: HapticsConfig = toml::from_str(toml_str).unwrap();
        assert_eq!(parsed.output.mode, OutputMode::Disabled);
        assert_eq!(parsed.output.mode.as_str(), "disabled");
    }

    #[test]
    fn save_and_reload_config_roundtrip() {
        let mut cfg = HapticsConfig::default();
        cfg.output.mode = OutputMode::FullTakeover;
        cfg.profiles.trigger_overlay.lt_scale = 1.23;
        cfg.profiles.full_takeover.wall_scrape_gain = 0.45;

        let path = std::env::temp_dir().join(format!(
            "sim_trigger_haptics_roundtrip_{}.toml",
            std::process::id()
        ));
        cfg.save_to_file(&path).unwrap();
        let reloaded = HapticsConfig::load_from_file(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(reloaded, cfg);
    }
}

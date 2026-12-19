pub mod gameinput;

use crate::config::OutputMode;
use crate::engine::RumbleCommand;
use gameinput::{GameInputCtx, GameInputDevice, GAME_INPUT_ENABLE_BACKGROUND_INPUT_V2};
use std::time::{Duration, Instant};

/// Hardware-agnostic haptic output sink.
pub trait HapticOutput {
    fn send(&mut self, cmd: RumbleCommand);
    fn stop(&mut self);
    fn status_label(&self) -> String;
}

/// Filters/maps engine motor commands according to the active [`OutputMode`].
pub fn apply_output_mode(cmd: RumbleCommand, mode: OutputMode) -> RumbleCommand {
    let clamped = cmd.clamped();
    match mode {
        OutputMode::Disabled => RumbleCommand::ZERO,
        OutputMode::TriggerOverlay => RumbleCommand {
            low: 0.0,
            high: 0.0,
            left_trigger: clamped.left_trigger,
            right_trigger: clamped.right_trigger,
        },
        OutputMode::FullTakeover => clamped,
    }
}

pub const MOTOR_IDLE_THRESHOLD: f32 = 0.005;

/// Returns true when all four motor channels are effectively silent.
pub fn is_idle_command(cmd: RumbleCommand) -> bool {
    cmd.low < MOTOR_IDLE_THRESHOLD
        && cmd.high < MOTOR_IDLE_THRESHOLD
        && cmd.left_trigger < MOTOR_IDLE_THRESHOLD
        && cmd.right_trigger < MOTOR_IDLE_THRESHOLD
}

/// Hardware action resolved for a single engine tick after applying [`OutputMode`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum OutputAction {
    Send(RumbleCommand),
    ReleaseIdle,
    StayIdle,
}

/// Resolves whether to send an active command, release rumble arbitration once, or remain idle.
pub fn resolve_output_action(
    cmd: RumbleCommand,
    mode: OutputMode,
    is_idle: &mut bool,
) -> OutputAction {
    let effective = apply_output_mode(cmd, mode);
    if is_idle_command(effective) {
        if *is_idle {
            OutputAction::StayIdle
        } else {
            *is_idle = true;
            OutputAction::ReleaseIdle
        }
    } else {
        *is_idle = false;
        OutputAction::Send(effective)
    }
}

/// GameInput COM v0 output backend with automatic gamepad hot-plug reconnection.
pub struct GameInputOutput {
    ctx: GameInputCtx,
    device: Option<GameInputDevice>,
    device_label: String,
    supports_impulse_triggers: bool,
    mode: OutputMode,
    reconnect_interval: Duration,
    last_scan: Instant,
    last_status_check: Instant,
    is_idle: bool,
}

impl GameInputOutput {
    pub fn new(mode: OutputMode, reconnect_interval_ms: u64) -> Result<Self, String> {
        let ctx = GameInputCtx::new()?;
        ctx.set_focus_policy(GAME_INPUT_ENABLE_BACKGROUND_INPUT_V2);

        let reconnect_interval = Duration::from_millis(reconnect_interval_ms.max(200));
        let now = Instant::now();
        let mut out = Self {
            ctx,
            device: None,
            device_label: "disconnected".to_string(),
            supports_impulse_triggers: false,
            mode,
            reconnect_interval,
            last_scan: now - reconnect_interval,
            last_status_check: now,
            is_idle: true,
        };
        out.try_connect(true);
        Ok(out)
    }

    pub fn set_mode(&mut self, mode: OutputMode) {
        self.mode = mode;
    }

    pub fn is_connected(&self) -> bool {
        self.device.is_some()
    }

    pub fn supports_impulse_triggers(&self) -> bool {
        self.supports_impulse_triggers
    }

    fn try_connect(&mut self, initial: bool) {
        self.last_scan = Instant::now();
        let devs = match self.ctx.enumerate_gamepads() {
            Ok(d) => d,
            Err(e) => {
                if initial {
                    eprintln!("[output] Initial gamepad enumeration failed: {e}");
                }
                return;
            }
        };

        let mut fallback: Option<(GameInputDevice, String)> = None;
        for dev in devs {
            if let Some(info) = dev.info() {
                if info.supports_impulse_triggers() {
                    let label = info.short_label();
                    println!("\n[output] Connected impulse-trigger gamepad: {label}");
                    self.device_label = label;
                    self.supports_impulse_triggers = true;
                    self.device = Some(dev);
                    return;
                }
                if fallback.is_none() {
                    let label = info.short_label();
                    fallback = Some((dev, label));
                }
            }
        }

        if let Some((dev, label)) = fallback {
            println!("\n[output] Connected gamepad (no impulse triggers reported): {label}");
            self.device_label = format!("{label} [no-LT/RT]");
            self.supports_impulse_triggers = false;
            self.device = Some(dev);
        } else if initial {
            println!("[output] No gamepad connected yet; will auto-connect on hot-plug.");
        }
    }
}

impl HapticOutput for GameInputOutput {
    fn send(&mut self, cmd: RumbleCommand) {
        if let Some(dev) = self.device.as_ref() {
            if self.last_status_check.elapsed() >= Duration::from_millis(250) {
                self.last_status_check = Instant::now();
                if !dev.is_connected() {
                    println!("\n[output] Gamepad disconnected: {}", self.device_label);
                    self.device = None;
                    self.device_label = "disconnected".to_string();
                    self.supports_impulse_triggers = false;
                    self.is_idle = true;
                }
            }
        }

        if self.device.is_none() && self.last_scan.elapsed() >= self.reconnect_interval {
            self.try_connect(false);
        }

        if let Some(dev) = self.device.as_ref() {
            match resolve_output_action(cmd, self.mode, &mut self.is_idle) {
                OutputAction::Send(effective) => {
                    dev.set_rumble(
                        effective.low,
                        effective.high,
                        effective.left_trigger,
                        effective.right_trigger,
                    );
                }
                OutputAction::ReleaseIdle => {
                    dev.stop();
                }
                OutputAction::StayIdle => {}
            }
        }
    }

    fn stop(&mut self) {
        if let Some(dev) = self.device.as_ref() {
            dev.stop();
        }
        self.is_idle = true;
    }

    fn status_label(&self) -> String {
        self.device_label.clone()
    }
}

impl Drop for GameInputOutput {
    fn drop(&mut self) {
        self.stop();
    }
}

/// No-op output sink used by `--dry-run` and unit tests.
#[derive(Debug, Default)]
pub struct NullOutput {
    pub mode: OutputMode,
    pub last_cmd: RumbleCommand,
}

impl NullOutput {
    pub fn new(mode: OutputMode) -> Self {
        Self {
            mode,
            last_cmd: RumbleCommand::ZERO,
        }
    }
}

impl HapticOutput for NullOutput {
    fn send(&mut self, cmd: RumbleCommand) {
        self.last_cmd = apply_output_mode(cmd, self.mode);
    }

    fn stop(&mut self) {
        self.last_cmd = RumbleCommand::ZERO;
    }

    fn status_label(&self) -> String {
        "dry-run".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trigger_overlay_zeroes_grip_motors_and_preserves_triggers() {
        let cmd = RumbleCommand {
            low: 0.75,
            high: 0.60,
            left_trigger: 0.45,
            right_trigger: 0.80,
        };
        let filtered = apply_output_mode(cmd, OutputMode::TriggerOverlay);
        assert_eq!(filtered.low, 0.0);
        assert_eq!(filtered.high, 0.0);
        assert_eq!(filtered.left_trigger, 0.45);
        assert_eq!(filtered.right_trigger, 0.80);
    }

    #[test]
    fn full_takeover_preserves_all_four_motors_clamped() {
        let cmd = RumbleCommand {
            low: 0.75,
            high: 1.25,
            left_trigger: -0.1,
            right_trigger: 0.80,
        };
        let filtered = apply_output_mode(cmd, OutputMode::FullTakeover);
        assert_eq!(filtered.low, 0.75);
        assert_eq!(filtered.high, 1.0);
        assert_eq!(filtered.left_trigger, 0.0);
        assert_eq!(filtered.right_trigger, 0.80);
    }

    #[test]
    fn trigger_overlay_releases_idle_once_when_triggers_zero_despite_nonzero_grips() {
        let mut is_idle = false;
        let grips_only = RumbleCommand {
            low: 0.40,
            high: 0.25,
            left_trigger: 0.0,
            right_trigger: 0.0,
        };
        assert_eq!(
            resolve_output_action(grips_only, OutputMode::TriggerOverlay, &mut is_idle),
            OutputAction::ReleaseIdle
        );
        assert!(is_idle);

        assert_eq!(
            resolve_output_action(grips_only, OutputMode::TriggerOverlay, &mut is_idle),
            OutputAction::StayIdle
        );
        assert!(is_idle);

        let with_lt = RumbleCommand {
            low: 0.40,
            high: 0.25,
            left_trigger: 0.55,
            right_trigger: 0.0,
        };
        assert_eq!(
            resolve_output_action(with_lt, OutputMode::TriggerOverlay, &mut is_idle),
            OutputAction::Send(RumbleCommand {
                low: 0.0,
                high: 0.0,
                left_trigger: 0.55,
                right_trigger: 0.0,
            })
        );
        assert!(!is_idle);
    }

    #[test]
    fn full_takeover_sends_grip_only_commands_without_releasing_idle() {
        let mut is_idle = true;
        let grips_only = RumbleCommand {
            low: 0.35,
            high: 0.0,
            left_trigger: 0.0,
            right_trigger: 0.0,
        };
        assert_eq!(
            resolve_output_action(grips_only, OutputMode::FullTakeover, &mut is_idle),
            OutputAction::Send(grips_only)
        );
        assert!(!is_idle);
    }

    #[test]
    fn disabled_mode_always_zeroes_and_releases_idle_once() {
        let cmd = RumbleCommand {
            low: 0.80,
            high: 0.65,
            left_trigger: 0.90,
            right_trigger: 0.70,
        };
        assert_eq!(apply_output_mode(cmd, OutputMode::Disabled), RumbleCommand::ZERO);

        let mut is_idle = false;
        assert_eq!(
            resolve_output_action(cmd, OutputMode::Disabled, &mut is_idle),
            OutputAction::ReleaseIdle
        );
        assert!(is_idle);
        assert_eq!(
            resolve_output_action(cmd, OutputMode::Disabled, &mut is_idle),
            OutputAction::StayIdle
        );
        assert!(is_idle);
    }
}

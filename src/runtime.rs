use crate::config::{HapticsConfig, LoggingConfig, OutputMode};
use crate::engine::{HapticEngine, RumbleCommand};
use crate::logging::RunLogger;
use crate::output::gameinput::HighResTimerGuard;
use crate::output::{apply_output_mode, GameInputOutput, HapticOutput};
use crate::telemetry::ea_wrc::EaWrcSource;
use crate::telemetry::{SurfaceType, TelemetryEvent, TelemetrySource};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct RuntimeSnapshot {
    pub mode: OutputMode,
    pub active_running: bool,
    pub device_connected: bool,
    pub device_impulse_triggers: bool,
    pub device_label: String,
    pub bind_addr: String,
    pub watchdog_active: bool,
    pub gated: bool,
    pub surface: SurfaceType,
    pub speed_kmh: f32,
    pub gear: i8,
    pub rpm: f32,
    pub max_rpm: f32,
    pub effective: RumbleCommand,
    pub frames_ingested: u64,
    pub last_error: Option<String>,
}

impl Default for RuntimeSnapshot {
    fn default() -> Self {
        Self {
            mode: OutputMode::Disabled,
            active_running: false,
            device_connected: false,
            device_impulse_triggers: false,
            device_label: "不介入（已释放手柄）".to_string(),
            bind_addr: "127.0.0.1:20789".to_string(),
            watchdog_active: true,
            gated: true,
            surface: SurfaceType::Unknown,
            speed_kmh: 0.0,
            gear: 0,
            rpm: 0.0,
            max_rpm: 0.0,
            effective: RumbleCommand::ZERO,
            frames_ingested: 0,
            last_error: None,
        }
    }
}

/// Resolves the effective log file path relative to `base_dir` (the executable directory).
pub fn resolve_log_path(base_dir: &Path, logging: &LoggingConfig) -> Option<PathBuf> {
    if !logging.enabled {
        return None;
    }
    let raw = logging.path.trim();
    let effective = if raw.is_empty() { "haptics.log" } else { raw };
    let p = Path::new(effective);
    if p.is_absolute() {
        Some(p.to_path_buf())
    } else {
        Some(base_dir.join(p))
    }
}

struct SharedControl {
    config: HapticsConfig,
    generation: u64,
}

struct SharedState {
    base_dir: PathBuf,
    control: (Mutex<SharedControl>, Condvar),
    generation: AtomicU64,
    gui_visible: AtomicBool,
    shutdown: AtomicBool,
    snapshot: Mutex<RuntimeSnapshot>,
}

impl SharedState {
    fn read_control(&self) -> (HapticsConfig, u64) {
        let guard = self.control.0.lock().unwrap_or_else(|e| e.into_inner());
        (guard.config.clone(), guard.generation)
    }

    fn write_snapshot(&self, snap: RuntimeSnapshot) {
        let mut guard = self.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        *guard = snap;
    }

    fn wait_while_disabled(&self) {
        let (lock, cvar) = &self.control;
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        while !self.shutdown.load(Ordering::Acquire)
            && guard.config.output.mode == OutputMode::Disabled
        {
            guard = cvar.wait(guard).unwrap_or_else(|e| e.into_inner());
        }
    }

    fn wait_retry(&self, observed_gen: u64, duration: Duration) {
        let (lock, cvar) = &self.control;
        let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        if self.shutdown.load(Ordering::Acquire) || guard.generation != observed_gen {
            return;
        }
        let _ = cvar.wait_timeout(guard, duration);
    }
}

pub struct RuntimeController {
    shared: Arc<SharedState>,
    worker: Option<JoinHandle<()>>,
}

impl RuntimeController {
    pub fn start(initial_config: HapticsConfig, base_dir: PathBuf) -> Self {
        let initial_mode = initial_config.output.mode;
        let initial_bind = initial_config.ea_wrc.bind_addr.clone();
        let initial_snap = RuntimeSnapshot {
            mode: initial_mode,
            bind_addr: initial_bind,
            device_label: if initial_mode == OutputMode::Disabled {
                "不介入（已释放手柄）".to_string()
            } else {
                "正在初始化...".to_string()
            },
            ..RuntimeSnapshot::default()
        };

        let shared = Arc::new(SharedState {
            base_dir,
            control: (
                Mutex::new(SharedControl {
                    config: initial_config,
                    generation: 1,
                }),
                Condvar::new(),
            ),
            generation: AtomicU64::new(1),
            gui_visible: AtomicBool::new(true),
            shutdown: AtomicBool::new(false),
            snapshot: Mutex::new(initial_snap),
        });

        let thread_shared = Arc::clone(&shared);
        let worker = thread::Builder::new()
            .name("haptics-runtime".to_string())
            .spawn(move || worker_main(thread_shared))
            .ok();

        Self { shared, worker }
    }

    pub fn update_config(&self, config: HapticsConfig) {
        let (lock, cvar) = &self.shared.control;
        {
            let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
            guard.config = config;
            guard.generation = guard.generation.wrapping_add(1);
            self.shared
                .generation
                .store(guard.generation, Ordering::Release);
        }
        cvar.notify_all();
    }

    pub fn set_gui_visible(&self, visible: bool) {
        self.shared.gui_visible.store(visible, Ordering::Release);
    }

    pub fn snapshot(&self) -> RuntimeSnapshot {
        self.shared
            .snapshot
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn shutdown(&mut self) {
        self.shared.shutdown.store(true, Ordering::Release);
        self.shared.control.1.notify_all();
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for RuntimeController {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn open_logger(path: Option<&Path>) -> (RunLogger, Option<String>) {
    match RunLogger::new(path) {
        Ok(l) => (l, None),
        Err(err) => (
            RunLogger::new(None).expect("disabled logger cannot fail"),
            Some(err),
        ),
    }
}

fn worker_main(shared: Arc<SharedState>) {
    while !shared.shutdown.load(Ordering::Acquire) {
        let (cfg, observed_gen) = shared.read_control();
        let mode = cfg.output.mode;

        if mode == OutputMode::Disabled {
            shared.write_snapshot(RuntimeSnapshot {
                mode: OutputMode::Disabled,
                active_running: false,
                device_connected: false,
                device_impulse_triggers: false,
                device_label: "不介入（已释放手柄）".to_string(),
                bind_addr: cfg.ea_wrc.bind_addr.clone(),
                watchdog_active: true,
                gated: true,
                surface: SurfaceType::Unknown,
                speed_kmh: 0.0,
                gear: 0,
                rpm: 0.0,
                max_rpm: 0.0,
                effective: RumbleCommand::ZERO,
                frames_ingested: 0,
                last_error: None,
            });
            shared.wait_while_disabled();
            continue;
        }

        let bind_addr = cfg.ea_wrc.bind_addr.clone();
        let mut source = match EaWrcSource::bind(&bind_addr) {
            Ok(s) => s,
            Err(err) => {
                shared.write_snapshot(RuntimeSnapshot {
                    mode,
                    active_running: false,
                    device_label: "等待遥测端口恢复".to_string(),
                    bind_addr,
                    last_error: Some(err),
                    ..RuntimeSnapshot::default()
                });
                shared.wait_retry(observed_gen, Duration::from_secs(1));
                continue;
            }
        };

        let mut output = match GameInputOutput::new(mode, cfg.output.reconnect_interval_ms) {
            Ok(o) => o,
            Err(err) => {
                shared.write_snapshot(RuntimeSnapshot {
                    mode,
                    active_running: false,
                    device_label: "GameInput 初始化失败".to_string(),
                    bind_addr,
                    last_error: Some(err),
                    ..RuntimeSnapshot::default()
                });
                shared.wait_retry(observed_gen, Duration::from_secs(1));
                continue;
            }
        };

        let _timer_guard = HighResTimerGuard::new(1);
        let mut active_mode = mode;
        let mut active_bind = bind_addr;
        let mut last_gen = observed_gen;
        let mut tick_hz = cfg.engine.tick_hz.clamp(60, 500);
        let mut tick_dt_s = 1.0 / tick_hz as f32;
        let mut tick_period = Duration::from_secs_f64(1.0 / tick_hz as f64);
        let mut engine = HapticEngine::new(cfg.effective_config_for_mode(active_mode));

        let mut active_log_path = resolve_log_path(&shared.base_dir, &cfg.logging);
        let (mut logger, mut log_error) = open_logger(active_log_path.as_deref());
        if logger.is_enabled() {
            let banner = format!(
                "[engine] ver={} | mode={} | bind={} | output={}",
                env!("CARGO_PKG_VERSION"),
                active_mode.as_str(),
                active_bind,
                output.status_label()
            );
            logger.log_event(&banner);
        }

        let mut next_tick = Instant::now();
        let mut last_snap_push = Instant::now() - Duration::from_millis(100);
        let mut last_log_sample = Instant::now();
        let mut last_10hz_sample = Instant::now();
        let mut prev_watchdog = true;
        let mut frames_ingested: u64 = 0;
        let mut ticks_run: u64 = 0;

        while !shared.shutdown.load(Ordering::Acquire) {
            let current_gen = shared.generation.load(Ordering::Acquire);
            if current_gen != last_gen {
                let (new_cfg, fetched_gen) = shared.read_control();
                last_gen = fetched_gen;
                if new_cfg.output.mode == OutputMode::Disabled {
                    break;
                }
                if new_cfg.ea_wrc.bind_addr != active_bind {
                    break;
                }
                active_mode = new_cfg.output.mode;
                active_bind = new_cfg.ea_wrc.bind_addr.clone();
                tick_hz = new_cfg.engine.tick_hz.clamp(60, 500);
                tick_dt_s = 1.0 / tick_hz as f32;
                tick_period = Duration::from_secs_f64(1.0 / tick_hz as f64);
                output.set_mode(active_mode);
                engine.update_config(new_cfg.effective_config_for_mode(active_mode));

                let new_log_path = resolve_log_path(&shared.base_dir, &new_cfg.logging);
                if new_log_path != active_log_path {
                    if logger.is_enabled() {
                        let _ = logger.finish_and_format_summary(frames_ingested, ticks_run);
                    }
                    let (new_logger, new_err) = open_logger(new_log_path.as_deref());
                    logger = new_logger;
                    log_error = new_err;
                    active_log_path = new_log_path;
                    if logger.is_enabled() {
                        let msg = format!(
                            "[log] Logging enabled (ver={} | mode={} | output={})",
                            env!("CARGO_PKG_VERSION"),
                            active_mode.as_str(),
                            output.status_label()
                        );
                        logger.log_event(&msg);
                        last_log_sample = Instant::now();
                        last_10hz_sample = Instant::now();
                    }
                }

                last_snap_push = Instant::now() - Duration::from_millis(100);
            }

            let mut poll_error: Option<String> = None;
            match source.poll() {
                Ok(TelemetryEvent::Frame(frame)) => {
                    frames_ingested += 1;
                    engine.ingest(frame);
                }
                Ok(TelemetryEvent::RawAndFrame { raw: _, frame }) => {
                    frames_ingested += 1;
                    engine.ingest(frame);
                }
                Ok(TelemetryEvent::None) => {}
                Ok(TelemetryEvent::Finished) => break,
                Err(err) => {
                    poll_error = Some(err);
                }
            }

            let snap = engine.tick(tick_dt_s);
            let effective = apply_output_mode(snap.output, active_mode);
            output.send(snap.output);
            ticks_run += 1;

            if logger.is_enabled() {
                if let Some(ev) = snap.impact_event {
                    logger.log_impact(ev);
                }
                if snap.watchdog_active != prev_watchdog {
                    if snap.watchdog_active {
                        if frames_ingested > 0 {
                            logger.log_event("[watchdog] Telemetry timeout; zeroing motors.");
                        }
                    } else {
                        logger.log_event("[watchdog] Telemetry stream active.");
                    }
                    prev_watchdog = snap.watchdog_active;
                }
                if last_log_sample.elapsed() >= Duration::from_millis(500) {
                    last_log_sample = Instant::now();
                    logger.log_sample(&snap, effective);
                }
                if last_10hz_sample.elapsed() >= Duration::from_millis(100) {
                    last_10hz_sample = Instant::now();
                    logger.record_10hz_sample(&snap, effective);
                }
            } else {
                prev_watchdog = snap.watchdog_active;
            }

            let combined_error = poll_error.clone().or_else(|| log_error.clone());
            if shared.gui_visible.load(Ordering::Relaxed)
                && last_snap_push.elapsed() >= Duration::from_millis(100)
            {
                last_snap_push = Instant::now();
                shared.write_snapshot(RuntimeSnapshot {
                    mode: active_mode,
                    active_running: true,
                    device_connected: output.is_connected(),
                    device_impulse_triggers: output.supports_impulse_triggers(),
                    device_label: output.status_label(),
                    bind_addr: active_bind.clone(),
                    watchdog_active: snap.watchdog_active,
                    gated: snap.gated,
                    surface: snap.active_surface,
                    speed_kmh: (snap.frame.speed_mps * 3.6).max(0.0),
                    gear: snap.frame.gear,
                    rpm: snap.frame.rpm,
                    max_rpm: snap.frame.max_rpm,
                    effective,
                    frames_ingested,
                    last_error: combined_error,
                });
            }

            if poll_error.is_some() {
                output.stop();
                if logger.is_enabled() {
                    let _ = logger.finish_and_format_summary(frames_ingested, ticks_run);
                }
                shared.wait_retry(last_gen, Duration::from_secs(1));
                break;
            }

            next_tick += tick_period;
            let now = Instant::now();
            if next_tick > now {
                thread::sleep(next_tick - now);
            } else if now.duration_since(next_tick) > tick_period * 4 {
                next_tick = now;
            }
        }

        output.stop();
        if logger.is_enabled() {
            let _ = logger.finish_and_format_summary(frames_ingested, ticks_run);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_mode_starts_idle_and_shuts_down_cleanly() {
        let mut cfg = HapticsConfig::default();
        cfg.output.mode = OutputMode::Disabled;

        let mut rt = RuntimeController::start(cfg, std::env::temp_dir());
        thread::sleep(Duration::from_millis(30));
        let snap = rt.snapshot();
        assert_eq!(snap.mode, OutputMode::Disabled);
        assert!(!snap.active_running);
        assert!(!snap.device_connected);
        assert_eq!(snap.effective, RumbleCommand::ZERO);

        rt.shutdown();
    }

    #[test]
    fn resolve_log_path_handles_disabled_relative_and_absolute() {
        let base = Path::new(r"C:\Apps\EAWRC");
        let disabled = LoggingConfig {
            enabled: false,
            path: "haptics.log".to_string(),
        };
        assert_eq!(resolve_log_path(base, &disabled), None);

        let relative = LoggingConfig {
            enabled: true,
            path: "haptics.log".to_string(),
        };
        assert_eq!(
            resolve_log_path(base, &relative),
            Some(base.join("haptics.log"))
        );

        let empty = LoggingConfig {
            enabled: true,
            path: "   ".to_string(),
        };
        assert_eq!(
            resolve_log_path(base, &empty),
            Some(base.join("haptics.log"))
        );

        let abs_path = std::env::temp_dir().join("custom_haptics.log");
        let absolute = LoggingConfig {
            enabled: true,
            path: abs_path.to_string_lossy().to_string(),
        };
        assert_eq!(resolve_log_path(base, &absolute), Some(abs_path));
    }
}

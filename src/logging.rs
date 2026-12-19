use crate::engine::{EngineSnapshot, ImpactEvent, RumbleCommand};
use crate::telemetry::SurfaceType;
use std::fmt::Write as _;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Default)]
struct SurfaceStats {
    low: Vec<f32>,
    high: Vec<f32>,
    lt: Vec<f32>,
    rt: Vec<f32>,
}

impl SurfaceStats {
    fn push(&mut self, l: f32, h: f32, lt: f32, rt: f32) {
        self.low.push(l);
        self.high.push(h);
        self.lt.push(lt);
        self.rt.push(rt);
    }

    fn count(&self) -> usize {
        self.low.len()
    }

    fn fmt_channel(values: &[f32]) -> String {
        if values.is_empty() {
            return "n/a".to_string();
        }
        let mut sorted: Vec<f32> = values.iter().copied().collect();
        sorted.sort_by(|a, b| a.total_cmp(b));
        let p50 = sorted[((sorted.len() - 1) as f32 * 0.50).round() as usize];
        let p90 = sorted[((sorted.len() - 1) as f32 * 0.90).round() as usize];
        let max = *sorted.last().unwrap_or(&0.0);
        let active = sorted.iter().filter(|&&v| v > 0.005).count();
        let active_pct = (active as f32 / sorted.len() as f32) * 100.0;
        format!("p50={p50:.2} p90={p90:.2} max={max:.2} ({active_pct:.0}%)")
    }

    fn format_line(&self, name: &str) -> String {
        format!(
            "  [{name:<7}] n={:<4} | L: {} | H: {} | LT: {} | RT: {}",
            self.count(),
            Self::fmt_channel(&self.low),
            Self::fmt_channel(&self.high),
            Self::fmt_channel(&self.lt),
            Self::fmt_channel(&self.rt),
        )
    }
}

struct RecordedImpact {
    elapsed_s: f32,
    event: ImpactEvent,
}

#[derive(Default)]
struct RunStats {
    asphalt: SurfaceStats,
    gravel: SurfaceStats,
    snow: SurfaceStats,
    total_impacts: u64,
    top_impacts: Vec<RecordedImpact>,
}

impl RunStats {
    fn record_sample(&mut self, snap: &EngineSnapshot, effective: RumbleCommand) {
        if snap.watchdog_active || snap.gated {
            return;
        }
        let bucket = match snap.active_surface {
            SurfaceType::Asphalt => &mut self.asphalt,
            SurfaceType::Gravel | SurfaceType::Unknown => &mut self.gravel,
            SurfaceType::Snow => &mut self.snow,
        };
        bucket.push(
            effective.low,
            effective.high,
            effective.left_trigger,
            effective.right_trigger,
        );
    }

    fn record_impact(&mut self, elapsed_s: f32, event: ImpactEvent) {
        self.total_impacts += 1;
        self.top_impacts.push(RecordedImpact { elapsed_s, event });
        self.top_impacts
            .sort_by(|a, b| b.event.strength.total_cmp(&a.event.strength));
        self.top_impacts.truncate(5);
    }

    fn format_summary(&self, elapsed_s: f32, frames: u64, ticks: u64) -> String {
        let mut out = String::new();
        let _ = writeln!(
            out,
            "=== Session Summary ({elapsed_s:.1}s | frames={frames} | ticks={ticks} | impacts={}) ===",
            self.total_impacts
        );
        for (name, stats) in [
            ("asphalt", &self.asphalt),
            ("gravel", &self.gravel),
            ("snow", &self.snow),
        ] {
            if stats.count() > 0 {
                let _ = writeln!(out, "{}", stats.format_line(name));
            }
        }
        if !self.top_impacts.is_empty() {
            let _ = writeln!(out, "  Top impacts:");
            for item in &self.top_impacts {
                let ev = item.event;
                let _ = writeln!(
                    out,
                    "    +{:6.2}s | {:<7} | v={:4.1}m/s | shock={:.2}g drop={:.2}g | str={:.2}",
                    item.elapsed_s,
                    ev.surface.as_str(),
                    ev.speed_mps,
                    ev.shock_g,
                    ev.speed_drop_g,
                    ev.strength
                );
            }
        }
        out
    }
}

/// Optional structured session logger + always-on lightweight exit statistics collector.
pub struct RunLogger {
    file: Option<BufWriter<File>>,
    path: Option<PathBuf>,
    start: Instant,
    stats: RunStats,
}

impl RunLogger {
    pub fn new(path: Option<&Path>) -> Result<Self, String> {
        let (file, path_buf) = match path {
            Some(p) => {
                if let Some(parent) = p.parent() {
                    if !parent.as_os_str().is_empty() {
                        std::fs::create_dir_all(parent)
                            .map_err(|e| format!("Failed to create log directory: {e}"))?;
                    }
                }
                let f = File::create(p)
                    .map_err(|e| format!("Failed to create log file {}: {e}", p.display()))?;
                (Some(BufWriter::new(f)), Some(p.to_path_buf()))
            }
            None => (None, None),
        };

        Ok(Self {
            file,
            path: path_buf,
            start: Instant::now(),
            stats: RunStats::default(),
        })
    }

    pub fn is_enabled(&self) -> bool {
        self.file.is_some()
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    fn format_timestamp(&self) -> String {
        let secs = self.start.elapsed().as_secs_f32();
        let mins = (secs / 60.0).floor() as u32;
        let rem = secs - (mins as f32 * 60.0);
        format!("[+{mins:02}:{rem:05.2}]")
    }

    pub fn log_event(&mut self, msg: &str) {
        let ts = self.format_timestamp();
        if let Some(w) = self.file.as_mut() {
            let _ = writeln!(w, "{ts} {msg}");
        }
    }

    pub fn log_sample(&mut self, snap: &EngineSnapshot, effective: RumbleCommand) {
        if self.file.is_none() {
            return;
        }
        let ts = self.format_timestamp();
        let state = if snap.watchdog_active {
            "WDG "
        } else if snap.gated {
            "GATE"
        } else {
            "ACTV"
        };
        let rpm_pct = if snap.frame.max_rpm > 500.0 {
            (snap.frame.rpm / snap.frame.max_rpm) * 100.0
        } else {
            0.0
        };
        if let Some(w) = self.file.as_mut() {
            let _ = writeln!(
                w,
                "{ts} [{state}] {:<7} v={:5.1}m/s G={:>2} rpm={:3.0}% bS={:.2} dS={:.2} | LT={:.2} RT={:.2} L={:.2} H={:.2}",
                snap.active_surface.as_str(),
                snap.frame.speed_mps,
                snap.frame.gear,
                rpm_pct,
                snap.brake_slip,
                snap.drive_slip,
                effective.left_trigger,
                effective.right_trigger,
                effective.low,
                effective.high
            );
        }
    }

    pub fn log_impact(&mut self, event: ImpactEvent) -> String {
        let elapsed_s = self.start.elapsed().as_secs_f32();
        self.stats.record_impact(elapsed_s, event);
        let msg = format!(
            "[impact] {:<7} v={:4.1}m/s shock={:.2}g drop={:.2}g str={:.2}",
            event.surface.as_str(),
            event.speed_mps,
            event.shock_g,
            event.speed_drop_g,
            event.strength
        );
        self.log_event(&msg);
        msg
    }

    pub fn record_10hz_sample(&mut self, snap: &EngineSnapshot, effective: RumbleCommand) {
        self.stats.record_sample(snap, effective);
    }

    pub fn finish_and_format_summary(
        &mut self,
        frames: u64,
        ticks: u64,
    ) -> Result<String, String> {
        let elapsed_s = self.start.elapsed().as_secs_f32();
        let summary = self.stats.format_summary(elapsed_s, frames, ticks);
        if let Some(w) = self.file.as_mut() {
            let _ = write!(w, "\n{summary}");
            w.flush()
                .map_err(|e| format!("Failed to flush log file: {e}"))?;
        }
        Ok(summary)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::OutputMode;
    use crate::output::apply_output_mode;
    use crate::telemetry::CarTelemetry;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn logger_disabled_writes_no_file_and_still_summarizes() {
        let mut logger = RunLogger::new(None).unwrap();
        assert!(!logger.is_enabled());
        let snap = EngineSnapshot {
            frame: CarTelemetry::default(),
            brake_slip: 0.0,
            drive_slip: 0.0,
            active_surface: SurfaceType::Snow,
            watchdog_active: false,
            gated: false,
            output: RumbleCommand {
                low: 0.0,
                high: 0.05,
                left_trigger: 0.0,
                right_trigger: 0.4,
            },
            impact_event: None,
        };
        logger.record_10hz_sample(&snap, snap.output);
        let summary = logger.finish_and_format_summary(10, 20).unwrap();
        assert!(summary.contains("[snow"));
    }

    #[test]
    fn logger_records_effective_trigger_overlay_output_as_zero_grips() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("sim_trigger_haptics_eff_{nanos}.log"));
        let snap = EngineSnapshot {
            frame: CarTelemetry::default(),
            brake_slip: 0.25,
            drive_slip: 0.15,
            active_surface: SurfaceType::Gravel,
            watchdog_active: false,
            gated: false,
            output: RumbleCommand {
                low: 0.42,
                high: 0.31,
                left_trigger: 0.50,
                right_trigger: 0.65,
            },
            impact_event: None,
        };
        let effective = apply_output_mode(snap.output, OutputMode::TriggerOverlay);
        {
            let mut logger = RunLogger::new(Some(&path)).unwrap();
            logger.log_sample(&snap, effective);
            logger.record_10hz_sample(&snap, effective);
            let summary = logger.finish_and_format_summary(1, 1).unwrap();
            assert!(
                summary.contains(
                    "L: p50=0.00 p90=0.00 max=0.00 (0%) | H: p50=0.00 p90=0.00 max=0.00 (0%)"
                ),
                "unexpected summary: {summary}"
            );
        }
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            text.contains("LT=0.50 RT=0.65 L=0.00 H=0.00"),
            "unexpected log text: {text}"
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn logger_enabled_writes_events_impacts_and_summary() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("sim_trigger_haptics_{nanos}.log"));
        {
            let mut logger = RunLogger::new(Some(&path)).unwrap();
            assert!(logger.is_enabled());
            logger.log_event("engine started");
            let msg = logger.log_impact(ImpactEvent {
                shock_g: 1.8,
                speed_drop_g: 4.5,
                strength: 0.92,
                speed_mps: 0.5,
                surface: SurfaceType::Snow,
            });
            assert!(msg.contains("shock=1.80g"));
            let _ = logger.finish_and_format_summary(5, 10).unwrap();
        }
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("engine started"));
        assert!(text.contains("[impact] snow"));
        assert!(text.contains("Session Summary"));
        let _ = std::fs::remove_file(&path);
    }
}

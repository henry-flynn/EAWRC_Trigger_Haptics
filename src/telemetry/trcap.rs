use crate::telemetry::{CarTelemetry, TelemetryEvent, TelemetrySource};
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::Path;
use std::time::{Duration, Instant};

const MAGIC: &[u8; 8] = b"TRCAP001";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum PayloadKind {
    CanonicalJson = 0,
    RawUdp = 1,
}

impl TryFrom<u8> for PayloadKind {
    type Error = String;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::CanonicalJson),
            1 => Ok(Self::RawUdp),
            other => Err(format!("Unknown TRCAP payload kind: {other}")),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrcapHeader {
    pub game_id: u16,
    pub payload_kind: PayloadKind,
    pub metadata: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrcapRecord {
    pub rel_time_us: u64,
    pub payload: Vec<u8>,
}

/// Writes timestamped telemetry frames or raw UDP packets into a `.trcap` capture file.
pub struct TrcapWriter {
    writer: BufWriter<File>,
    payload_kind: PayloadKind,
    start: Instant,
    record_count: u64,
}

impl TrcapWriter {
    pub fn create_canonical(
        path: impl AsRef<Path>,
        game_id: u16,
        metadata: &str,
    ) -> Result<Self, String> {
        Self::create(path, game_id, PayloadKind::CanonicalJson, metadata)
    }

    pub fn create_raw(
        path: impl AsRef<Path>,
        game_id: u16,
        metadata: &str,
    ) -> Result<Self, String> {
        Self::create(path, game_id, PayloadKind::RawUdp, metadata)
    }

    fn create(
        path: impl AsRef<Path>,
        game_id: u16,
        payload_kind: PayloadKind,
        metadata: &str,
    ) -> Result<Self, String> {
        let path_ref = path.as_ref();
        if let Some(parent) = path_ref.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("Failed to create capture directory: {e}"))?;
            }
        }

        let file = File::create(path_ref)
            .map_err(|e| format!("Failed to create capture file {}: {e}", path_ref.display()))?;
        let mut writer = BufWriter::new(file);

        let meta_bytes = metadata.as_bytes();
        let meta_len = u32::try_from(meta_bytes.len())
            .map_err(|_| "Capture metadata exceeds u32::MAX bytes".to_string())?;

        writer
            .write_all(MAGIC)
            .and_then(|_| writer.write_all(&game_id.to_le_bytes()))
            .and_then(|_| writer.write_all(&[payload_kind as u8, 0u8]))
            .and_then(|_| writer.write_all(&meta_len.to_le_bytes()))
            .and_then(|_| writer.write_all(meta_bytes))
            .map_err(|e| format!("Failed to write TRCAP header: {e}"))?;

        Ok(Self {
            writer,
            payload_kind,
            start: Instant::now(),
            record_count: 0,
        })
    }

    pub fn write_frame(&mut self, frame: &CarTelemetry) -> Result<(), String> {
        if self.payload_kind != PayloadKind::CanonicalJson {
            return Err("TrcapWriter is configured for raw UDP, not canonical frames".to_string());
        }
        let json = serde_json::to_vec(frame)
            .map_err(|e| format!("Failed to serialize CarTelemetry: {e}"))?;
        self.write_record(&json)
    }

    pub fn write_raw(&mut self, raw: &[u8]) -> Result<(), String> {
        if self.payload_kind != PayloadKind::RawUdp {
            return Err("TrcapWriter is configured for canonical frames, not raw UDP".to_string());
        }
        self.write_record(raw)
    }

    fn write_record(&mut self, payload: &[u8]) -> Result<(), String> {
        let rel_time_us = self.start.elapsed().as_micros().min(u64::MAX as u128) as u64;
        let payload_len = u32::try_from(payload.len())
            .map_err(|_| "TRCAP payload exceeds u32::MAX bytes".to_string())?;

        self.writer
            .write_all(&rel_time_us.to_le_bytes())
            .and_then(|_| self.writer.write_all(&payload_len.to_le_bytes()))
            .and_then(|_| self.writer.write_all(payload))
            .map_err(|e| format!("Failed to write TRCAP record: {e}"))?;

        self.record_count += 1;
        Ok(())
    }

    pub fn record_count(&self) -> u64 {
        self.record_count
    }

    pub fn flush(&mut self) -> Result<(), String> {
        self.writer
            .flush()
            .map_err(|e| format!("Failed to flush TRCAP capture: {e}"))
    }
}

impl Drop for TrcapWriter {
    fn drop(&mut self) {
        let _ = self.writer.flush();
    }
}

/// Reads and validates an entire `.trcap` file into memory for deterministic replay.
pub fn read_trcap(path: impl AsRef<Path>) -> Result<(TrcapHeader, Vec<TrcapRecord>), String> {
    let path_ref = path.as_ref();
    let file = File::open(path_ref)
        .map_err(|e| format!("Failed to open capture file {}: {e}", path_ref.display()))?;
    let mut reader = BufReader::new(file);

    let mut magic = [0u8; 8];
    reader
        .read_exact(&mut magic)
        .map_err(|e| format!("Failed to read TRCAP magic: {e}"))?;
    if &magic != MAGIC {
        return Err(format!(
            "Invalid TRCAP magic in {}: expected TRCAP001",
            path_ref.display()
        ));
    }

    let mut fixed = [0u8; 8];
    reader
        .read_exact(&mut fixed)
        .map_err(|e| format!("Failed to read TRCAP header fields: {e}"))?;
    let game_id = u16::from_le_bytes([fixed[0], fixed[1]]);
    let payload_kind = PayloadKind::try_from(fixed[2])?;
    let meta_len = u32::from_le_bytes([fixed[4], fixed[5], fixed[6], fixed[7]]) as usize;

    let mut meta_bytes = vec![0u8; meta_len];
    reader
        .read_exact(&mut meta_bytes)
        .map_err(|e| format!("Failed to read TRCAP metadata: {e}"))?;
    let metadata = String::from_utf8(meta_bytes)
        .map_err(|e| format!("Invalid UTF-8 in TRCAP metadata: {e}"))?;

    let header = TrcapHeader {
        game_id,
        payload_kind,
        metadata,
    };

    let mut records = Vec::new();
    let mut rec_head = [0u8; 12];
    loop {
        match reader.read_exact(&mut rec_head) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(format!("Failed to read TRCAP record header: {e}")),
        }

        let rel_time_us = u64::from_le_bytes(rec_head[0..8].try_into().unwrap());
        let payload_len = u32::from_le_bytes(rec_head[8..12].try_into().unwrap()) as usize;

        let mut payload = vec![0u8; payload_len];
        match reader.read_exact(&mut payload) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                eprintln!(
                    "[trcap] Warning: ignoring truncated trailing record in {} after {} complete frames.",
                    path_ref.display(),
                    records.len()
                );
                break;
            }
            Err(e) => return Err(format!("Failed to read TRCAP record payload: {e}")),
        }

        records.push(TrcapRecord {
            rel_time_us,
            payload,
        });
    }

    Ok((header, records))
}

/// Replays a recorded `.trcap` file using wall-clock pacing.
pub struct TrcapReplayer {
    header: TrcapHeader,
    records: Vec<TrcapRecord>,
    cursor: usize,
    start_time: Option<Instant>,
    loop_playback: bool,
    speed_scale: f32,
    source_name: String,
    warned_raw_udp: bool,
}

impl TrcapReplayer {
    pub fn from_file(
        path: impl AsRef<Path>,
        loop_playback: bool,
        speed_scale: f32,
    ) -> Result<Self, String> {
        let path_ref = path.as_ref();
        let (header, records) = read_trcap(path_ref)?;
        let scale = if speed_scale.is_finite() && speed_scale > 0.0 {
            speed_scale
        } else {
            return Err(format!(
                "Replay speed scale must be positive and finite, got {speed_scale}"
            ));
        };

        Ok(Self {
            header,
            records,
            cursor: 0,
            start_time: None,
            loop_playback,
            speed_scale: scale,
            source_name: format!("trcap:{}", path_ref.display()),
            warned_raw_udp: false,
        })
    }

    pub fn header(&self) -> &TrcapHeader {
        &self.header
    }

    pub fn record_count(&self) -> usize {
        self.records.len()
    }
}

impl TelemetrySource for TrcapReplayer {
    fn name(&self) -> &str {
        &self.source_name
    }

    fn poll(&mut self) -> Result<TelemetryEvent, String> {
        if self.records.is_empty() {
            return Ok(TelemetryEvent::Finished);
        }

        let start = *self.start_time.get_or_insert_with(Instant::now);

        if self.cursor >= self.records.len() {
            if self.loop_playback {
                self.cursor = 0;
                self.start_time = Some(Instant::now());
            } else {
                return Ok(TelemetryEvent::Finished);
            }
        }

        let start = self.start_time.unwrap_or(start);
        let rec = &self.records[self.cursor];
        let target_secs = (rec.rel_time_us as f64 / 1_000_000.0) / (self.speed_scale as f64);
        let target_dur = Duration::from_secs_f64(target_secs);

        if start.elapsed() < target_dur {
            return Ok(TelemetryEvent::None);
        }

        self.cursor += 1;

        match self.header.payload_kind {
            PayloadKind::CanonicalJson => {
                let frame: CarTelemetry = serde_json::from_slice(&rec.payload)
                    .map_err(|e| format!("Failed to decode TRCAP JSON frame: {e}"))?;
                Ok(TelemetryEvent::Frame(frame))
            }
            PayloadKind::RawUdp => {
                if !self.warned_raw_udp {
                    eprintln!(
                        "[trcap] RawUdp capture playback requires a game decoder (coming in Milestone 2)."
                    );
                    self.warned_raw_udp = true;
                }
                Ok(TelemetryEvent::None)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telemetry::SurfaceType;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_trcap_path(tag: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("sim_trigger_haptics_{tag}_{nanos}.trcap"))
    }

    #[test]
    fn trcap_round_trip_canonical_frames() {
        let path = temp_trcap_path("roundtrip");
        {
            let mut writer = TrcapWriter::create_canonical(&path, 1, "synthetic-demo").unwrap();
            let frame1 = CarTelemetry {
                timestamp_ms: 100,
                speed_mps: 32.5,
                brake: 0.85,
                surface_type: SurfaceType::Asphalt,
                gear: 4,
                ..Default::default()
            };
            let frame2 = CarTelemetry {
                timestamp_ms: 117,
                speed_mps: 28.0,
                throttle: 0.9,
                surface_type: SurfaceType::Gravel,
                gear: 3,
                ..Default::default()
            };
            writer.write_frame(&frame1).unwrap();
            writer.write_frame(&frame2).unwrap();
            writer.flush().unwrap();
            assert_eq!(writer.record_count(), 2);
        }

        let (header, records) = read_trcap(&path).unwrap();
        assert_eq!(header.game_id, 1);
        assert_eq!(header.payload_kind, PayloadKind::CanonicalJson);
        assert_eq!(header.metadata, "synthetic-demo");
        assert_eq!(records.len(), 2);

        let decoded1: CarTelemetry = serde_json::from_slice(&records[0].payload).unwrap();
        let decoded2: CarTelemetry = serde_json::from_slice(&records[1].payload).unwrap();
        assert_eq!(decoded1.speed_mps, 32.5);
        assert_eq!(decoded1.surface_type, SurfaceType::Asphalt);
        assert_eq!(decoded2.gear, 3);
        assert_eq!(decoded2.surface_type, SurfaceType::Gravel);

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn trcap_rejects_invalid_magic() {
        let path = temp_trcap_path("bad_magic");
        std::fs::write(&path, b"NOTTRCAP_12345678").unwrap();
        let err = read_trcap(&path).unwrap_err();
        assert!(err.contains("Invalid TRCAP magic"), "unexpected error: {err}");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn trcap_tolerates_truncated_trailing_record() {
        let path = temp_trcap_path("truncated_tail");
        {
            let mut writer = TrcapWriter::create_canonical(&path, 1, "trunc-test").unwrap();
            writer.write_frame(&CarTelemetry::default()).unwrap();
            writer.write_frame(&CarTelemetry::default()).unwrap();
            writer.flush().unwrap();
        }
        {
            let mut file = std::fs::OpenOptions::new()
                .append(true)
                .open(&path)
                .unwrap();
            file.write_all(&500_000u64.to_le_bytes()).unwrap();
            file.write_all(&256u32.to_le_bytes()).unwrap();
            file.write_all(&[0u8; 10]).unwrap();
        }
        let (_header, records) = read_trcap(&path).unwrap();
        assert_eq!(records.len(), 2);
        let _ = std::fs::remove_file(&path);
    }
}

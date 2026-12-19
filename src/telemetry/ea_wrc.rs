use crate::telemetry::{CarTelemetry, SurfaceType, TelemetryEvent, TelemetrySource};
use std::io::ErrorKind;
use std::net::{SocketAddr, UdpSocket};

pub const HEADER_LEN: usize = 16;
pub const SESSION_START_LEN: usize = 23;
pub const SESSION_UPDATE_LEN: usize = 165;
pub const SESSION_EVENT_LEN: usize = 20;

const GRAVITY_MPS2: f32 = 9.80665;
const UID_RESET_THRESHOLD: u64 = 1000;

/// Decoded packet emitted by EA Sports WRC under the `sim_trigger_haptics.json` schema.
#[derive(Debug, Clone)]
pub enum EaWrcPacket {
    SessionStart {
        uid: u64,
        total_time_s: f32,
        location_id: u16,
        route_id: u16,
        game_mode: u8,
        vehicle_id: u16,
    },
    SessionUpdate {
        uid: u64,
        location_id: u16,
        route_id: u16,
        game_mode: u8,
        stage_time_s: f32,
        telemetry: CarTelemetry,
    },
    SessionPause {
        uid: u64,
        total_time_s: f32,
        stage_time_s: f32,
    },
    SessionResume {
        uid: u64,
        total_time_s: f32,
        stage_time_s: f32,
    },
    SessionEnd {
        uid: u64,
        total_time_s: f32,
        stage_time_s: f32,
    },
}

/// Maps EA Sports WRC `location_id` (from `readme/ids.json`) to its display name.
pub fn location_name(location_id: u16) -> &'static str {
    match location_id {
        5 => "RALLY MEDITERRANEO",
        6 => "VODAFONE RALLY DE PORTUGAL",
        7 => "RALLY ITALIA SARDEGNA",
        8 => "RALLY ESTONIA",
        9 => "RALLY SCANDIA",
        12 => "GUANAJUATO RALLY MEXICO",
        13 => "RALLY CHILE BIO BIO",
        14 => "AGON BY AOC RALLY PACIFICO",
        15 => "SECTO RALLY FINLAND",
        16 => "CROATIA RALLY",
        17 => "RALLYE MONTE-CARLO",
        18 => "RALLY SWEDEN",
        24 => "EKO ACROPOLIS RALLY GREECE",
        25 => "FORUM8 RALLY JAPAN",
        26 => "SAFARI RALLY KENYA",
        27 => "FANATEC RALLY OCEANIA",
        28 => "RALLY IBERIA",
        29 => "CENTRAL EUROPE RALLY",
        30 => "TET RALLY LATVIA",
        31 => "ORLEN 80TH RALLY POLAND",
        _ => "UNKNOWN LOCATION",
    }
}

/// Maps EA Sports WRC `game_mode` (from `readme/ids.json`) to its display name.
pub fn game_mode_name(game_mode: u8) -> &'static str {
    match game_mode {
        0 => "time_trial",
        1 => "quick_play_multiplayer",
        2 => "quick_play_solo",
        3 => "esports",
        4 => "career",
        5 => "test_drive",
        6 => "moments",
        7 => "clubs",
        8 => "championship",
        9 => "rally_school",
        _ => "unknown",
    }
}

/// Maps EA Sports WRC `location_id` to its primary [`SurfaceType`] preset.
pub fn location_to_surface(location_id: u16) -> SurfaceType {
    match location_id {
        5 | 16 | 17 | 25 | 28 | 29 => SurfaceType::Asphalt,
        9 | 18 => SurfaceType::Snow,
        6 | 7 | 8 | 12 | 13 | 14 | 15 | 24 | 26 | 27 | 30 | 31 => SurfaceType::Gravel,
        _ => SurfaceType::Unknown,
    }
}

struct PacketReader<'a> {
    buf: &'a [u8],
    offset: usize,
}

impl<'a> PacketReader<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Self { buf, offset: 0 }
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end = self
            .offset
            .checked_add(n)
            .ok_or_else(|| "Packet offset overflow".to_string())?;
        if end > self.buf.len() {
            return Err(format!(
                "Truncated packet: need {} bytes at offset {}, total len {}",
                n,
                self.offset,
                self.buf.len()
            ));
        }
        let slice = &self.buf[self.offset..end];
        self.offset = end;
        Ok(slice)
    }

    fn read_4cc(&mut self) -> Result<[u8; 4], String> {
        let b = self.take(4)?;
        Ok([b[0], b[1], b[2], b[3]])
    }

    fn read_u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }

    fn read_bool(&mut self) -> Result<bool, String> {
        Ok(self.read_u8()? != 0)
    }

    fn read_u16(&mut self) -> Result<u16, String> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn read_u64(&mut self) -> Result<u64, String> {
        let b = self.take(8)?;
        Ok(u64::from_le_bytes(b.try_into().unwrap()))
    }

    fn read_f32(&mut self) -> Result<f32, String> {
        let b = self.take(4)?;
        let val = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        Ok(sanitize_f32(val))
    }

    fn read_vec3(&mut self) -> Result<[f32; 3], String> {
        Ok([self.read_f32()?, self.read_f32()?, self.read_f32()?])
    }

    fn read_f32_4(&mut self) -> Result<[f32; 4], String> {
        Ok([
            self.read_f32()?,
            self.read_f32()?,
            self.read_f32()?,
            self.read_f32()?,
        ])
    }
}

fn sanitize_f32(val: f32) -> f32 {
    if val.is_finite() {
        val
    } else {
        0.0
    }
}

fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn vec3_len(v: [f32; 3]) -> f32 {
    dot3(v, v).sqrt()
}

fn project_axis_g(accel: [f32; 3], axis: [f32; 3], sign: f32) -> f32 {
    let len = vec3_len(axis);
    if len <= 1e-4 {
        return 0.0;
    }
    sanitize_f32((sign * dot3(accel, axis) / len) / GRAVITY_MPS2)
}

fn decode_gear(gear_idx: u8, gear_neutral: u8, gear_reverse: u8) -> i8 {
    if gear_idx == gear_neutral {
        0
    } else if gear_idx == gear_reverse {
        -1
    } else {
        gear_idx.min(127) as i8
    }
}

fn format_4cc(buf: &[u8]) -> String {
    if buf.len() < 4 {
        return format!("{buf:02X?}");
    }
    let four = &buf[0..4];
    let ascii: String = four
        .iter()
        .map(|&b| {
            if b.is_ascii_graphic() {
                b as char
            } else {
                '.'
            }
        })
        .collect();
    format!("'{ascii}' ({four:02X?})")
}

/// Decodes a packed Little-Endian EA Sports WRC packet matching `sim_trigger_haptics.json`.
pub fn decode_packet(buf: &[u8]) -> Result<EaWrcPacket, String> {
    if buf.len() < HEADER_LEN {
        return Err(format!(
            "Packet too short: got {} bytes, minimum header is {HEADER_LEN} bytes",
            buf.len()
        ));
    }

    let mut r = PacketReader::new(buf);
    let fourcc = r.read_4cc()?;
    let fourcc_upper = fourcc.map(|b| b.to_ascii_uppercase());
    let uid = r.read_u64()?;
    let total_time_s = r.read_f32()?;

    match &fourcc_upper {
        b"SESS" => {
            if buf.len() != SESSION_START_LEN {
                return Err(format!(
                    "Unexpected SESS length: got {} bytes, expected {SESSION_START_LEN}",
                    buf.len()
                ));
            }
            let location_id = r.read_u16()?;
            let route_id = r.read_u16()?;
            let game_mode = r.read_u8()?;
            let vehicle_id = r.read_u16()?;
            Ok(EaWrcPacket::SessionStart {
                uid,
                total_time_s,
                location_id,
                route_id,
                game_mode,
                vehicle_id,
            })
        }
        b"SESU" => {
            if buf.len() != SESSION_UPDATE_LEN {
                return Err(format!(
                    "Unexpected SESU length: got {} bytes, expected {SESSION_UPDATE_LEN}",
                    buf.len()
                ));
            }
            let game_delta_time = r.read_f32()?;
            let vehicle_speed = r.read_f32()?;
            let _transmission_speed = r.read_f32()?;
            let accel = r.read_vec3()?;
            let left_dir = r.read_vec3()?;
            let fwd_dir = r.read_vec3()?;
            let up_dir = r.read_vec3()?;
            let throttle = r.read_f32()?.clamp(0.0, 1.0);
            let brake = r.read_f32()?.clamp(0.0, 1.0);
            let clutch = r.read_f32()?.clamp(0.0, 1.0);
            let _steering = r.read_f32()?;
            let handbrake = r.read_f32()?.clamp(0.0, 1.0);
            let cp_ws = r.read_f32_4()?;
            let susp_pos = r.read_f32_4()?;
            let susp_vel = r.read_f32_4()?;
            let rpm = r.read_f32()?.max(0.0);
            let max_rpm = r.read_f32()?.max(0.0);
            let gear_idx = r.read_u8()?;
            let gear_neutral = r.read_u8()?;
            let gear_reverse = r.read_u8()?;
            let abs_active = r.read_bool()?;
            let location_id = r.read_u16()?;
            let route_id = r.read_u16()?;
            let game_mode = r.read_u8()?;
            let stage_time_s = r.read_f32()?;

            let gear = decode_gear(gear_idx, gear_neutral, gear_reverse);
            let speed_mps = vehicle_speed.abs();
            let wheel_speed_mps = cp_ws.map(|ws| if gear < 0 { ws.abs() } else { ws.max(0.0) });

            let g_lat = project_axis_g(accel, left_dir, -1.0);
            let g_lon = project_axis_g(accel, fwd_dir, 1.0);
            let g_vert = project_axis_g(accel, up_dir, 1.0);

            let telemetry = CarTelemetry {
                timestamp_ms: (total_time_s.max(0.0) * 1000.0) as u64,
                speed_mps,
                g_lat,
                g_lon,
                g_vert,
                throttle,
                brake,
                clutch,
                handbrake,
                wheel_speed_mps,
                susp_pos,
                susp_vel,
                wheel_slip: [None; 4],
                gear,
                rpm,
                max_rpm,
                surface_type: location_to_surface(location_id),
                abs_active,
                tc_active: false,
                is_paused_or_in_menu: game_delta_time <= 0.0,
            };

            Ok(EaWrcPacket::SessionUpdate {
                uid,
                location_id,
                route_id,
                game_mode,
                stage_time_s,
                telemetry,
            })
        }
        b"SESP" => {
            if buf.len() != SESSION_EVENT_LEN {
                return Err(format!(
                    "Unexpected SESP length: got {} bytes, expected {SESSION_EVENT_LEN}",
                    buf.len()
                ));
            }
            let stage_time_s = r.read_f32()?;
            Ok(EaWrcPacket::SessionPause {
                uid,
                total_time_s,
                stage_time_s,
            })
        }
        b"SESR" => {
            if buf.len() != SESSION_EVENT_LEN {
                return Err(format!(
                    "Unexpected SESR length: got {} bytes, expected {SESSION_EVENT_LEN}",
                    buf.len()
                ));
            }
            let stage_time_s = r.read_f32()?;
            Ok(EaWrcPacket::SessionResume {
                uid,
                total_time_s,
                stage_time_s,
            })
        }
        b"SESE" => {
            if buf.len() != SESSION_EVENT_LEN {
                return Err(format!(
                    "Unexpected SESE length: got {} bytes, expected {SESSION_EVENT_LEN}",
                    buf.len()
                ));
            }
            let stage_time_s = r.read_f32()?;
            Ok(EaWrcPacket::SessionEnd {
                uid,
                total_time_s,
                stage_time_s,
            })
        }
        _ => Err(format!("Unknown EA WRC packet 4CC: {}", format_4cc(&fourcc))),
    }
}

/// Non-blocking UDP telemetry adapter for EA Sports WRC (`sim_trigger_haptics.json` schema).
pub struct EaWrcSource {
    socket: UdpSocket,
    buf: [u8; 4096],
    source_name: String,
    packets_seen: u64,
    bad_packets: u64,
    last_uid: Option<u64>,
    last_location_id: Option<u16>,
    last_frame: CarTelemetry,
    paused: bool,
    warned_bad_shapes: Vec<([u8; 4], usize)>,
}

impl EaWrcSource {
    pub fn bind(bind_addr: &str) -> Result<Self, String> {
        let socket = UdpSocket::bind(bind_addr)
            .map_err(|e| format!("Failed to bind EA WRC UDP socket on {bind_addr}: {e}"))?;
        socket
            .set_nonblocking(true)
            .map_err(|e| format!("Failed to set EA WRC UDP socket non-blocking: {e}"))?;

        Ok(Self {
            socket,
            buf: [0u8; 4096],
            source_name: format!("ea-wrc:{bind_addr}"),
            packets_seen: 0,
            bad_packets: 0,
            last_uid: None,
            last_location_id: None,
            last_frame: CarTelemetry::default(),
            paused: false,
            warned_bad_shapes: Vec::new(),
        })
    }

    pub fn local_addr(&self) -> Result<SocketAddr, String> {
        self.socket
            .local_addr()
            .map_err(|e| format!("Failed to query EA WRC UDP socket address: {e}"))
    }

    pub fn packets_seen(&self) -> u64 {
        self.packets_seen
    }

    pub fn bad_packets(&self) -> u64 {
        self.bad_packets
    }
}

impl TelemetrySource for EaWrcSource {
    fn name(&self) -> &str {
        &self.source_name
    }

    fn poll(&mut self) -> Result<TelemetryEvent, String> {
        let mut latest_frame: Option<CarTelemetry> = None;

        loop {
            let len = match self.socket.recv_from(&mut self.buf) {
                Ok((len, _addr)) => len,
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) => return Err(format!("EA WRC UDP recv_from error: {e}")),
            };
            self.packets_seen += 1;

            let slice = &self.buf[..len];
            match decode_packet(slice) {
                Ok(EaWrcPacket::SessionStart {
                    location_id,
                    route_id,
                    game_mode,
                    vehicle_id,
                    ..
                }) => {
                    self.paused = false;
                    self.last_location_id = Some(location_id);
                    println!(
                        "\n[ea-wrc] Session start: location={} ({}) | mode={} | route={} | vehicle={}",
                        location_name(location_id),
                        location_to_surface(location_id).as_str(),
                        game_mode_name(game_mode),
                        route_id,
                        vehicle_id
                    );
                }
                Ok(EaWrcPacket::SessionUpdate {
                    uid,
                    location_id,
                    telemetry,
                    ..
                }) => {
                    if let Some(prev_uid) = self.last_uid {
                        if uid <= prev_uid && prev_uid.saturating_sub(uid) <= UID_RESET_THRESHOLD {
                            continue;
                        }
                    }
                    self.last_uid = Some(uid);

                    if self.last_location_id != Some(location_id) {
                        self.last_location_id = Some(location_id);
                        println!(
                            "\n[ea-wrc] Location: {} ({})",
                            location_name(location_id),
                            telemetry.surface_type.as_str()
                        );
                    }

                    self.paused = telemetry.is_paused_or_in_menu;
                    self.last_frame = telemetry.clone();
                    latest_frame = Some(telemetry);
                }
                Ok(EaWrcPacket::SessionPause { stage_time_s, .. }) => {
                    self.paused = true;
                    let mut frame = self.last_frame.clone();
                    frame.is_paused_or_in_menu = true;
                    latest_frame = Some(frame);
                    println!("\n[ea-wrc] Session paused (t={stage_time_s:.1}s).");
                }
                Ok(EaWrcPacket::SessionResume { stage_time_s, .. }) => {
                    self.paused = false;
                    println!("\n[ea-wrc] Session resumed (t={stage_time_s:.1}s).");
                }
                Ok(EaWrcPacket::SessionEnd { stage_time_s, .. }) => {
                    self.paused = true;
                    let mut frame = self.last_frame.clone();
                    frame.is_paused_or_in_menu = true;
                    latest_frame = Some(frame);
                    println!("\n[ea-wrc] Session ended (t={stage_time_s:.1}s).");
                }
                Err(err) => {
                    self.bad_packets += 1;
                    let fourcc_key = if slice.len() >= 4 {
                        [slice[0], slice[1], slice[2], slice[3]]
                    } else {
                        [0; 4]
                    };
                    let shape = (fourcc_key, len);
                    if self.warned_bad_shapes.len() < 8 && !self.warned_bad_shapes.contains(&shape) {
                        eprintln!(
                            "\n[ea-wrc] Packet decode failed: len={len} | 4cc={} | expected SESS={SESSION_START_LEN}/SESU={SESSION_UPDATE_LEN}/SESP|SESR|SESE={SESSION_EVENT_LEN} | err={err}",
                            format_4cc(slice)
                        );
                        self.warned_bad_shapes.push(shape);
                    }
                }
            }
        }

        match latest_frame {
            Some(frame) => Ok(TelemetryEvent::Frame(frame)),
            None => Ok(TelemetryEvent::None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_header(buf: &mut Vec<u8>, fourcc: &[u8; 4], uid: u64, total_time_s: f32) {
        buf.extend_from_slice(fourcc);
        buf.extend_from_slice(&uid.to_le_bytes());
        buf.extend_from_slice(&total_time_s.to_le_bytes());
    }

    #[allow(clippy::too_many_arguments)]
    fn build_session_update(
        uid: u64,
        total_time_s: f32,
        delta_time: f32,
        speed: f32,
        accel: [f32; 3],
        left: [f32; 3],
        fwd: [f32; 3],
        up: [f32; 3],
        throttle: f32,
        brake: f32,
        clutch: f32,
        steering: f32,
        handbrake: f32,
        cp_ws: [f32; 4],
        hub_pos: [f32; 4],
        hub_vel: [f32; 4],
        rpm: f32,
        max_rpm: f32,
        gear_idx: u8,
        gear_neutral: u8,
        gear_reverse: u8,
        abs: bool,
        location_id: u16,
        route_id: u16,
        game_mode: u8,
        stage_time: f32,
    ) -> Vec<u8> {
        let mut buf = Vec::with_capacity(SESSION_UPDATE_LEN);
        push_header(&mut buf, b"SESU", uid, total_time_s);
        buf.extend_from_slice(&delta_time.to_le_bytes());
        buf.extend_from_slice(&speed.to_le_bytes());
        buf.extend_from_slice(&(speed * 1.05).to_le_bytes()); // transmission_speed
        for v in accel {
            buf.extend_from_slice(&v.to_le_bytes());
        }
        for v in left {
            buf.extend_from_slice(&v.to_le_bytes());
        }
        for v in fwd {
            buf.extend_from_slice(&v.to_le_bytes());
        }
        for v in up {
            buf.extend_from_slice(&v.to_le_bytes());
        }
        for v in [throttle, brake, clutch, steering, handbrake] {
            buf.extend_from_slice(&v.to_le_bytes());
        }
        for v in cp_ws {
            buf.extend_from_slice(&v.to_le_bytes());
        }
        for v in hub_pos {
            buf.extend_from_slice(&v.to_le_bytes());
        }
        for v in hub_vel {
            buf.extend_from_slice(&v.to_le_bytes());
        }
        buf.extend_from_slice(&rpm.to_le_bytes());
        buf.extend_from_slice(&max_rpm.to_le_bytes());
        buf.push(gear_idx);
        buf.push(gear_neutral);
        buf.push(gear_reverse);
        buf.push(u8::from(abs));
        buf.extend_from_slice(&location_id.to_le_bytes());
        buf.extend_from_slice(&route_id.to_le_bytes());
        buf.push(game_mode);
        buf.extend_from_slice(&stage_time.to_le_bytes());
        assert_eq!(buf.len(), SESSION_UPDATE_LEN);
        buf
    }

    fn build_session_start(
        uid: u64,
        total_time_s: f32,
        location_id: u16,
        route_id: u16,
        game_mode: u8,
        vehicle_id: u16,
    ) -> Vec<u8> {
        let mut buf = Vec::with_capacity(SESSION_START_LEN);
        push_header(&mut buf, b"SESS", uid, total_time_s);
        buf.extend_from_slice(&location_id.to_le_bytes());
        buf.extend_from_slice(&route_id.to_le_bytes());
        buf.push(game_mode);
        buf.extend_from_slice(&vehicle_id.to_le_bytes());
        assert_eq!(buf.len(), SESSION_START_LEN);
        buf
    }

    fn build_session_event(fourcc: &[u8; 4], uid: u64, total_time_s: f32, stage_time_s: f32) -> Vec<u8> {
        let mut buf = Vec::with_capacity(SESSION_EVENT_LEN);
        push_header(&mut buf, fourcc, uid, total_time_s);
        buf.extend_from_slice(&stage_time_s.to_le_bytes());
        assert_eq!(buf.len(), SESSION_EVENT_LEN);
        buf
    }

    #[test]
    fn decode_session_update_full_layout() {
        // Car rotated 90 degrees left around +Y:
        // fwd = (1, 0, 0), left = (0, 0, -1), up = (0, 1, 0)
        // World accel = (9.80665, 4.903325, -19.6133)
        // => g_lon = +1.0, g_vert = +0.5, g_lat = -dot(a, left)/G = -2.0
        let raw = build_session_update(
            42,
            12.345,
            0.016,
            30.0,
            [GRAVITY_MPS2, 0.5 * GRAVITY_MPS2, -2.0 * GRAVITY_MPS2],
            [0.0, 0.0, -1.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            0.82,
            0.35,
            0.10,
            -0.25,
            0.05,
            [29.5, 29.8, 34.0, 34.5],
            [0.01, -0.02, 0.03, -0.04],
            [0.12, -0.15, 0.22, -0.18],
            6150.0,
            7800.0,
            3,
            0,
            10,
            true,
            15, // Finland -> Gravel
            101,
            9, // rally_school
            45.2,
        );

        match decode_packet(&raw).unwrap() {
            EaWrcPacket::SessionUpdate {
                uid,
                location_id,
                route_id,
                game_mode,
                stage_time_s,
                telemetry,
            } => {
                assert_eq!(uid, 42);
                assert_eq!(location_id, 15);
                assert_eq!(route_id, 101);
                assert_eq!(game_mode, 9);
                assert!((stage_time_s - 45.2).abs() < 1e-4);

                assert_eq!(telemetry.timestamp_ms, 12345);
                assert!((telemetry.speed_mps - 30.0).abs() < 1e-4);
                assert!((telemetry.g_lon - 1.0).abs() < 1e-4);
                assert!((telemetry.g_vert - 0.5).abs() < 1e-4);
                assert!((telemetry.g_lat - (-2.0)).abs() < 1e-4);
                assert!((telemetry.throttle - 0.82).abs() < 1e-4);
                assert!((telemetry.brake - 0.35).abs() < 1e-4);
                assert!((telemetry.clutch - 0.10).abs() < 1e-4);
                assert!((telemetry.handbrake - 0.05).abs() < 1e-4);
                assert_eq!(telemetry.wheel_speed_mps, [29.5, 29.8, 34.0, 34.5]);
                assert_eq!(telemetry.susp_pos, [0.01, -0.02, 0.03, -0.04]);
                assert_eq!(telemetry.susp_vel, [0.12, -0.15, 0.22, -0.18]);
                assert!((telemetry.rpm - 6150.0).abs() < 1e-2);
                assert!((telemetry.max_rpm - 7800.0).abs() < 1e-2);
                assert_eq!(telemetry.gear, 3);
                assert!(telemetry.abs_active);
                assert_eq!(telemetry.surface_type, SurfaceType::Gravel);
                assert!(!telemetry.is_paused_or_in_menu);
            }
            other => panic!("expected SessionUpdate, got {other:?}"),
        }

        // Neutral & reverse gear decoding checks
        let neutral = build_session_update(
            43,
            1.0,
            0.016,
            0.0,
            [0.0; 3],
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.0, 1.0, 0.0],
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            [0.0; 4],
            [0.0; 4],
            [0.0; 4],
            900.0,
            7800.0,
            0,
            0,
            10,
            false,
            16,
            1,
            0,
            0.0,
        );
        if let EaWrcPacket::SessionUpdate { telemetry, .. } = decode_packet(&neutral).unwrap() {
            assert_eq!(telemetry.gear, 0);
        } else {
            panic!("expected SessionUpdate");
        }

        let reverse = build_session_update(
            44,
            2.0,
            0.016,
            -8.0,
            [0.0; 3],
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.0, 1.0, 0.0],
            0.4,
            0.0,
            0.0,
            0.0,
            0.0,
            [-8.5, -8.5, -9.0, -9.0],
            [0.0; 4],
            [0.0; 4],
            2500.0,
            7800.0,
            10,
            0,
            10,
            false,
            16,
            1,
            0,
            1.0,
        );
        if let EaWrcPacket::SessionUpdate { telemetry, .. } = decode_packet(&reverse).unwrap() {
            assert_eq!(telemetry.gear, -1);
            assert!((telemetry.speed_mps - 8.0).abs() < 1e-4);
            assert_eq!(telemetry.wheel_speed_mps, [8.5, 8.5, 9.0, 9.0]);
        } else {
            panic!("expected SessionUpdate");
        }
    }

    #[test]
    fn decode_lifecycle_packets() {
        let start = build_session_start(1, 5.0, 16, 202, 9, 33);
        match decode_packet(&start).unwrap() {
            EaWrcPacket::SessionStart {
                uid,
                total_time_s,
                location_id,
                route_id,
                game_mode,
                vehicle_id,
            } => {
                assert_eq!(uid, 1);
                assert!((total_time_s - 5.0).abs() < 1e-5);
                assert_eq!(location_id, 16);
                assert_eq!(route_id, 202);
                assert_eq!(game_mode, 9);
                assert_eq!(vehicle_id, 33);
            }
            other => panic!("expected SessionStart, got {other:?}"),
        }

        let pause = build_session_event(b"SESP", 2, 10.0, 4.5);
        assert!(matches!(
            decode_packet(&pause).unwrap(),
            EaWrcPacket::SessionPause { uid: 2, stage_time_s, .. } if (stage_time_s - 4.5).abs() < 1e-5
        ));

        let resume = build_session_event(b"SESR", 3, 15.0, 4.5);
        assert!(matches!(
            decode_packet(&resume).unwrap(),
            EaWrcPacket::SessionResume { uid: 3, .. }
        ));

        let end = build_session_event(b"SESE", 4, 25.0, 14.5);
        assert!(matches!(
            decode_packet(&end).unwrap(),
            EaWrcPacket::SessionEnd { uid: 4, stage_time_s, .. } if (stage_time_s - 14.5).abs() < 1e-5
        ));
    }

    #[test]
    fn decode_lowercase_4cc_wire_format() {
        let mut sess = build_session_start(1, 5.0, 16, 202, 9, 33);
        sess[0..4].copy_from_slice(b"sess");
        assert!(matches!(
            decode_packet(&sess).unwrap(),
            EaWrcPacket::SessionStart { uid: 1, location_id: 16, .. }
        ));

        let mut sesu = build_session_update(
            2,
            6.0,
            0.016,
            22.0,
            [0.0; 3],
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.0, 1.0, 0.0],
            0.8,
            0.0,
            0.0,
            0.0,
            0.0,
            [22.0; 4],
            [0.0; 4],
            [0.0; 4],
            5000.0,
            7500.0,
            2,
            0,
            10,
            false,
            15,
            1,
            9,
            3.0,
        );
        sesu[0..4].copy_from_slice(b"sesu");
        assert!(matches!(
            decode_packet(&sesu).unwrap(),
            EaWrcPacket::SessionUpdate { uid: 2, location_id: 15, .. }
        ));

        for (tag, expected_check) in [
            (b"sesp", "pause"),
            (b"sesr", "resume"),
            (b"sese", "end"),
        ] {
            let pkt = build_session_event(tag, 3, 7.0, 4.0);
            let decoded = decode_packet(&pkt).unwrap();
            match (expected_check, decoded) {
                ("pause", EaWrcPacket::SessionPause { .. }) => {}
                ("resume", EaWrcPacket::SessionResume { .. }) => {}
                ("end", EaWrcPacket::SessionEnd { .. }) => {}
                (exp, got) => panic!("expected {exp}, got {got:?}"),
            }
        }
    }

    #[test]
    fn location_surface_mapping_covers_all_types() {
        assert_eq!(location_to_surface(16), SurfaceType::Asphalt);
        assert_eq!(location_to_surface(15), SurfaceType::Gravel);
        assert_eq!(location_to_surface(18), SurfaceType::Snow);
        assert_eq!(location_to_surface(9999), SurfaceType::Unknown);
    }

    #[test]
    fn udp_loopback_source_handles_update_out_of_order_and_pause() {
        let mut src = EaWrcSource::bind("127.0.0.1:0").unwrap();
        let target = src.local_addr().unwrap();
        let sender = UdpSocket::bind("127.0.0.1:0").unwrap();

        let sess = build_session_start(1, 1.0, 15, 7, 9, 12);
        sender.send_to(&sess, target).unwrap();

        let upd10 = build_session_update(
            10,
            2.0,
            0.016,
            25.0,
            [0.0; 3],
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.0, 1.0, 0.0],
            0.9,
            0.0,
            0.0,
            0.0,
            0.0,
            [25.0, 25.0, 32.0, 32.0],
            [0.0; 4],
            [0.0; 4],
            5500.0,
            7500.0,
            2,
            0,
            10,
            false,
            15,
            7,
            9,
            1.0,
        );
        sender.send_to(&upd10, target).unwrap();

        // Stale packet uid=9 must be ignored
        let upd9 = build_session_update(
            9,
            1.9,
            0.016,
            5.0,
            [0.0; 3],
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.0, 1.0, 0.0],
            0.1,
            0.0,
            0.0,
            0.0,
            0.0,
            [5.0; 4],
            [0.0; 4],
            [0.0; 4],
            2000.0,
            7500.0,
            1,
            0,
            10,
            false,
            15,
            7,
            9,
            0.9,
        );
        sender.send_to(&upd9, target).unwrap();

        std::thread::sleep(std::time::Duration::from_millis(10));
        match src.poll().unwrap() {
            TelemetryEvent::Frame(frame) => {
                assert!((frame.speed_mps - 25.0).abs() < 1e-4);
                assert_eq!(frame.gear, 2);
                assert!(!frame.is_paused_or_in_menu);
                assert_eq!(frame.surface_type, SurfaceType::Gravel);
            }
            other => panic!("expected Frame from uid=10, got {other:?}"),
        }

        let pause = build_session_event(b"SESP", 11, 2.5, 1.5);
        sender.send_to(&pause, target).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(10));
        match src.poll().unwrap() {
            TelemetryEvent::Frame(frame) => {
                assert!(frame.is_paused_or_in_menu);
            }
            other => panic!("expected paused Frame from SESP, got {other:?}"),
        }
        assert_eq!(src.bad_packets(), 0);
    }
}

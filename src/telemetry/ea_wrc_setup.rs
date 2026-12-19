use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::UI::Shell::{FOLDERID_Documents, SHGetKnownFolderPath};

pub const PACKET_SCHEMA_JSON: &str =
    include_str!("../../ea_wrc_telemetry/udp/sim_trigger_haptics.json");
pub const DEFAULT_WRC_CONFIG_JSON: &str =
    include_str!("../../ea_wrc_telemetry/config.json");

const STRUCTURE_ID: &str = "sim_trigger_haptics";
const PACKET_DEFS: [(&str, i64); 5] = [
    ("session_start", 0),
    ("session_update", -1),
    ("session_pause", 0),
    ("session_resume", 0),
    ("session_end", 0),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrcSetupOutcome {
    pub telemetry_dir: PathBuf,
    pub backup_created: bool,
    pub merged_existing: bool,
}

/// Resolves EA Sports WRC's telemetry folder using Windows Known Folder API
/// so OneDrive-redirected `Documents` folders are handled accurately.
pub fn resolve_wrc_telemetry_dir() -> Result<PathBuf, String> {
    let docs_dir = query_documents_dir()
        .or_else(|| std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("Documents")))
        .ok_or_else(|| "无法定位 Windows「文档」目录。".to_string())?;
    Ok(docs_dir.join("My Games").join("WRC").join("telemetry"))
}

fn query_documents_dir() -> Option<PathBuf> {
    unsafe {
        let mut raw_ptr: *mut u16 = null_mut();
        let hr = SHGetKnownFolderPath(&FOLDERID_Documents, 0, null_mut(), &mut raw_ptr);
        if hr < 0 || raw_ptr.is_null() {
            return None;
        }
        let mut len = 0usize;
        while *raw_ptr.add(len) != 0 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(raw_ptr, len);
        let path_str = String::from_utf16_lossy(slice);
        CoTaskMemFree(raw_ptr.cast());
        if path_str.is_empty() {
            None
        } else {
            Some(PathBuf::from(path_str))
        }
    }
}

fn parse_bind_addr(bind_addr: &str) -> (&str, u16) {
    let trimmed = bind_addr.trim();
    if let Some((ip, port_str)) = trimmed.rsplit_once(':') {
        let clean_ip = ip.trim().trim_matches(|c| c == '[' || c == ']');
        if let Ok(port) = port_str.trim().parse::<u16>() {
            if !clean_ip.is_empty() && port > 0 {
                return (clean_ip, port);
            }
        }
    }
    ("127.0.0.1", 20789)
}

/// Non-destructively merges the 5 `sim_trigger_haptics` UDP packet endpoints
/// into an existing EA Sports WRC `config.json` (or the bundled default template).
pub fn merge_wrc_telemetry_config(
    existing_json: Option<&str>,
    bind_addr: &str,
) -> Result<String, String> {
    let (ip, port) = parse_bind_addr(bind_addr);
    let source_text = match existing_json {
        Some(raw) => raw.strip_prefix('\u{feff}').unwrap_or(raw),
        None => DEFAULT_WRC_CONFIG_JSON,
    };

    let mut root: Value = serde_json::from_str(source_text)
        .map_err(|e| format!("解析 EA WRC config.json 失败：{e}"))?;

    let root_obj = root
        .as_object_mut()
        .ok_or_else(|| "EA WRC config.json 根节点不是 JSON 对象。".to_string())?;

    let udp_val = root_obj.entry("udp").or_insert_with(|| json!({}));
    let udp_obj = udp_val
        .as_object_mut()
        .ok_or_else(|| "EA WRC config.json 中 udp 字段不是对象。".to_string())?;

    let packets_val = udp_obj.entry("packets").or_insert_with(|| json!([]));
    let packets = packets_val
        .as_array_mut()
        .ok_or_else(|| "EA WRC config.json 中 udp.packets 字段不是数组。".to_string())?;

    packets.retain(|item| {
        item.get("structure").and_then(Value::as_str) != Some(STRUCTURE_ID)
    });

    for (packet_id, freq_hz) in PACKET_DEFS {
        packets.push(json!({
            "structure": STRUCTURE_ID,
            "packet": packet_id,
            "ip": ip,
            "port": port,
            "frequencyHz": freq_hz,
            "bEnabled": true
        }));
    }

    serde_json::to_string_pretty(&root)
        .map_err(|e| format!("序列化 EA WRC config.json 失败：{e}"))
}

fn write_text_atomic(path: &Path, content: &str) -> Result<(), String> {
    let tmp_path = path.with_extension("json.tmp");
    if std::fs::write(&tmp_path, content).is_ok() {
        if std::fs::rename(&tmp_path, path).is_ok() {
            return Ok(());
        }
        let _ = std::fs::remove_file(&tmp_path);
    }
    std::fs::write(path, content)
        .map_err(|e| format!("写入 {} 失败：{e}", path.display()))
}

pub fn install_wrc_telemetry_to_dir(
    telemetry_dir: &Path,
    bind_addr: &str,
) -> Result<WrcSetupOutcome, String> {
    let udp_dir = telemetry_dir.join("udp");
    std::fs::create_dir_all(&udp_dir)
        .map_err(|e| format!("创建目录 {} 失败：{e}", udp_dir.display()))?;

    let schema_path = udp_dir.join("sim_trigger_haptics.json");
    write_text_atomic(&schema_path, PACKET_SCHEMA_JSON)?;

    let config_path = telemetry_dir.join("config.json");
    let backup_path = telemetry_dir.join("config.backup.json");
    let mut backup_created = false;
    let mut merged_existing = false;

    let merged_text = if config_path.exists() {
        merged_existing = true;
        if !backup_path.exists() {
            std::fs::copy(&config_path, &backup_path)
                .map_err(|e| format!("备份 {} 失败：{e}", backup_path.display()))?;
            backup_created = true;
        }
        let existing = std::fs::read_to_string(&config_path)
            .map_err(|e| format!("读取 {} 失败：{e}", config_path.display()))?;
        merge_wrc_telemetry_config(Some(&existing), bind_addr)?
    } else {
        merge_wrc_telemetry_config(None, bind_addr)?
    };

    write_text_atomic(&config_path, &merged_text)?;

    Ok(WrcSetupOutcome {
        telemetry_dir: telemetry_dir.to_path_buf(),
        backup_created,
        merged_existing,
    })
}

pub fn install_wrc_telemetry(bind_addr: &str) -> Result<WrcSetupOutcome, String> {
    let dir = resolve_wrc_telemetry_dir()?;
    install_wrc_telemetry_to_dir(&dir, bind_addr)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_templates_are_valid_json() {
        let schema: Value = serde_json::from_str(PACKET_SCHEMA_JSON).unwrap();
        assert_eq!(schema["id"].as_str(), Some(STRUCTURE_ID));
        assert_eq!(schema["packets"].as_array().unwrap().len(), 5);

        let cfg: Value = serde_json::from_str(DEFAULT_WRC_CONFIG_JSON).unwrap();
        assert_eq!(cfg["schema"].as_i64(), Some(2));
        assert!(cfg["lcd"]["bDisplayGears"].as_bool().unwrap());
        assert!(cfg["dBox"]["bEnabled"].as_bool().unwrap());
    }

    #[test]
    fn merge_preserves_third_party_packets_and_is_idempotent() {
        let existing = "\u{feff}{\"schema\":2,\"udp\":{\"packets\":[{\"structure\":\"simhub\",\"packet\":\"session_update\",\"ip\":\"127.0.0.1\",\"port\":20777,\"frequencyHz\":-1,\"bEnabled\":true}]},\"lcd\":{\"bDisplayGears\":false}}";

        let merged_once = merge_wrc_telemetry_config(Some(existing), "127.0.0.1:20799").unwrap();
        let merged_twice =
            merge_wrc_telemetry_config(Some(&merged_once), "127.0.0.1:20799").unwrap();

        let val: Value = serde_json::from_str(&merged_twice).unwrap();
        let packets = val["udp"]["packets"].as_array().unwrap();
        assert_eq!(packets.len(), 6);
        assert_eq!(packets[0]["structure"].as_str(), Some("simhub"));
        assert_eq!(val["lcd"]["bDisplayGears"].as_bool(), Some(false));

        let ours: Vec<&Value> = packets
            .iter()
            .filter(|p| p["structure"].as_str() == Some(STRUCTURE_ID))
            .collect();
        assert_eq!(ours.len(), 5);
        assert!(ours.iter().all(|p| p["port"].as_u64() == Some(20799)));
        assert!(ours.iter().all(|p| p["bEnabled"].as_bool() == Some(true)));
    }

    #[test]
    fn install_to_temp_dir_writes_schema_backs_up_once_and_merges() {
        let dir = std::env::temp_dir().join(format!(
            "eawrc_setup_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let original = r#"{"schema":2,"udp":{"packets":[{"structure":"custom_tool","packet":"session_update","ip":"127.0.0.1","port":20777,"frequencyHz":-1,"bEnabled":true}]},"dBox":{"bEnabled":false}}"#;
        std::fs::write(dir.join("config.json"), original).unwrap();

        let first = install_wrc_telemetry_to_dir(&dir, "127.0.0.1:20789").unwrap();
        assert!(first.merged_existing);
        assert!(first.backup_created);
        assert!(dir.join("udp").join("sim_trigger_haptics.json").exists());
        assert_eq!(
            std::fs::read_to_string(dir.join("config.backup.json")).unwrap(),
            original
        );

        let second = install_wrc_telemetry_to_dir(&dir, "127.0.0.1:20789").unwrap();
        assert!(second.merged_existing);
        assert!(!second.backup_created);
        assert_eq!(
            std::fs::read_to_string(dir.join("config.backup.json")).unwrap(),
            original
        );

        let updated: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("config.json")).unwrap())
                .unwrap();
        let packets = updated["udp"]["packets"].as_array().unwrap();
        assert_eq!(packets.len(), 6);
        assert_eq!(packets[0]["structure"].as_str(), Some("custom_tool"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}

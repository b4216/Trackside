//! Generic schema-driven settings loader for standalone plugins in `trackside_plugins\`.
//!
//! Any plugin can drop a `<name>.menu.cfg` file inside `trackside_plugins\` to expose
//! toggles, choice buttons, read-only info lines, and reset buttons under Trackside's
//! **Plugins -> Local plugins** section without Trackside needing any plugin-specific code.
//!
//! Schema format:
//! ```ini
//! # comments and blank lines are ignored
//! title=My Plugin
//! dll=my_plugin.dll
//! config=my_plugin.cfg
//! toggle|<key>|<label>|<default_bool>[|<help>]
//! choice|<key>|<label>|<default_val>|<opt1,opt2,...>[|<help>]
//! info|<label>|<key1,key2,...>|<unset_text>
//! text|<key>|<label>|<default>[|<placeholder>][|<help>]
//! secret|<key>|<label>|<default>[|<placeholder>][|<help>]
//! action|<label>|<action_id>[|<help>]
//! reset|<label>|<key1,key2,...>|remove
//! reset|<label>|<key1,key2,...>|set:<value>
//! ```

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResetAction {
    Remove,
    Set(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ControlSpec {
    Toggle {
        key: String,
        label: String,
        default: bool,
        help: Option<String>,
    },
    Choice {
        key: String,
        label: String,
        default: String,
        options: Vec<String>,
        help: Option<String>,
    },
    Info {
        label: String,
        keys: Vec<String>,
        unset_text: String,
    },
    Reset {
        label: String,
        keys: Vec<String>,
        action: ResetAction,
    },
    Text {
        key: String,
        label: String,
        default: String,
        placeholder: Option<String>,
        secret: bool,
        help: Option<String>,
    },
    Action {
        label: String,
        action: String,
        help: Option<String>,
    },
}

#[derive(Clone, Debug)]
pub struct PluginSchema {
    pub id: String,
    pub title: String,
    pub dll: String,
    pub config: String,
    pub controls: Vec<ControlSpec>,
}

fn parse_bool(val: &str) -> Option<bool> {
    match val.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Some(true),
        "false" | "0" | "no" | "off" => Some(false),
        _ => None,
    }
}

fn split_csv(s: &str) -> Vec<String> {
    s.split(',')
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .collect()
}

fn opt_help(parts: &[&str], idx: usize) -> Option<String> {
    parts
        .get(idx)
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
}

pub fn parse_schema(id: &str, text: &str) -> Option<PluginSchema> {
    let mut title = id.to_string();
    let mut dll = format!("{id}.dll");
    let mut config = format!("{id}.cfg");
    let mut controls = Vec::new();

    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.contains('|') {
            let parts: Vec<&str> = line.split('|').collect();
            let kind = parts[0].trim().to_ascii_lowercase();
            match kind.as_str() {
                "toggle" if parts.len() >= 4 => {
                    let key = parts[1].trim().to_string();
                    let label = parts[2].trim().to_string();
                    let default = parse_bool(parts[3]).unwrap_or(false);
                    if !key.is_empty() && !label.is_empty() {
                        controls.push(ControlSpec::Toggle {
                            key,
                            label,
                            default,
                            help: opt_help(&parts, 4),
                        });
                    }
                }
                "choice" if parts.len() >= 5 => {
                    let key = parts[1].trim().to_string();
                    let label = parts[2].trim().to_string();
                    let default = parts[3].trim().to_string();
                    let options = split_csv(parts[4]);
                    if !key.is_empty() && !label.is_empty() && !options.is_empty() {
                        controls.push(ControlSpec::Choice {
                            key,
                            label,
                            default,
                            options,
                            help: opt_help(&parts, 5),
                        });
                    }
                }
                "info" if parts.len() >= 4 => {
                    let label = parts[1].trim().to_string();
                    let keys = split_csv(parts[2]);
                    let unset_text = parts[3].trim().to_string();
                    if !label.is_empty() && !keys.is_empty() {
                        controls.push(ControlSpec::Info {
                            label,
                            keys,
                            unset_text,
                        });
                    }
                }
                "text" | "secret" if parts.len() >= 4 => {
                    let key = parts[1].trim().to_string();
                    let label = parts[2].trim().to_string();
                    let default = parts[3].trim().to_string();
                    let placeholder = opt_help(&parts, 4);
                    let help = opt_help(&parts, 5);
                    if !key.is_empty() && !label.is_empty() {
                        controls.push(ControlSpec::Text {
                            key,
                            label,
                            default,
                            placeholder,
                            secret: kind == "secret",
                            help,
                        });
                    }
                }
                "action" if parts.len() >= 3 => {
                    let label = parts[1].trim().to_string();
                    let action = parts[2].trim().to_string();
                    if !label.is_empty() && !action.is_empty() {
                        controls.push(ControlSpec::Action {
                            label,
                            action,
                            help: opt_help(&parts, 3),
                        });
                    }
                }
                "reset" if parts.len() >= 4 => {
                    let label = parts[1].trim().to_string();
                    let keys = split_csv(parts[2]);
                    let act = parts[3].trim();
                    let action = if act.eq_ignore_ascii_case("remove") {
                        Some(ResetAction::Remove)
                    } else if let Some(val) = act.strip_prefix("set:") {
                        Some(ResetAction::Set(val.trim().to_string()))
                    } else {
                        None
                    };
                    if let (false, false, Some(action)) = (label.is_empty(), keys.is_empty(), action) {
                        controls.push(ControlSpec::Reset { label, keys, action });
                    }
                }
                _ => {}
            }
        } else if let Some((k, v)) = line.split_once('=') {
            let val = v.trim();
            if val.is_empty() {
                continue;
            }
            match k.trim() {
                "title" => title = val.to_string(),
                "dll" => dll = val.to_string(),
                "config" => config = val.to_string(),
                _ => {}
            }
        }
    }

    if controls.is_empty() {
        None
    } else {
        Some(PluginSchema {
            id: id.to_string(),
            title,
            dll,
            config,
            controls,
        })
    }
}

pub fn parse_kv(text: &str) -> Vec<(String, String)> {
    let mut entries = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        if !key.is_empty() {
            kv_set(&mut entries, key, v.trim());
        }
    }
    entries
}

pub fn serialize_kv(header: &str, entries: &[(String, String)]) -> String {
    let mut out = format!("# {header} configuration (auto-saved)\n");
    for (k, v) in entries {
        out.push_str(&format!("{k}={v}\n"));
    }
    out
}

pub fn kv_get<'a>(entries: &'a [(String, String)], key: &str) -> Option<&'a str> {
    entries
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

pub fn kv_get_bool(entries: &[(String, String)], key: &str, default: bool) -> bool {
    kv_get(entries, key).and_then(parse_bool).unwrap_or(default)
}

pub fn kv_set(entries: &mut Vec<(String, String)>, key: &str, val: &str) {
    if let Some((_, v)) = entries.iter_mut().find(|(k, _)| k == key) {
        v.clear();
        v.push_str(val);
    } else {
        entries.push((key.to_string(), val.to_string()));
    }
}

pub fn kv_remove(entries: &mut Vec<(String, String)>, key: &str) {
    entries.retain(|(k, _)| k != key);
}

fn capitalize(s: &str) -> String {
    let mut ch = s.chars();
    match ch.next() {
        Some(first) => first.to_ascii_uppercase().to_string() + ch.as_str(),
        None => String::new(),
    }
}

pub fn kv_summarize(entries: &[(String, String)], keys: &[String], unset_text: &str) -> String {
    let mut parts = Vec::new();
    for k in keys {
        if let Some(v) = kv_get(entries, k) {
            let trimmed = v.trim();
            if !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("all") {
                parts.push(capitalize(trimmed));
            }
        }
    }
    if parts.is_empty() {
        unset_text.to_string()
    } else {
        parts.join(" \u{00b7} ")
    }
}

fn file_mtime(path: &PathBuf) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

struct SchemaCache {
    last_scan: Option<Instant>,
    items: Vec<PluginSchema>,
}

static SCHEMA_CACHE: OnceLock<Mutex<SchemaCache>> = OnceLock::new();
type CfgCacheMap = HashMap<String, (Option<SystemTime>, Vec<(String, String)>)>;
static CFG_CACHE: OnceLock<Mutex<CfgCacheMap>> = OnceLock::new();

pub fn schemas() -> Vec<PluginSchema> {
    let slot = SCHEMA_CACHE.get_or_init(|| {
        Mutex::new(SchemaCache {
            last_scan: None,
            items: Vec::new(),
        })
    });
    let Ok(mut cache) = slot.lock() else {
        return Vec::new();
    };
    let need_scan = cache
        .last_scan
        .map(|t| t.elapsed() >= Duration::from_secs(2))
        .unwrap_or(true);
    if need_scan {
        cache.last_scan = Some(Instant::now());
        cache.items = scan_schemas();
    }
    cache.items.clone()
}

fn scan_schemas() -> Vec<PluginSchema> {
    let dir = crate::paths::local_file("trackside_plugins");
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut files: Vec<(String, PathBuf)> = rd
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let stem = name.strip_suffix(".menu.cfg")?;
            if stem.is_empty() {
                return None;
            }
            Some((stem.to_string(), e.path()))
        })
        .collect();
    files.sort_by(|a, b| a.0.cmp(&b.0));

    let mut out = Vec::new();
    for (id, path) in files {
        if let Ok(text) = std::fs::read_to_string(&path) {
            if let Some(schema) = parse_schema(&id, &text) {
                out.push(schema);
            }
        }
    }
    out
}

pub fn is_dll_installed(dll: &str) -> bool {
    crate::paths::local_file(&format!("trackside_plugins\\{dll}")).exists()
}

pub fn load_cfg(config_name: &str) -> Vec<(String, String)> {
    let path = crate::paths::local_file(config_name);
    let mt = file_mtime(&path);
    let slot = CFG_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(mut map) = slot.lock() {
        let stale = map.get(config_name).map(|(m, _)| *m != mt).unwrap_or(true);
        if stale {
            let entries = std::fs::read_to_string(&path)
                .map(|t| parse_kv(&t))
                .unwrap_or_default();
            map.insert(config_name.to_string(), (mt, entries));
        }
        return map
            .get(config_name)
            .map(|(_, e)| e.clone())
            .unwrap_or_default();
    }
    Vec::new()
}

pub fn save_cfg(config_name: &str, title: &str, entries: Vec<(String, String)>) {
    let path = crate::paths::local_file(config_name);
    let _ = std::fs::write(&path, serialize_kv(title, &entries));
    let mt = file_mtime(&path);
    let slot = CFG_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(mut map) = slot.lock() {
        map.insert(config_name.to_string(), (mt, entries));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_parses_all_control_kinds() {
        let text = "\
# comment
title=Sample Plugin
dll=sample.dll
config=sample.cfg
toggle|enabled|Enable feature|true|Help text here
choice|mode|Mode|fast|fast,balanced,slow
info|Active filter|cat,sub|Unset
reset|Clear filter|cat,sub|set:all
reset|Reset window|win_x,win_y|remove
";
        let s = parse_schema("sample", text).expect("schema");
        assert_eq!(s.id, "sample");
        assert_eq!(s.title, "Sample Plugin");
        assert_eq!(s.dll, "sample.dll");
        assert_eq!(s.config, "sample.cfg");
        assert_eq!(s.controls.len(), 5);
        assert_eq!(
            s.controls[0],
            ControlSpec::Toggle {
                key: "enabled".into(),
                label: "Enable feature".into(),
                default: true,
                help: Some("Help text here".into()),
            }
        );
        assert_eq!(
            s.controls[1],
            ControlSpec::Choice {
                key: "mode".into(),
                label: "Mode".into(),
                default: "fast".into(),
                options: vec!["fast".into(), "balanced".into(), "slow".into()],
                help: None,
            }
        );
        assert_eq!(
            s.controls[3],
            ControlSpec::Reset {
                label: "Clear filter".into(),
                keys: vec!["cat".into(), "sub".into()],
                action: ResetAction::Set("all".into()),
            }
        );
        assert_eq!(
            s.controls[4],
            ControlSpec::Reset {
                label: "Reset window".into(),
                keys: vec!["win_x".into(), "win_y".into()],
                action: ResetAction::Remove,
            }
        );
    }

    #[test]
    fn kv_roundtrip_preserves_unknown_keys_and_resets() {
        let mut entries = parse_kv("# hdr\nenabled=true\nwin_x=120\nwin_y=40\n");
        kv_set(&mut entries, "enabled", "false");
        kv_remove(&mut entries, "win_x");
        let ser = serialize_kv("Sample", &entries);
        let parsed = parse_kv(&ser);
        assert_eq!(kv_get_bool(&parsed, "enabled", true), false);
        assert_eq!(kv_get(&parsed, "win_x"), None);
        assert_eq!(kv_get(&parsed, "win_y"), Some("40"));
    }

    #[test]
    fn kv_summarize_formats_active_and_unset() {
        let keys = vec!["a".to_string(), "b".to_string(), "c".to_string()];
        let unset = parse_kv("a=all\nb=all\nc=all\n");
        assert_eq!(kv_summarize(&unset, &keys, "Unset"), "Unset");
        let active = parse_kv("a=alpha\nb=all\nc=gamma\n");
        assert_eq!(kv_summarize(&active, &keys, "Unset"), "Alpha \u{00b7} Gamma");
    }

    #[test]
    fn schema_parses_text_secret_and_action() {
        let text = "\
title=Brain Client
text|api_url|API URL|https://example.com|Enter URL|Server endpoint
secret|api_key|API Key||Paste key|Bearer token
action|Re-ask|reask|Trigger a fresh recommendation
";
        let s = parse_schema("brain", text).expect("schema");
        assert_eq!(s.controls.len(), 3);
        assert_eq!(
            s.controls[0],
            ControlSpec::Text {
                key: "api_url".into(),
                label: "API URL".into(),
                default: "https://example.com".into(),
                placeholder: Some("Enter URL".into()),
                secret: false,
                help: Some("Server endpoint".into()),
            }
        );
        assert_eq!(
            s.controls[1],
            ControlSpec::Text {
                key: "api_key".into(),
                label: "API Key".into(),
                default: String::new(),
                placeholder: Some("Paste key".into()),
                secret: true,
                help: Some("Bearer token".into()),
            }
        );
        assert_eq!(
            s.controls[2],
            ControlSpec::Action {
                label: "Re-ask".into(),
                action: "reask".into(),
                help: Some("Trigger a fresh recommendation".into()),
            }
        );
    }
}

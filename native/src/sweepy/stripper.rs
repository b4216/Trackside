//! Protocol-compatible Sweepy state stripper & race_scenario rank decoder.

#![allow(dead_code)]

use std::io::Read;

use base64::Engine as _;
use flate2::read::GzDecoder;
use serde_json::{json, Map as JsonMap, Value as J};
use sha2::{Digest, Sha256};

const ALLOWED_TOP_KEYS: &[&str] = &[
    "chara_info",
    "home_info",
    "live_data_set",
    "unchecked_event_array",
    "race_condition_array",
    "race_start_info",
    "race_history",
    "command_result",
    "single_mode_finish_common",
    "succession_trained_chara_data",
];

const GM_EXTRA_TOP_KEYS: &[&str] = &[
    "venus_data_set",
    "single_mode_factor_select_common",
];

const LIFT_START_KEYS: &[&str] = &[
    "chara_info",
    "home_info",
    "unchecked_event_array",
    "race_condition_array",
    "race_random_program_array",
    "race_start_info",
    "race_history",
    "single_mode_finish_common",
    "venus_data_set",
    "succession_trained_chara_data",
    "single_mode_factor_select_common",
];

const PRIVATE_KEY_MARKERS: &[&str] = &[
    "viewerid",
    "steamid",
    "authkey",
    "sessionticket",
    "deviceid",
    "udid",
];

const PRIVATE_EXACT_KEYS: &[&str] = &[
    "friendcode",
    "trainername",
    "ownername",
    "ownertrainername",
];

const MAX_SCENARIO_BYTES: usize = 16 * 1024 * 1024;

fn norm_key(key: &str) -> String {
    key.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn is_private_key(key: &str) -> bool {
    let nk = norm_key(key);
    PRIVATE_EXACT_KEYS.contains(&nk.as_str())
        || PRIVATE_KEY_MARKERS.iter().any(|m| nk.contains(m))
}

fn scrub_private(val: J) -> J {
    match val {
        J::Object(map) => {
            let mut cleaned = JsonMap::with_capacity(map.len());
            for (k, v) in map {
                if is_private_key(&k) {
                    continue;
                }
                cleaned.insert(k, scrub_private(v));
            }
            J::Object(cleaned)
        }
        J::Array(arr) => J::Array(arr.into_iter().map(scrub_private).collect()),
        other => other,
    }
}

fn is_allowed_key(key: &str, scenario_id: i64) -> bool {
    if scenario_id == 5 {
        if key == "live_data_set" {
            return false;
        }
        ALLOWED_TOP_KEYS.contains(&key) || GM_EXTRA_TOP_KEYS.contains(&key)
    } else {
        ALLOWED_TOP_KEYS.contains(&key)
    }
}

pub fn strip_career_state(raw_data: &J, scenario_id_override: Option<i64>) -> J {
    let Some(raw_obj) = raw_data.as_object() else {
        return json!({});
    };

    let mut source: JsonMap<String, J> = if let Some(J::Object(inner)) = raw_obj.get("data") {
        if !raw_obj.contains_key("chara_info")
            && !raw_obj.contains_key("single_mode_start_common")
            && !raw_obj.contains_key("single_mode_load_common")
        {
            inner.clone()
        } else {
            raw_obj.clone()
        }
    } else {
        raw_obj.clone()
    };

    for wrapper_key in ["single_mode_start_common", "single_mode_load_common"] {
        if let Some(J::Object(common)) = source.get(wrapper_key).cloned() {
            for &lk in LIFT_START_KEYS {
                let missing = match source.get(lk) {
                    None | Some(J::Null) => true,
                    _ => false,
                };
                if missing {
                    if let Some(v) = common.get(lk) {
                        source.insert(lk.to_string(), v.clone());
                    }
                }
            }
        }
    }

    let eff_scen = scenario_id_override.unwrap_or_else(|| {
        source
            .get("chara_info")
            .and_then(|c| c.get("scenario_id"))
            .and_then(|s| s.as_i64())
            .filter(|&s| s > 0)
            .unwrap_or_else(|| if source.get("venus_data_set").map(|v| v.is_object()).unwrap_or(false) { 5 } else { 3 })
    });

    let mut out = JsonMap::new();
    for (k, v) in source {
        if !is_allowed_key(&k, eff_scen) {
            continue;
        }
        if k == "live_data_set" {
            if let J::Object(lds) = v {
                let mut lds_clean = JsonMap::new();
                for (lk, lv) in lds {
                    if matches!(
                        lk.as_str(),
                        "evaluation_info_array" | "not_up_parameter_info" | "not_down_parameter_info"
                    ) {
                        continue;
                    }
                    lds_clean.insert(lk, lv);
                }
                out.insert(k, J::Object(lds_clean));
                continue;
            }
        }
        if k == "race_start_info" {
            if let J::Object(rsi) = &v {
                if let Some(pid) = rsi.get("program_id").filter(|p| !p.is_null()) {
                    out.insert(k, json!({ "program_id": pid }));
                } else {
                    out.insert(k, J::Null);
                }
            } else {
                out.insert(k, J::Null);
            }
            continue;
        }
        if k == "race_history" {
            if let J::Array(arr) = v {
                let mut hist = Vec::new();
                for item in arr {
                    if let J::Object(row) = item {
                        let mut slim = JsonMap::new();
                        for fk in ["turn", "program_id", "result_rank"] {
                            if let Some(fv) = row.get(fk).filter(|x| !x.is_null()) {
                                slim.insert(fk.to_string(), fv.clone());
                            }
                        }
                        if !slim.is_empty() {
                            hist.push(J::Object(slim));
                        }
                    }
                }
                out.insert(k, J::Array(hist));
                continue;
            }
        }
        out.insert(k, v);
    }

    scrub_private(J::Object(out))
}

/// Deterministic SHA-256 hex digest of a canonicalized JSON value (keys sorted).
pub fn canonical_json_sha256(val: &J) -> String {
    let mut buf = Vec::with_capacity(4096);
    write_canonical(val, &mut buf);
    sha256_hex(&buf)
}

fn write_canonical(val: &J, out: &mut Vec<u8>) {
    match val {
        J::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            out.push(b'{');
            for (idx, k) in keys.iter().enumerate() {
                if idx > 0 {
                    out.push(b',');
                }
                let _ = serde_json::to_writer(&mut *out, k);
                out.push(b':');
                write_canonical(&map[*k], out);
            }
            out.push(b'}');
        }
        J::Array(arr) => {
            out.push(b'[');
            for (idx, item) in arr.iter().enumerate() {
                if idx > 0 {
                    out.push(b',');
                }
                write_canonical(item, out);
            }
            out.push(b']');
        }
        other => {
            let _ = serde_json::to_writer(&mut *out, other);
        }
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut s = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

/// Decode the player's finish rank (1..=18) from the gzip+base64 `race_scenario` binary.
pub fn decode_player_rank(
    race_scenario_b64: &str,
    race_horse_data: &[J],
    single_mode_chara_id: i64,
) -> Option<i32> {
    if race_scenario_b64.trim().is_empty() || race_horse_data.is_empty() {
        return None;
    }
    let mut runner_idx: Option<usize> = None;
    for row in race_horse_data {
        let Some(obj) = row.as_object() else { continue };
        let cid = obj.get("single_mode_chara_id").and_then(|v| v.as_i64())?;
        if cid == single_mode_chara_id {
            let fo = obj.get("frame_order").and_then(|v| v.as_i64())?;
            if fo >= 1 {
                runner_idx = Some((fo - 1) as usize);
                break;
            }
        }
    }
    let runner_idx = runner_idx?;

    let compressed = base64::engine::general_purpose::STANDARD
        .decode(race_scenario_b64.trim())
        .ok()?;
    let mut dec = GzDecoder::new(&compressed[..]);
    let mut payload = Vec::new();
    dec.by_ref()
        .take((MAX_SCENARIO_BYTES + 1) as u64)
        .read_to_end(&mut payload)
        .ok()?;
    if payload.len() > MAX_SCENARIO_BYTES {
        return None;
    }

    let read_i32 = |off: usize| -> Option<i32> {
        let bytes: [u8; 4] = payload.get(off..off + 4)?.try_into().ok()?;
        Some(i32::from_le_bytes(bytes))
    };

    let mut off = 0usize;
    let header_len = read_i32(off)?;
    off += 8;
    if header_len != 4 {
        return None;
    }

    // distance_diff_max (f32), horse_count (i32), horse_stride (i32), result_stride (i32)
    let horse_count = read_i32(off + 4)?;
    let result_stride = read_i32(off + 12)?;
    off += 16;
    if horse_count <= 0 || horse_count > 128 || result_stride < 4 || runner_idx >= horse_count as usize {
        return None;
    }

    let pad_frames = read_i32(off)?;
    off += 4;
    if pad_frames < 0 {
        return None;
    }
    off = off.checked_add(pad_frames as usize)?;

    let frame_count = read_i32(off)?;
    let frame_stride = read_i32(off + 4)?;
    off += 8;
    if frame_count < 0 || frame_stride < 0 {
        return None;
    }
    let frames_bytes = (frame_count as usize).checked_mul(frame_stride as usize)?;
    off = off.checked_add(frames_bytes)?;

    let pad_results = read_i32(off)?;
    off += 4;
    if pad_results < 0 {
        return None;
    }
    off = off.checked_add(pad_results as usize)?;

    let target_off = off.checked_add(runner_idx.checked_mul(result_stride as usize)?)?;
    let finish_order = read_i32(target_off)?;
    let rank = finish_order + 1;
    if (1..=18).contains(&rank) {
        Some(rank)
    } else {
        None
    }
}

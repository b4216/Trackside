//! Trackside Native Plugin API (v1).
//!
//! Exports a small, SEH-guarded C ABI from `trackside.dll` so standalone plugins in
//! `trackside_plugins\` can:
//! - subscribe to decrypted msgpack game responses and requests without competing hooks;
//! - push declarative JSON HUD specifications rendered inside Trackside's ImGui pass;
//! - receive action callbacks triggered by buttons in `*.menu.cfg` or plugin HUDs.
//!
//! All callbacks run inside `crate::seh::guard_void` so a faulting plugin cannot take
//! down the game process.

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use serde::Deserialize;

/// Current exported C-ABI version.
pub const PLUGIN_API_VERSION: u32 = 1;

/// Packet observer callback signature (decrypted msgpack bytes, valid only for the call duration).
pub type PacketCallback = unsafe extern "C" fn(data: *const u8, len: usize, user_data: *mut c_void);

/// Button/action callback signature (UTF-8 action identifier, valid only for the call duration).
pub type ActionCallback =
    unsafe extern "C" fn(action_ptr: *const u8, action_len: usize, user_data: *mut c_void);

#[derive(Clone, Copy)]
struct PacketSub {
    id: u64,
    cb: PacketCallback,
    user_data: usize,
}

#[derive(Clone, Copy)]
struct ActionSub {
    cb: ActionCallback,
    user_data: usize,
}

// ── Packet subscribers ─────────────────────────────────────────────────────────────────

static NEXT_ID: AtomicU64 = AtomicU64::new(1);
static RESP_COUNT: AtomicUsize = AtomicUsize::new(0);
static REQ_COUNT: AtomicUsize = AtomicUsize::new(0);

static RESP_SUBS: OnceLock<Mutex<Vec<PacketSub>>> = OnceLock::new();
static REQ_SUBS: OnceLock<Mutex<Vec<PacketSub>>> = OnceLock::new();

fn resp_subs() -> &'static Mutex<Vec<PacketSub>> {
    RESP_SUBS.get_or_init(|| Mutex::new(Vec::new()))
}

fn req_subs() -> &'static Mutex<Vec<PacketSub>> {
    REQ_SUBS.get_or_init(|| Mutex::new(Vec::new()))
}

fn register_packet(
    slot: &Mutex<Vec<PacketSub>>,
    count: &AtomicUsize,
    cb: PacketCallback,
    user_data: *mut c_void,
) -> u64 {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    if let Ok(mut list) = slot.lock() {
        list.push(PacketSub {
            id,
            cb,
            user_data: user_data as usize,
        });
        count.store(list.len(), Ordering::Relaxed);
        id
    } else {
        0
    }
}

fn unregister_packet(slot: &Mutex<Vec<PacketSub>>, count: &AtomicUsize, id: u64) -> bool {
    if id == 0 {
        return false;
    }
    if let Ok(mut list) = slot.lock() {
        let before = list.len();
        list.retain(|s| s.id != id);
        let removed = list.len() != before;
        count.store(list.len(), Ordering::Relaxed);
        removed
    } else {
        false
    }
}

fn dispatch_packet(slot: &Mutex<Vec<PacketSub>>, count: &AtomicUsize, slice: &[u8]) {
    if slice.is_empty() || count.load(Ordering::Relaxed) == 0 {
        return;
    }
    let snapshot: Vec<PacketSub> = match slot.lock() {
        Ok(list) => list.clone(),
        Err(_) => return,
    };
    let ptr = slice.as_ptr();
    let len = slice.len();
    for sub in snapshot {
        let cb = sub.cb;
        let ud = sub.user_data as *mut c_void;
        crate::seh::guard_void("plugin_api::packet_cb", || unsafe {
            cb(ptr, len, ud);
        });
    }
}

/// Dispatch a decrypted response buffer to all registered response subscribers.
pub fn dispatch_response(slice: &[u8]) {
    dispatch_packet(resp_subs(), &RESP_COUNT, slice);
}

/// Dispatch a decrypted request buffer to all registered request subscribers.
pub fn dispatch_request(slice: &[u8]) {
    dispatch_packet(req_subs(), &REQ_COUNT, slice);
}

// ── Action callbacks ───────────────────────────────────────────────────────────────────

static ACTION_SUBS: OnceLock<Mutex<HashMap<String, ActionSub>>> = OnceLock::new();

fn action_subs() -> &'static Mutex<HashMap<String, ActionSub>> {
    ACTION_SUBS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Invoke the registered action callback for `plugin_id` (if any) inside an SEH guard.
pub fn dispatch_action(plugin_id: &str, action: &str) {
    let sub = match action_subs().lock() {
        Ok(map) => map.get(plugin_id).copied(),
        Err(_) => return,
    };
    let Some(sub) = sub else {
        return;
    };
    let cb = sub.cb;
    let ud = sub.user_data as *mut c_void;
    let bytes = action.as_bytes();
    crate::seh::guard_void("plugin_api::action_cb", || unsafe {
        cb(bytes.as_ptr(), bytes.len(), ud);
    });
}

// ── Declarative floating HUD specs ─────────────────────────────────────────────────────

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct HudSpec {
    pub title: String,
    #[serde(default = "default_true")]
    pub visible: bool,
    #[serde(default)]
    pub width: f32,
    #[serde(default)]
    pub blocks: Vec<HudBlock>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum HudBlock {
    Header {
        text: String,
        #[serde(default)]
        tone: String,
    },
    Text {
        text: String,
        #[serde(default)]
        tone: String,
    },
    Kv {
        label: String,
        value: String,
        #[serde(default)]
        tone: String,
    },
    Chips {
        items: Vec<HudChip>,
    },
    Separator,
    Buttons {
        items: Vec<HudButton>,
    },
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct HudChip {
    pub text: String,
    #[serde(default)]
    pub tone: String,
    #[serde(default)]
    pub highlight: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct HudButton {
    pub label: String,
    pub action: String,
    #[serde(default)]
    pub primary: bool,
}

static HUD_COUNT: AtomicUsize = AtomicUsize::new(0);
static HUDS: OnceLock<Mutex<HashMap<String, HudSpec>>> = OnceLock::new();

fn huds() -> &'static Mutex<HashMap<String, HudSpec>> {
    HUDS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Snapshot of all currently visible plugin HUDs, sorted by plugin id.
pub fn active_huds() -> Vec<(String, HudSpec)> {
    if HUD_COUNT.load(Ordering::Relaxed) == 0 {
        return Vec::new();
    }
    let Ok(map) = huds().lock() else {
        return Vec::new();
    };
    let mut out: Vec<(String, HudSpec)> = map
        .iter()
        .filter(|(_, spec)| spec.visible)
        .map(|(id, spec)| (id.clone(), spec.clone()))
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

unsafe fn read_utf8<'a>(ptr: *const u8, len: usize) -> Option<&'a str> {
    if ptr.is_null() || len == 0 || len > 1024 * 1024 {
        return None;
    }
    let bytes = std::slice::from_raw_parts(ptr, len);
    std::str::from_utf8(bytes).ok()
}

// ── Exported C ABI ─────────────────────────────────────────────────────────────────────

#[no_mangle]
pub unsafe extern "C" fn trackside_plugin_api_version() -> u32 {
    PLUGIN_API_VERSION
}

#[no_mangle]
pub unsafe extern "C" fn trackside_register_response_cb(
    cb: PacketCallback,
    user_data: *mut c_void,
) -> u64 {
    register_packet(resp_subs(), &RESP_COUNT, cb, user_data)
}

#[no_mangle]
pub unsafe extern "C" fn trackside_unregister_response_cb(id: u64) -> bool {
    unregister_packet(resp_subs(), &RESP_COUNT, id)
}

#[no_mangle]
pub unsafe extern "C" fn trackside_register_request_cb(
    cb: PacketCallback,
    user_data: *mut c_void,
) -> u64 {
    register_packet(req_subs(), &REQ_COUNT, cb, user_data)
}

#[no_mangle]
pub unsafe extern "C" fn trackside_unregister_request_cb(id: u64) -> bool {
    unregister_packet(req_subs(), &REQ_COUNT, id)
}

#[no_mangle]
pub unsafe extern "C" fn trackside_hud_set_json(
    id_ptr: *const u8,
    id_len: usize,
    json_ptr: *const u8,
    json_len: usize,
) -> bool {
    let (Some(id), Some(json)) = (read_utf8(id_ptr, id_len), read_utf8(json_ptr, json_len)) else {
        return false;
    };
    let id = id.trim();
    if id.is_empty() {
        return false;
    }
    let Ok(spec) = serde_json::from_str::<HudSpec>(json) else {
        return false;
    };
    if let Ok(mut map) = huds().lock() {
        map.insert(id.to_string(), spec);
        HUD_COUNT.store(map.len(), Ordering::Relaxed);
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn trackside_hud_clear(id_ptr: *const u8, id_len: usize) -> bool {
    let Some(id) = read_utf8(id_ptr, id_len) else {
        return false;
    };
    let id = id.trim();
    if id.is_empty() {
        return false;
    }
    if let Ok(mut map) = huds().lock() {
        let removed = map.remove(id).is_some();
        HUD_COUNT.store(map.len(), Ordering::Relaxed);
        removed
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn trackside_register_action_cb(
    id_ptr: *const u8,
    id_len: usize,
    cb: ActionCallback,
    user_data: *mut c_void,
) -> bool {
    let Some(id) = read_utf8(id_ptr, id_len) else {
        return false;
    };
    let id = id.trim();
    if id.is_empty() {
        return false;
    }
    if let Ok(mut map) = action_subs().lock() {
        map.insert(
            id.to_string(),
            ActionSub {
                cb,
                user_data: user_data as usize,
            },
        );
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn trackside_unregister_action_cb(id_ptr: *const u8, id_len: usize) -> bool {
    let Some(id) = read_utf8(id_ptr, id_len) else {
        return false;
    };
    let id = id.trim();
    if id.is_empty() {
        return false;
    }
    if let Ok(mut map) = action_subs().lock() {
        map.remove(id).is_some()
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe extern "C" fn capture_len(data: *const u8, len: usize, ud: *mut c_void) {
        if !data.is_null() && !ud.is_null() {
            let slot = &mut *(ud as *mut usize);
            *slot += len;
        }
    }

    unsafe extern "C" fn capture_action(ptr: *const u8, len: usize, ud: *mut c_void) {
        if !ptr.is_null() && !ud.is_null() {
            let s = std::str::from_utf8_unchecked(std::slice::from_raw_parts(ptr, len));
            let slot = &mut *(ud as *mut String);
            *slot = s.to_string();
        }
    }

    #[test]
    fn packet_callbacks_register_dispatch_unregister() {
        let mut resp_bytes = 0usize;
        let mut req_bytes = 0usize;
        unsafe {
            assert_eq!(trackside_plugin_api_version(), 1);
            let rid = trackside_register_response_cb(capture_len, &mut resp_bytes as *mut _ as *mut c_void);
            let qid = trackside_register_request_cb(capture_len, &mut req_bytes as *mut _ as *mut c_void);
            assert!(rid > 0 && qid > 0);
            dispatch_response(b"hello");
            dispatch_request(b"abc");
            assert!(trackside_unregister_response_cb(rid));
            assert!(trackside_unregister_request_cb(qid));
            assert!(!trackside_unregister_response_cb(rid));
            dispatch_response(b"ignored");
            dispatch_request(b"ignored");
        }
        assert_eq!(resp_bytes, 5);
        assert_eq!(req_bytes, 3);
    }

    #[test]
    fn action_callback_register_dispatch_unregister() {
        let id = b"test_action_plugin";
        let mut got = String::new();
        unsafe {
            assert!(trackside_register_action_cb(
                id.as_ptr(),
                id.len(),
                capture_action,
                &mut got as *mut _ as *mut c_void
            ));
            dispatch_action("test_action_plugin", "reask");
            assert_eq!(got, "reask");
            assert!(trackside_unregister_action_cb(id.as_ptr(), id.len()));
            got.clear();
            dispatch_action("test_action_plugin", "ignored");
            assert!(got.is_empty());
        }
    }

    #[test]
    fn hud_json_set_validate_and_clear() {
        let id = b"test_hud_plugin";
        let valid = br#"{
            "title": "Sample HUD",
            "visible": true,
            "width": 320,
            "blocks": [
                {"type": "header", "text": "Turn 12", "tone": "accent"},
                {"type": "kv", "label": "Energy", "value": "80 / 100", "tone": "good"},
                {"type": "chips", "items": [{"text": "SPD +18", "highlight": true}, {"text": "STA +4"}]},
                {"type": "separator"},
                {"type": "buttons", "items": [{"label": "Re-ask", "action": "reask", "primary": true}]}
            ]
        }"#;
        let bad = br#"{"not_valid": true}"#;
        unsafe {
            assert!(!trackside_hud_set_json(id.as_ptr(), id.len(), bad.as_ptr(), bad.len()));
            assert!(trackside_hud_set_json(id.as_ptr(), id.len(), valid.as_ptr(), valid.len()));
            let list = active_huds();
            let found = list.iter().find(|(k, _)| k == "test_hud_plugin").expect("hud present");
            assert_eq!(found.1.title, "Sample HUD");
            assert_eq!(found.1.blocks.len(), 5);
            assert!(trackside_hud_clear(id.as_ptr(), id.len()));
            assert!(!active_huds().iter().any(|(k, _)| k == "test_hud_plugin"));
        }
    }
}

# Writing Plugins for Trackside

This fork of Trackside ships an automatic plugin loader and a declarative, zero-boilerplate settings UI system. Drop a DLL into `trackside_plugins\` to run custom code in the game process, and drop a companion `*.menu.cfg` schema next to it to expose live settings under **Plugins → Local plugins** without modifying Trackside itself.

---

## Folder Layout

All paths below are relative to the game folder (`<game_dir>\`, next to `UmamusumePrettyDerby.exe`):

```text
<game_dir>\
├── UmamusumePrettyDerby.exe
├── version.dll                       # Trackside loader proxy
├── trackside.dll                     # Trackside overlay
├── trackside_version.dll             # Forwarded system version.dll
├── my_plugin.cfg                     # Default config file read/written by Trackside
├── trackside-logs\
│   └── trackside-plugins.log         # Log output for SDK v3 plugins & loader notes
└── trackside_plugins\
    ├── my_plugin.dll                 # Plugin binary (auto-loaded at startup)
    └── my_plugin.menu.cfg            # Optional declarative UI schema
```

---

## How Plugin Loading Works

At startup, the `version.dll` proxy (`proxy/src/lib.rs`) runs the following sequence:

1. From `DllMain` (`DLL_PROCESS_ATTACH`), it calls `DisableThreadLibraryCalls` and spawns a background loader thread so no Rust code runs under the Windows loader lock.
2. The loader thread polls until `GameAssembly.dll` is loaded (up to ~120 seconds), then waits an additional **3-second settle window**.
3. If a staged update (`trackside.dll.new`) exists, it swaps it into `trackside.dll`.
4. It calls `LoadLibraryW` on every `*.dll` found in `<game_dir>\trackside_plugins\`.
5. It loads `trackside.dll`.

Trackside supports two kinds of plugins in `trackside_plugins\`:

### 1. Standalone Native DLLs

A standalone DLL requires no SDK or Trackside dependency. From `DllMain`, call `DisableThreadLibraryCalls` and spawn a worker thread. From that worker thread, you can safely perform file I/O, install hooks (e.g. `retour` or MinHook), and resolve IL2CPP APIs from `GameAssembly.dll`.

### 2. Hachimi SDK v3 Plugins

A plugin built against the Hachimi SDK v3 protocol exports:

```rust
#[no_mangle]
pub unsafe extern "C" fn hachimi_init(
    vtable: *const Vtable,
    version: i32,
) -> InitResult // Ok = 1, Error = 0
```

Once IL2CPP is initialized, Trackside scans `trackside_plugins\*.dll` (sorted alphabetically) and invokes `hachimi_init` with `version = 3` and a 66-slot ABI-compatible vtable (`native/src/hachimi_compat/vtable.rs`):

- **Implemented slots:**
  - `hachimi_instance`, `hachimi_get_interceptor`
  - `interceptor_hook`, `interceptor_hook_vtable`, `interceptor_get_trampoline_addr`, `interceptor_unhook` (backed by Trackside's `retour` hook engine)
  - IL2CPP reflection & runtime helpers (`il2cpp_resolve_symbol`, `il2cpp_resolve_icall`, `il2cpp_get_assembly_image`, `il2cpp_get_class`, `il2cpp_get_method*`, `il2cpp_find_nested_class`, `il2cpp_class_get_methods`, field getters/setters, `il2cpp_object_new`, `il2cpp_runtime_object_init`, `il2cpp_unbox`, `il2cpp_create_array`, `il2cpp_get_singleton_like_instance`, `il2cpp_get_main_thread`, `il2cpp_get_attached_threads`, `il2cpp_schedule_on_thread`, and `il2cpp_string_*`)
  - `log` (writes formatted `[LEVEL] target: message` lines to `trackside-logs\trackside-plugins.log`)
  - `hachimi_register_on_game_initialized` (invoked immediately since IL2CPP is already ready)
  - `hachimi_get_base_dir` (returns `<game_dir>`)
  - `hachimi_get_data_path` (returns `<game_dir>\hachimi`, creating the directory if needed)
- **Limitations & stubbed slots:**
  - `il2cpp_get_method_overload` and `il2cpp_get_method_overload_addr` resolve best-effort by method name and argument count rather than exact parameter types.
  - `hachimi_register_present_callback` returns `true` as a no-op (per-frame callbacks are not driven into the render loop).
  - `gui_*` and `android_dex_*` slots are stubbed (return `false` or `0`). Use `*.menu.cfg` to expose settings in Trackside's menu instead of `gui_*`.
- **Coexistence notes:**
  - If a DLL with the same filename is already loaded from another directory (for example, loaded by Hachimi itself), Trackside skips calling `hachimi_init` on the copy in `trackside_plugins\` to avoid double-hooking.
  - If any external SDK plugin other than `horseACT.dll` initializes via `hachimi_init`, Trackside stands down its built-in CarrotBlender UDP companion feed so the two do not double-send on port `17230`.

---

## Declarative Menu Schema (`*.menu.cfg`)

Any plugin can place a `<name>.menu.cfg` file in `trackside_plugins\` to render a native settings card under **Plugins → Local plugins**.

- Trackside scans `trackside_plugins\*.menu.cfg` sorted alphabetically by file stem (`<id>`), and refreshes the list every ~2 seconds.
- Blank lines and lines starting with `#` are ignored; leading/trailing whitespace around keys, values, and pipe-delimited fields is trimmed.
- A schema must define at least one valid control to appear.
- If `trackside_plugins\<dll>` does not exist, Trackside shows `"<dll> not installed in trackside_plugins\"` instead of rendering the controls.

### Header Metadata (`key=value`)

| Key | Default | Description |
|-----|---------|-------------|
| `title` | `<id>` (file stem) | Card heading shown in uppercase. |
| `dll` | `<id>.dll` | DLL filename checked in `trackside_plugins\`. |
| `config` | `<id>.cfg` | Config file path resolved relative to `<game_dir>\`. Use e.g. `trackside_plugins\my_plugin.cfg` to store it inside the plugins folder instead. |

### Control Definitions (`|`-delimited)

| Syntax | Description |
|--------|-------------|
| `toggle\|<key>\|<label>\|<default_bool>[\|<help>]` | Boolean switch. Reads `true`/`1`/`yes`/`on` and `false`/`0`/`no`/`off` (case-insensitive); writes `true` or `false`. Optional 5th field adds a `?` tooltip icon. |
| `choice\|<key>\|<label>\|<default_val>\|<opt1,opt2,...>[\|<help>]` | Row of option buttons. Matches the active option case-insensitively and writes the clicked option verbatim. Optional 6th field adds a `?` tooltip icon. |
| `info\|<label>\|<key1,key2,...>\|<unset_text>` | Read-only summary line. Reads each listed key, skips empty values and `"all"` (case-insensitive), capitalizes the first character of each active value, and joins them with ` · `. Displays `<unset_text>` when none are active. |
| `text\|<key>\|<label>\|<default>[\|<placeholder>][\|<help>]` | Single-line text input with a **Save** button (also saves on Enter or focus loss). |
| `secret\|<key>\|<label>\|<default>[\|<placeholder>][\|<help>]` | Same as `text`, masked with password dots (for API keys/tokens). |
| `action\|<label>\|<action_id>[\|<help>]` | Button that dispatches `<action_id>` to the plugin's registered `trackside_register_action_cb` handler. |
| `reset\|<label>\|<key1,key2,...>\|remove` | Button that removes all listed keys from the config file. |
| `reset\|<label>\|<key1,key2,...>\|set:<value>` | Button that sets all listed keys to `<value>`. |

### Config File Format & Round-Tripping

Trackside reads and writes the target `config` file as plain UTF-8 `key=value` lines:

```ini
# My Plugin configuration (auto-saved)
enabled=true
mode=balanced
internal_state=42
```

- Reads are cached by file modification time (`mtime`), so manual edits and plugin writes are picked up automatically.
- Saving rewrites `# <title> configuration (auto-saved)` followed by all entries in order, **preserving any extra/unknown keys** that your plugin wrote to the same file.

---

## Trackside Native Plugin API (`v1`)

Standalone plugins in `trackside_plugins\` can also resolve Trackside's exported C-ABI functions directly from `trackside.dll` (via `GetModuleHandleW("trackside.dll")` + `GetProcAddress`) to observe decrypted game traffic, render Trackside-styled floating HUDs, and handle button clicks from either HUDs or `*.menu.cfg` `action|` rows.

All plugin callbacks are invoked inside Trackside's SEH guard so a faulting plugin cannot crash the game.

### Exported Functions

```c
typedef void (*TracksidePacketCb)(const uint8_t* data, size_t len, void* user_data);
typedef void (*TracksideActionCb)(const uint8_t* action_ptr, size_t action_len, void* user_data);

uint32_t trackside_plugin_api_version(void); // returns 1

// Subscribe to decrypted msgpack responses / requests (buffer valid only during callback).
uint64_t trackside_register_response_cb(TracksidePacketCb cb, void* user_data);
bool     trackside_unregister_response_cb(uint64_t id);
uint64_t trackside_register_request_cb(TracksidePacketCb cb, void* user_data);
bool     trackside_unregister_request_cb(uint64_t id);

// Push or clear a declarative floating HUD (keyed by UTF-8 plugin id, matching *.menu.cfg stem).
bool     trackside_hud_set_json(const uint8_t* id_ptr, size_t id_len,
                                const uint8_t* json_ptr, size_t json_len);
bool     trackside_hud_clear(const uint8_t* id_ptr, size_t id_len);

// Receive button clicks from HUD "buttons" blocks and *.menu.cfg "action|" controls.
bool     trackside_register_action_cb(const uint8_t* id_ptr, size_t id_len,
                                      TracksideActionCb cb, void* user_data);
bool     trackside_unregister_action_cb(const uint8_t* id_ptr, size_t id_len);
```

### HUD JSON Schema

Floating HUDs are rendered inside Trackside's existing ImGui pass using the active silk theme, and automatically hide in Streamer Mode.

```json
{
  "title": "My Advisor",
  "visible": true,
  "width": 360,
  "blocks": [
    { "type": "header", "text": "Turn 12", "tone": "accent" },
    { "type": "text", "text": "Train Speed (rainbow +28)", "tone": "good" },
    { "type": "kv", "label": "Energy", "value": "64 / 100", "tone": "warn" },
    { "type": "chips", "items": [{ "text": "SPD +28", "highlight": true }, { "text": "STA +4" }] },
    { "type": "separator" },
    { "type": "buttons", "items": [{ "label": "Re-ask", "action": "reask", "primary": true }] }
  ]
}
```

Supported `tone` values: `accent`, `good`, `warn`, `bad`, `gold`, `pink`, `blue`, `dim`, or omitted/`text`.

---

## Complete Example (Standalone Rust Plugin + Live Reload)

### `trackside_plugins\my_plugin.menu.cfg`

```ini
# Schema for My Plugin
title=My Plugin
dll=my_plugin.dll
config=my_plugin.cfg

toggle|enabled|Enable plugin|true|Turns the plugin logic on or off live.
choice|mode|Mode|balanced|fast,balanced,accurate|Select runtime behavior.
info|Active preset|preset_a,preset_b|None
reset|Clear preset|preset_a,preset_b|set:all
reset|Reset window position|win_x,win_y|remove
```

### `Cargo.toml`

```toml
[package]
name = "my_plugin"
version = "0.1.0"
edition = "2021"

[lib]
crate-type = ["cdylib"]

[dependencies]
windows-sys = { version = "0.59", features = [
  "Win32_Foundation",
  "Win32_System_LibraryLoader",
] }
```

### `src/lib.rs`

```rust
use std::collections::HashMap;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use windows_sys::Win32::Foundation::HMODULE;
use windows_sys::Win32::System::LibraryLoader::{DisableThreadLibraryCalls, GetModuleFileNameW};

static ENABLED: AtomicBool = AtomicBool::new(true);

fn game_dir() -> PathBuf {
    let mut buf = [0u16; 1024];
    let n = unsafe { GetModuleFileNameW(std::ptr::null_mut(), buf.as_mut_ptr(), buf.len() as u32) } as usize;
    PathBuf::from(String::from_utf16_lossy(&buf[..n]))
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn parse_kv(text: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            map.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    map
}

fn apply_config(path: &Path) {
    let Ok(text) = std::fs::read_to_string(path) else { return };
    let kv = parse_kv(&text);
    if let Some(v) = kv.get("enabled") {
        let on = matches!(v.to_ascii_lowercase().as_str(), "true" | "1" | "yes" | "on");
        ENABLED.store(on, Ordering::Relaxed);
    }
    let _mode = kv.get("mode").map(String::as_str).unwrap_or("balanced");
    // Apply settings live here.
}

fn worker() {
    let cfg_path = game_dir().join("my_plugin.cfg");
    let mut last_mtime: Option<SystemTime> = None;

    loop {
        let mt = std::fs::metadata(&cfg_path).and_then(|m| m.modified()).ok();
        if mt != last_mtime {
            last_mtime = mt;
            apply_config(&cfg_path);
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

#[no_mangle]
pub unsafe extern "system" fn DllMain(
    hinst: HMODULE,
    reason: u32,
    _reserved: *mut c_void,
) -> i32 {
    const DLL_PROCESS_ATTACH: u32 = 1;
    if reason == DLL_PROCESS_ATTACH {
        DisableThreadLibraryCalls(hinst);
        let _ = std::thread::Builder::new().spawn(worker);
    }
    1
}
```

Compile with `cargo build --release` and copy `target\release\my_plugin.dll` alongside `my_plugin.menu.cfg` into `<game_dir>\trackside_plugins\`.

---

## Best Practices & Pitfalls

- **Never do work in `DllMain`.** Avoid file I/O, hooking, `LoadLibrary`, or locking inside `DllMain` to prevent loader-lock deadlocks. Spawn a worker thread and return `1`.
- **`config=` is relative to `<game_dir>\`, not `trackside_plugins\`.** Set `config=trackside_plugins\my_plugin.cfg` explicitly if you want your config file inside the plugins folder.
- **Skip competing ImGui / D3D11 hooks.** Trackside already hooks `Present` and owns the overlay menu. Expose settings through `*.menu.cfg` rather than creating a second overlay context.
- **Preserve unknown keys on write.** If your plugin writes back to its own `.cfg` file, update keys in place so Trackside-managed keys and plugin-internal keys coexist cleanly.
- **Parse configs tolerantly.** Accept comments (`#`), blank lines, whitespace around `=`, and common boolean strings (`true`/`false`, `1`/`0`, `yes`/`no`, `on`/`off`).

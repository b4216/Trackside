//! Trackside-styled ImGui UI for the native Sweepy Advisor:
//!  - `draw_menu_panel(ui, w)`: lives inside Insert -> Gameplay -> Sweepy Advisor
//!  - `draw_hud_window(ui)`: floating in-game overlay HUD (stays visible outside Insert menu!)

use std::sync::{Mutex, OnceLock};

use hudhook::imgui::{Condition, StyleColor, StyleVar, Ui};

use crate::overlay::{
    accent, btn, btn_primary, chip_choice, dpi, help_icon, opt_chip, opt_semibold, panel_style,
    status_dot, text_wrapped_colored, toggle_row, BAD, BLUE, DIM, GOLD, GOOD, PINK, TEXT, WARN,
};
use crate::sweepy::catalog::catalog;
use crate::sweepy::{
    check_brain, get_config, get_ui_snapshot, is_hud_open, reask_now, request_free_key,
    reset_session, update_config, PARENT_FILTER_FULL_MASKS, PARENT_FILTER_ROW_WIDTHS,
};

#[derive(Default)]
struct MenuUiState {
    key_buf: String,
    key_initialized: bool,
    skill_search: String,
    event_search: String,
    event_tab: usize, // 0=Deck, 1=Locked, 2=All
    selected_event_key: String,
    show_filters: bool,
    show_skills_events: bool,
    show_logs: bool,
}

fn ui_state() -> &'static Mutex<MenuUiState> {
    static ST: OnceLock<Mutex<MenuUiState>> = OnceLock::new();
    ST.get_or_init(|| Mutex::new(MenuUiState::default()))
}

fn category_color(cat: &str) -> [f32; 4] {
    match cat {
        "training" => [0.22, 0.85, 0.48, 1.0],
        "rest" => [0.28, 0.64, 0.96, 1.0],
        "outing" => [0.96, 0.66, 0.18, 1.0],
        "infirmary" | "error" => [0.94, 0.34, 0.34, 1.0],
        "race" => [1.0, 0.44, 0.44, 1.0],
        "event" => [0.76, 0.48, 0.96, 1.0],
        "lesson" => [0.16, 0.84, 0.84, 1.0],
        "concert" => [0.98, 0.52, 0.72, 1.0],
        "wisdom" => [0.98, 0.82, 0.24, 1.0],
        "skills" => [0.46, 0.74, 1.0, 1.0],
        "evolve" => [0.66, 0.62, 0.98, 1.0],
        "minigame" => [0.94, 0.54, 0.22, 1.0],
        "finish" => [0.38, 0.94, 0.78, 1.0],
        "searching" => WARN,
        _ => DIM,
    }
}

fn mood_info(mood: i64) -> (&'static str, [f32; 4]) {
    match mood {
        1 => ("Awful", BAD),
        2 => ("Bad", [0.98, 0.69, 0.62, 1.0]),
        3 => ("Normal", WARN),
        4 => ("Good", [0.51, 0.92, 0.92, 1.0]),
        5 => ("Great", GOOD),
        _ => ("?", DIM),
    }
}

fn summer_countdown(turn: i64) -> String {
    if turn <= 0 {
        "?".into()
    } else if turn < 37 {
        format!("{}t", 37 - turn)
    } else if turn <= 40 {
        "ACTIVE!".into()
    } else if turn < 61 {
        format!("{}t", 61 - turn)
    } else if turn <= 64 {
        "ACTIVE!".into()
    } else {
        "Done".into()
    }
}

// ── Insert Menu Panel (Gameplay -> Sweepy Advisor) ───────────────────────────

pub(crate) fn draw_menu_panel(ui: &Ui, w: f32) {
    let cfg = get_config();
    let snap = get_ui_snapshot();
    let cat = catalog();

    ui.dummy([0.0, 4.0]);
    let dot_col = match snap.brain_status.as_str() {
        "ready" => GOOD,
        "error" | "no_key" => BAD,
        _ => WARN,
    };
    status_dot(ui, dot_col, &snap.brain_detail);
    ui.same_line();
    help_icon(
        ui,
        "Queries the Sweepy Brain server directly from Trackside's native response hook (no Frida, no Python). Supports Grand Live & Grand Masters (Scoremaxxer & Parent Farmer).",
    );
    ui.dummy([0.0, 6.0]);

    if toggle_row(ui, "##sw_en", "Enable Sweepy Advisor", cfg.enabled, w) {
        let nxt = !cfg.enabled;
        update_config(|c| c.enabled = nxt, false, nxt);
    }
    if toggle_row(ui, "##sw_hud", "Show floating Sweepy HUD", cfg.show_hud, w) {
        let nxt = !cfg.show_hud;
        update_config(|c| c.show_hud = nxt, false, false);
    }
    if toggle_row(ui, "##sw_auto", "Auto-ask on every turn/event", cfg.auto_ask, w) {
        let nxt = !cfg.auto_ask;
        update_config(|c| c.auto_ask = nxt, false, false);
    }
    if toggle_row(ui, "##sw_clocks", "Burn Alarm Clocks (aim for 1st)", cfg.burn_clocks, w) {
        let nxt = !cfg.burn_clocks;
        update_config(|c| c.burn_clocks = nxt, false, false);
    }
    if toggle_row(ui, "##sw_skills", "Advise mid-career skill buys", cfg.advise_skills, w) {
        let nxt = !cfg.advise_skills;
        update_config(|c| c.advise_skills = nxt, false, false);
        reask_now();
    }

    ui.dummy([0.0, 6.0]);

    // Mode selector: Scoremaxxer / Parent Farmer
    let mode_idx = if cfg.mode == "parent_farmer" { 1 } else { 0 };
    if let Some(pick) = chip_choice(ui, "##sw_mode", &["Scoremaxxer", "Parent Farmer (GM)"], mode_idx) {
        let nxt = if pick == 1 { "parent_farmer" } else { "scoremaxxer" };
        update_config(|c| c.mode = nxt.into(), true, false);
    }

    ui.dummy([0.0, 6.0]);
    if btn_primary(ui, "##sw_reask", "Re-ask Now") {
        reask_now();
    }
    ui.same_line();
    if btn(ui, "##sw_reset", "Reset Session") {
        reset_session();
    }
    ui.same_line();
    if btn(ui, "##sw_check", "Check") {
        check_brain();
    }

    ui.dummy([0.0, 8.0]);

    // API Key row
    let Ok(mut st) = ui_state().lock() else { return };
    if !st.key_initialized || (st.key_buf.is_empty() && !cfg.api_key.is_empty()) {
        st.key_buf = cfg.api_key.clone();
        st.key_initialized = true;
    }
    ui.text_colored(DIM, "Sweepy API Key:");
    let input_w = (w - 175.0).max(120.0);
    ui.set_next_item_width(input_w);
    ui.input_text("##sw_key", &mut st.key_buf)
        .password(true)
        .hint("Paste key or click Free Key")
        .build();
    ui.same_line();
    if btn(ui, "##sw_save_key", "Save") {
        let k = st.key_buf.trim().to_string();
        update_config(|c| c.api_key = k, false, true);
    }
    ui.same_line();
    if btn(ui, "##sw_free_key", "Free Key") {
        st.key_buf.clear();
        st.key_initialized = false;
        request_free_key();
    }

    // Parent Farmer Configuration (when Parent Farmer mode active)
    if cfg.mode == "parent_farmer" {
        ui.dummy([0.0, 8.0]);
        ui.separator();
        ui.dummy([0.0, 4.0]);
        ui.text_colored(GOLD, "Parent Farmer Settings (Grand Masters)");

        // Race Schedule Preset combo
        let cur_slug = cfg.parent_config.schedule_preset.as_str();
        let cur_label = cat
            .schedule_presets
            .iter()
            .find(|p| p.slug == cur_slug)
            .map(|p| p.label.as_str())
            .unwrap_or("No Schedule (Free Train)");
        ui.text_colored(DIM, &format!("Schedule: {} ({} races)", cur_label, cfg.parent_config.race_schedule.len()));
        ui.set_next_item_width((w - 12.0).max(180.0));
        if let Some(_tok) = ui.begin_combo("##sw_parent_preset", cur_label) {
            for p in &cat.schedule_presets {
                let selected = p.slug == cur_slug;
                if ui.selectable_config(&p.label).selected(selected).build() {
                    let slug = p.slug.clone();
                    let sched = p.schedule.clone();
                    update_config(
                        |c| {
                            c.parent_config.schedule_preset = slug;
                            c.parent_config.race_schedule = sched;
                        },
                        true,
                        false,
                    );
                }
            }
        }

        ui.dummy([0.0, 4.0]);
        let f_label = if cfg.parent_config.filter_preset == "all" {
            "Spark Filters (All)"
        } else {
            "Spark Filters (Custom)"
        };
        if btn(ui, "##sw_tog_filters", f_label) {
            st.show_filters = !st.show_filters;
        }
        ui.same_line();
        let se_label = format!(
            "Skills ({}) & Locks ({})",
            cfg.parent_config.target_skills.len(),
            cfg.parent_config.event_locks.len()
        );
        if btn(ui, "##sw_tog_se", &se_label) {
            st.show_skills_events = !st.show_skills_events;
        }

        // Collapsible Spark Filters
        if st.show_filters && !cat.filter_rows.is_empty() {
            ui.dummy([0.0, 4.0]);
            if btn(ui, "##sw_flt_all", "Select All Filters") {
                update_config(
                    |c| {
                        c.parent_config.filter_masks = PARENT_FILTER_FULL_MASKS.to_vec();
                        c.parent_config.filter_preset = "all".into();
                    },
                    true,
                    false,
                );
            }
            for (r_idx, row) in cat.filter_rows.iter().enumerate() {
                let cur_mask = cfg
                    .parent_config
                    .filter_masks
                    .get(r_idx)
                    .copied()
                    .unwrap_or_else(|| PARENT_FILTER_FULL_MASKS.get(r_idx).copied().unwrap_or(1));
                ui.text_colored(GOLD, &format!("{}:", row.label));
                for (o_idx, opt) in row.options.iter().enumerate() {
                    if o_idx % 5 != 0 {
                        ui.same_line();
                    }
                    let mut checked = (cur_mask & (1u32 << opt.bit)) != 0;
                    let cb_id = format!("{}##swf_{}_{}", opt.label, r_idx, opt.bit);
                    if ui.checkbox(&cb_id, &mut checked) {
                        let mut new_masks = cfg.parent_config.filter_masks.clone();
                        while new_masks.len() < PARENT_FILTER_ROW_WIDTHS.len() {
                            new_masks.push(PARENT_FILTER_FULL_MASKS[new_masks.len()]);
                        }
                        let mut m = new_masks[r_idx];
                        if checked {
                            m |= 1u32 << opt.bit;
                        } else {
                            m &= !(1u32 << opt.bit);
                        }
                        if m == 0 {
                            m = PARENT_FILTER_FULL_MASKS[r_idx];
                        }
                        new_masks[r_idx] = m;
                        let is_all = new_masks == PARENT_FILTER_FULL_MASKS;
                        update_config(
                            |c| {
                                c.parent_config.filter_masks = new_masks;
                                c.parent_config.filter_preset = if is_all { "all".into() } else { "custom".into() };
                            },
                            true,
                            false,
                        );
                    }
                }
            }
        }

        // Collapsible Target Skills & Event Locks
        if st.show_skills_events {
            ui.dummy([0.0, 6.0]);
            let deck_skills = cat.deck_skill_ids(snap.telemetry.card_id, &snap.telemetry.support_card_ids);
            let deck_events = cat.collect_deck_events(snap.telemetry.card_id, &snap.telemetry.support_card_ids);

            ui.text_colored(GOLD, "Target Skills (priority order):");
            if !cfg.parent_config.target_skills.is_empty() {
                for (idx, &sid) in cfg.parent_config.target_skills.iter().enumerate() {
                    ui.text_colored(GOOD, &format!("{}. {}", idx + 1, cat.skill_name(sid)));
                    ui.same_line();
                    if idx > 0 && ui.small_button(&format!("^##ts_u_{sid}")) {
                        let mut nxt = cfg.parent_config.target_skills.clone();
                        nxt.swap(idx - 1, idx);
                        update_config(|c| c.parent_config.target_skills = nxt, true, false);
                    }
                    ui.same_line();
                    if idx + 1 < cfg.parent_config.target_skills.len() && ui.small_button(&format!("v##ts_d_{sid}")) {
                        let mut nxt = cfg.parent_config.target_skills.clone();
                        nxt.swap(idx, idx + 1);
                        update_config(|c| c.parent_config.target_skills = nxt, true, false);
                    }
                    ui.same_line();
                    if ui.small_button(&format!("x##ts_x_{sid}")) {
                        let mut nxt = cfg.parent_config.target_skills.clone();
                        nxt.retain(|&x| x != sid);
                        update_config(|c| c.parent_config.target_skills = nxt, true, false);
                    }
                }
            } else {
                ui.text_colored(DIM, "  None selected");
            }

            ui.set_next_item_width((w - 12.0).max(160.0));
            ui.input_text("##sw_sk_q", &mut st.skill_search)
                .hint("Search skill to add...")
                .build();
            let q = st.skill_search.trim().to_ascii_lowercase();
            let mut shown = 0usize;
            for pass in 0..2 {
                // Pass 0 = deck skills first, Pass 1 = remaining
                for sk in &cat.parent_skills {
                    let in_deck = deck_skills.contains(&sk.sid);
                    if (pass == 0) != in_deck {
                        continue;
                    }
                    if cfg.parent_config.target_skills.contains(&sk.sid) {
                        continue;
                    }
                    if !q.is_empty() && !sk.name.to_ascii_lowercase().contains(&q) {
                        continue;
                    }
                    if q.is_empty() && !in_deck && shown >= 8 {
                        break;
                    }
                    let tag = if in_deck { "[Deck] " } else { "" };
                    if ui.small_button(&format!("+ {tag}{}##add_sk_{}", sk.name, sk.sid)) {
                        let mut nxt = cfg.parent_config.target_skills.clone();
                        nxt.push(sk.sid);
                        update_config(|c| c.parent_config.target_skills = nxt, true, false);
                    }
                    shown += 1;
                    if shown >= 12 {
                        break;
                    }
                }
                if shown >= 12 {
                    break;
                }
            }

            ui.dummy([0.0, 6.0]);
            ui.text_colored(BLUE, "Event Choice Locks:");
            if let Some(pick) = chip_choice(ui, "##sw_ev_tab", &["Deck", "Locked", "All"], st.event_tab) {
                st.event_tab = pick;
            }
            ui.set_next_item_width((w - 12.0).max(160.0));
            ui.input_text("##sw_ev_q", &mut st.event_search)
                .hint("Filter events...")
                .build();

            let eq = st.event_search.trim().to_ascii_lowercase();
            let mut rows: Vec<(String, String, String, Vec<String>)> = Vec::new();
            if st.event_tab == 0 {
                for r in &deck_events {
                    rows.push((r.key.clone(), r.title.clone(), r.owner_label.clone(), r.choices.clone()));
                }
            } else if st.event_tab == 1 {
                for k in cfg.parent_config.event_locks.keys() {
                    if let Some(ev) = cat.lookup_event_by_key(k) {
                        rows.push((
                            k.clone(),
                            ev.title.clone(),
                            cat.owner_label(k, ev),
                            ev.choices.iter().map(|c| c.summary.clone()).collect(),
                        ));
                    }
                }
            } else {
                for (k, ev) in &cat.parent_overrides {
                    rows.push((
                        k.clone(),
                        ev.title.clone(),
                        cat.owner_label(k, ev),
                        ev.choices.iter().map(|c| c.summary.clone()).collect(),
                    ));
                }
                for (k, ev) in &cat.parent_events {
                    if cat.override_sids.contains(k) {
                        continue;
                    }
                    rows.push((
                        k.clone(),
                        ev.title.clone(),
                        cat.owner_label(k, ev),
                        ev.choices.iter().map(|c| c.summary.clone()).collect(),
                    ));
                }
            }

            let mut ev_shown = 0usize;
            for (k, title, owner, choices) in rows {
                if !eq.is_empty() {
                    let hay = format!("{title} {owner} {}", choices.join(" ")).to_ascii_lowercase();
                    if !hay.contains(&eq) {
                        continue;
                    }
                }
                let pinned = cfg.parent_config.event_locks.get(&k).copied();
                let pin_tag = pinned.map(|c| format!("[#{}] ", c + 1)).unwrap_or_default();
                let is_sel = st.selected_event_key == k;
                if ui
                    .selectable_config(&format!("{pin_tag}{title} — {owner}##swev_{k}"))
                    .selected(is_sel)
                    .build()
                {
                    st.selected_event_key = if is_sel { String::new() } else { k.clone() };
                }
                if st.selected_event_key == k {
                    ui.indent();
                    if ui.small_button(&format!(
                        "{}Auto##pin_auto_{k}",
                        if pinned.is_none() { "* " } else { "" }
                    )) {
                        let key_rm = k.clone();
                        update_config(
                            |c| {
                                c.parent_config.event_locks.remove(&key_rm);
                            },
                            true,
                            false,
                        );
                    }
                    for (ci, summary) in choices.iter().enumerate() {
                        let is_p = pinned == Some(ci as i32);
                        let star = if is_p { "* " } else { "" };
                        let short_s: String = summary.chars().take(65).collect();
                        if ui.small_button(&format!("{star}#{}: {short_s}##pin_{k}_{ci}", ci + 1)) {
                            let key_ins = k.clone();
                            update_config(
                                |c| {
                                    c.parent_config.event_locks.insert(key_ins, ci as i32);
                                },
                                true,
                                false,
                            );
                        }
                    }
                    ui.unindent();
                }
                ev_shown += 1;
                if ev_shown >= 15 {
                    break;
                }
            }
            if ev_shown == 0 {
                ui.text_colored(DIM, "  No matching events (open a career for Deck tab)");
            }
        }
    }

    // Recent log tail
    if !snap.logs.is_empty() {
        ui.dummy([0.0, 6.0]);
        if btn(
            ui,
            "##sw_tog_logs",
            if st.show_logs { "Hide recent log" } else { "Show recent log" },
        ) {
            st.show_logs = !st.show_logs;
        }
        if st.show_logs {
            for line in snap.logs.iter().rev().take(8).rev() {
                text_wrapped_colored(ui, DIM, line);
            }
        }
    }
}

// ── Floating In-Game Sweepy HUD Window (visible outside Insert menu!) ────────

pub(crate) fn draw_hud_window(ui: &Ui) {
    if !is_hud_open() {
        return;
    }
    let cfg = get_config();
    let snap = get_ui_snapshot();
    let d = dpi(ui);
    let (def_w, def_h) = (440.0 * d, 275.0 * d);
    let [dw, _dh] = ui.io().display_size;
    let (px, py, sw, sh) = crate::settings::win_rect("sweepy_hud")
        .map(|r| (r[0], r[1], r[2], r[3]))
        .unwrap_or(((dw - def_w - 18.0).max(14.0), 18.0, def_w, def_h));

    let _style = panel_style(ui);
    let _rounding = ui.push_style_var(StyleVar::WindowRounding(12.0));
    let _pad = ui.push_style_var(StyleVar::WindowPadding([12.0 * d, 10.0 * d]));
    let hero_col = category_color(&snap.advice.category);
    let _border = ui.push_style_color(StyleColor::Border, [hero_col[0], hero_col[1], hero_col[2], 0.65]);

    ui.window("Trackside · Sweepy Advisor##sweepy_hud")
        .position([px, py], Condition::FirstUseEver)
        .size([sw, sh], Condition::FirstUseEver)
        .title_bar(false)
        .resizable(true)
        .build(|| {
            let pos = ui.window_pos();
            let sz = ui.window_size();
            crate::settings::set_win_rect("sweepy_hud", [pos[0], pos[1], sz[0], sz[1]]);

            // Header bar: title + status + quick hide button
            {
                let _f = opt_semibold(ui, false);
                ui.text_colored(accent(), "SWEEPY ADVISOR");
            }
            ui.same_line();
            let dot_col = match snap.brain_status.as_str() {
                "ready" => GOOD,
                "error" | "no_key" => BAD,
                _ => WARN,
            };
            status_dot(ui, dot_col, &snap.brain_detail);
            let close_x = ui.window_size()[0] - 28.0 * d;
            ui.same_line_with_pos(close_x.max(120.0));
            if ui.small_button("x##sw_hud_close") {
                update_config(|c| c.show_hud = false, false, false);
            }

            ui.separator();
            ui.dummy([0.0, 2.0]);

            // Hero Advice Banner (colored accent bar on left)
            {
                let p0 = ui.cursor_screen_pos();
                let dl = ui.get_window_draw_list();
                dl.add_rect(
                    [p0[0], p0[1]],
                    [p0[0] + 5.0 * d, p0[1] + 44.0 * d],
                    hero_col,
                )
                .filled(true)
                .rounding(2.5)
                .build();
                ui.set_cursor_pos([ui.cursor_pos()[0] + 12.0 * d, ui.cursor_pos()[1]]);
                {
                    let _f = opt_semibold(ui, true);
                    text_wrapped_colored(ui, hero_col, &snap.advice.headline);
                }
                if !snap.advice.subline.is_empty() {
                    ui.set_cursor_pos([ui.cursor_pos()[0] + 12.0 * d, ui.cursor_pos()[1]]);
                    text_wrapped_colored(ui, TEXT, &snap.advice.subline);
                }
                for extra in snap.advice.extra_lines.iter().take(6) {
                    ui.set_cursor_pos([ui.cursor_pos()[0] + 12.0 * d, ui.cursor_pos()[1]]);
                    ui.text_colored(BLUE, &format!("• {extra}"));
                }
            }

            // Telemetry + Facility Strip (when a career is loaded)
            let t = &snap.telemetry;
            if t.active {
                ui.dummy([0.0, 4.0]);
                ui.separator();
                ui.dummy([0.0, 2.0]);

                let (mood_lbl, mood_col) = mood_info(t.mood);
                let e_col = if t.vital >= 55 {
                    GOOD
                } else if t.vital >= 35 {
                    WARN
                } else {
                    BAD
                };
                ui.text_colored(TEXT, &format!("{} [{}]", t.chara_name, t.scenario_label));
                ui.text_colored(e_col, &format!("HP {}/{}", t.vital, t.max_vital));
                ui.same_line();
                ui.text_colored(
                    DIM,
                    &format!("| T{} | Sum:{} | SP:{} | ", t.turn, summer_countdown(t.turn), t.sp),
                );
                ui.same_line_with_spacing(0.0, 0.0);
                ui.text_colored(mood_col, mood_lbl);

                if t.scenario_id == 5 {
                    let act_s = if t.gm_active_goddess.is_empty() {
                        String::new()
                    } else {
                        format!(" · Active: {}", t.gm_active_goddess)
                    };
                    ui.text_colored(
                        GOLD,
                        &format!(
                            "Goddesses R:{} B:{} Y:{} · Frags {}/15{act_s}",
                            t.gm_levels[0], t.gm_levels[1], t.gm_levels[2], t.gm_fragments
                        ),
                    );
                } else if t.scenario_id == 3 {
                    ui.text_colored(
                        PINK,
                        &format!(
                            "Da:{} Pa:{} Vo:{} Vi:{} Me:{} · Songs:{}",
                            t.live_perf[0], t.live_perf[1], t.live_perf[2], t.live_perf[3], t.live_perf[4],
                            t.live_mastered
                        ),
                    );
                }

                // Compact 5-facility gains strip
                ui.dummy([0.0, 3.0]);
                let labels = ["SPD", "STA", "POW", "GUT", "WIT"];
                for idx in 0..5 {
                    let is_pick = snap.advice.highlight_facility == Some(idx);
                    let f = &t.facilities[idx];
                    let (cur, _cap) = t.stats[idx];
                    let fail_s = if f.fail > 0 { format!(" {}%", f.fail) } else { String::new() };
                    let chip_txt = format!("{} {} ({:+}{})", labels[idx], cur, f.stat, fail_s);
                    let (plate, ink, brd) = if is_pick {
                        ([0.10, 0.28, 0.16, 1.0], GOOD, Some(GOOD))
                    } else {
                        ([0.12, 0.14, 0.16, 1.0], DIM, None)
                    };
                    if idx > 0 && idx != 3 {
                        ui.same_line();
                    }
                    opt_chip(ui, &chip_txt, plate, ink, brd);
                }
            }

            // Active multi-choice event panel
            if let Some(ev) = &snap.event_view {
                ui.dummy([0.0, 4.0]);
                ui.separator();
                ui.text_colored(PINK, &format!("Event: {}", ev.title));
                for ch in &ev.choices {
                    let is_pick = snap.advice.highlight_choice_slot == Some(ch.slot);
                    let col = if is_pick { GOOD } else { TEXT };
                    let prefix = if is_pick { "★ " } else { "  " };
                    text_wrapped_colored(ui, col, &format!("{prefix}Choice {}: {}", ch.slot, ch.summary));
                }
            }

            // Bottom quick action bar
            ui.dummy([0.0, 4.0]);
            ui.separator();
            ui.dummy([0.0, 2.0]);
            if ui.small_button("Re-ask##sw_q_reask") {
                reask_now();
            }
            ui.same_line();
            if ui.small_button("Reset##sw_q_reset") {
                reset_session();
            }
            ui.same_line();
            let mode_lbl = if cfg.mode == "parent_farmer" {
                "Mode: Parent##sw_q_mode"
            } else {
                "Mode: Score##sw_q_mode"
            };
            if ui.small_button(mode_lbl) {
                let nxt = if cfg.mode == "parent_farmer" { "scoremaxxer" } else { "parent_farmer" };
                update_config(|c| c.mode = nxt.into(), true, false);
            }
            ui.same_line();
            let sk_lbl = if cfg.advise_skills { "Skills: ON##sw_q_sk" } else { "Skills: OFF##sw_q_sk" };
            if ui.small_button(sk_lbl) {
                let nxt = !cfg.advise_skills;
                update_config(|c| c.advise_skills = nxt, false, false);
                reask_now();
            }
            ui.same_line();
            let ck_lbl = if cfg.burn_clocks { "Clocks: ON##sw_q_ck" } else { "Clocks: OFF##sw_q_ck" };
            if ui.small_button(ck_lbl) {
                let nxt = !cfg.burn_clocks;
                update_config(|c| c.burn_clocks = nxt, false, false);
            }
        });
}

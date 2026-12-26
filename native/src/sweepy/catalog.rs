//! Embedded Sweepy catalogs (races, Grand Live squares, Parent Farmer schedules/filters/events/skills,
//! trainee names, and terminal skill knapsack optimizer).

#![allow(dead_code)]

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::OnceLock;

use serde_json::Value as J;

const PARENT_RACES_JSON: &str = include_str!("../../../data/sweepy_parent_races.json");
const PARENT_EVENTS_JSON: &str = include_str!("../../../data/sweepy_parent_events.json");
const SKILL_CATALOG_JSON: &str = include_str!("../../../data/sweepy_skill_catalog.json");
const CHARA_NAMES_JSON: &str = include_str!("../../../data/sweepy_chara_names.json");
const RACES_JSON: &str = include_str!("../../../data/sweepy_races.json");
const SQUARES_JSON: &str = include_str!("../../../data/sweepy_squares.json");

#[derive(Debug, Clone)]
pub struct RaceInfo {
    pub program_id: i64,
    pub name: String,
    pub grade: String,
    pub track: String,
    pub distance: i64,
    pub ground: String,
}

#[derive(Debug, Clone)]
pub struct SquareInfo {
    pub title: String,
    pub effect: String,
    pub kind: String,
}

#[derive(Debug, Clone)]
pub struct FilterOption {
    pub bit: u32,
    pub label: String,
}

#[derive(Debug, Clone)]
pub struct FilterRow {
    pub key: String,
    pub label: String,
    pub options: Vec<FilterOption>,
}

#[derive(Debug, Clone)]
pub struct SchedulePreset {
    pub slug: String,
    pub label: String,
    pub schedule: BTreeMap<String, i64>,
}

#[derive(Debug, Clone)]
pub struct ParentSkillMeta {
    pub sid: i64,
    pub name: String,
    pub rarity: i32,
}

#[derive(Debug, Clone)]
pub struct ParentChoiceMeta {
    pub summary: String,
    pub skill_ids: Vec<i64>,
}

#[derive(Debug, Clone)]
pub struct ParentEventMeta {
    pub sid: i64,
    pub title: String,
    pub kind: String,
    pub owners: Vec<i64>,
    pub choices: Vec<ParentChoiceMeta>,
    pub down_skills: Vec<i64>,
}

#[derive(Debug, Clone)]
pub struct DeckEventRecord {
    pub key: String,
    pub title: String,
    pub owner_label: String,
    pub choices: Vec<String>,
}

pub struct SweepyCatalog {
    pub chara_names: HashMap<i64, String>,
    pub races: HashMap<i64, RaceInfo>,
    pub squares: HashMap<i64, SquareInfo>,
    pub skill_names: HashMap<i64, String>,

    pub filter_rows: Vec<FilterRow>,
    pub schedule_presets: Vec<SchedulePreset>,
    pub valid_turn_programs: HashMap<i64, HashSet<i64>>,

    pub parent_skills: Vec<ParentSkillMeta>,
    pub parent_skill_map: HashMap<i64, ParentSkillMeta>,
    pub parent_supports: HashMap<i64, (String, Vec<i64>)>,
    pub parent_trainees: HashMap<i64, (String, Vec<i64>)>,
    pub parent_events: HashMap<String, ParentEventMeta>,
    pub parent_overrides: HashMap<String, ParentEventMeta>,
    pub override_sids: HashSet<String>,
}

fn parse_event_meta(v: &J) -> Option<ParentEventMeta> {
    let obj = v.as_object()?;
    let sid = obj.get("sid").and_then(|x| x.as_i64()).unwrap_or(0);
    let title = obj.get("title").and_then(|x| x.as_str()).unwrap_or("").to_string();
    let kind = obj.get("kind").and_then(|x| x.as_str()).unwrap_or("").to_string();
    let owners = obj
        .get("owners")
        .and_then(|x| x.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_i64()).collect())
        .unwrap_or_default();
    let mut choices = Vec::new();
    if let Some(arr) = obj.get("ch").and_then(|x| x.as_array()) {
        for c in arr {
            let summary = c.get("s").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
            let mut skill_ids = Vec::new();
            if let Some(sk) = c.get("sk").and_then(|x| x.as_array()) {
                for row in sk {
                    if let Some(id) = row.as_array().and_then(|r| r.first()).and_then(|x| x.as_i64()) {
                        skill_ids.push(id);
                    }
                }
            }
            choices.push(ParentChoiceMeta { summary, skill_ids });
        }
    }
    let mut down_skills = Vec::new();
    if let Some(arr) = obj.get("down").and_then(|x| x.as_array()) {
        for row in arr {
            if let Some(id) = row.as_array().and_then(|r| r.first()).and_then(|x| x.as_i64()) {
                down_skills.push(id);
            }
        }
    }
    Some(ParentEventMeta {
        sid,
        title,
        kind,
        owners,
        choices,
        down_skills,
    })
}

pub fn catalog() -> &'static SweepyCatalog {
    static CAT: OnceLock<SweepyCatalog> = OnceLock::new();
    CAT.get_or_init(|| {
        let mut chara_names = HashMap::new();
        if let Ok(J::Object(map)) = serde_json::from_str::<J>(CHARA_NAMES_JSON) {
            for (k, v) in map {
                if let (Ok(id), Some(name)) = (k.parse::<i64>(), v.as_str()) {
                    chara_names.insert(id, name.to_string());
                }
            }
        }

        let mut races = HashMap::new();
        if let Ok(J::Object(map)) = serde_json::from_str::<J>(RACES_JSON) {
            for (k, v) in map {
                if let (Ok(pid), Some(obj)) = (k.parse::<i64>(), v.as_object()) {
                    races.insert(
                        pid,
                        RaceInfo {
                            program_id: pid,
                            name: obj.get("n").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                            grade: obj.get("g").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                            track: obj.get("tr").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                            distance: obj.get("d").and_then(|x| x.as_i64()).unwrap_or(0),
                            ground: obj.get("gr").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                        },
                    );
                }
            }
        }

        let mut squares = HashMap::new();
        if let Ok(J::Object(map)) = serde_json::from_str::<J>(SQUARES_JSON) {
            for (k, v) in map {
                if let (Ok(sq_id), Some(obj)) = (k.parse::<i64>(), v.as_object()) {
                    squares.insert(
                        sq_id,
                        SquareInfo {
                            title: obj.get("t").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                            effect: obj.get("e").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                            kind: obj.get("k").and_then(|x| x.as_str()).unwrap_or("lesson").to_string(),
                        },
                    );
                }
            }
        }

        let mut skill_names = HashMap::new();
        if let Ok(J::Object(root)) = serde_json::from_str::<J>(SKILL_CATALOG_JSON) {
            if let Some(J::Object(names)) = root.get("names") {
                for (k, v) in names {
                    if let (Ok(sid), Some(nm)) = (k.parse::<i64>(), v.as_str()) {
                        skill_names.insert(sid, nm.to_string());
                    }
                }
            }
        }

        let mut filter_rows = Vec::new();
        let mut schedule_presets = Vec::new();
        let mut valid_turn_programs: HashMap<i64, HashSet<i64>> = HashMap::new();
        if let Ok(J::Object(pr)) = serde_json::from_str::<J>(PARENT_RACES_JSON) {
            if let Some(arr) = pr.get("filter_rows").and_then(|x| x.as_array()) {
                for r in arr {
                    let key = r.get("key").and_then(|x| x.as_str()).unwrap_or("").to_string();
                    let label = r.get("label").and_then(|x| x.as_str()).unwrap_or(&key).to_string();
                    let mut opts = Vec::new();
                    if let Some(oarr) = r.get("options").and_then(|x| x.as_array()) {
                        for (idx, o) in oarr.iter().enumerate() {
                            let bit = o.get("bit").and_then(|x| x.as_u64()).unwrap_or(idx as u64) as u32;
                            let olbl = o.get("label").and_then(|x| x.as_str()).unwrap_or("").to_string();
                            opts.push(FilterOption { bit, label: olbl });
                        }
                    }
                    filter_rows.push(FilterRow { key, label, options: opts });
                }
            }
            if let Some(arr) = pr.get("schedule_presets").and_then(|x| x.as_array()) {
                for p in arr {
                    let slug = p.get("slug").and_then(|x| x.as_str()).unwrap_or("").to_string();
                    let label = p.get("label").and_then(|x| x.as_str()).unwrap_or(&slug).to_string();
                    let mut sched = BTreeMap::new();
                    if let Some(smap) = p.get("schedule").and_then(|x| x.as_object()) {
                        for (tk, pv) in smap {
                            if let Some(pid) = pv.as_i64() {
                                sched.insert(tk.clone(), pid);
                            }
                        }
                    }
                    schedule_presets.push(SchedulePreset { slug, label, schedule: sched });
                }
            }
            if let Some(arr) = pr.get("turns").and_then(|x| x.as_array()) {
                for trow in arr {
                    let t = trow.get("turn").and_then(|x| x.as_i64()).unwrap_or(0);
                    if t <= 0 {
                        continue;
                    }
                    let mut pids = HashSet::new();
                    if let Some(rlist) = trow.get("races").and_then(|x| x.as_array()) {
                        for r in rlist {
                            if let Some(pid) = r.get("program_id").and_then(|x| x.as_i64()) {
                                if pid > 0 {
                                    pids.insert(pid);
                                }
                            }
                        }
                    }
                    if !pids.is_empty() {
                        valid_turn_programs.insert(t, pids);
                    }
                }
            }
        }

        let mut parent_skills = Vec::new();
        let mut parent_skill_map = HashMap::new();
        let mut parent_supports = HashMap::new();
        let mut parent_trainees = HashMap::new();
        let mut parent_events = HashMap::new();
        let mut parent_overrides = HashMap::new();
        let mut override_sids = HashSet::new();
        if let Ok(J::Object(pe)) = serde_json::from_str::<J>(PARENT_EVENTS_JSON) {
            if let Some(J::Object(smap)) = pe.get("skills") {
                for (k, v) in smap {
                    if let Ok(sid) = k.parse::<i64>() {
                        let name = v.get("n").and_then(|x| x.as_str()).unwrap_or("").to_string();
                        let rarity = v.get("r").and_then(|x| x.as_i64()).unwrap_or(1) as i32;
                        let meta = ParentSkillMeta { sid, name: name.clone(), rarity };
                        skill_names.entry(sid).or_insert(name);
                        parent_skill_map.insert(sid, meta.clone());
                        parent_skills.push(meta);
                    }
                }
                parent_skills.sort_by(|a, b| b.rarity.cmp(&a.rarity).then(a.name.cmp(&b.name)));
            }
            if let Some(J::Object(sups)) = pe.get("supports") {
                for (k, v) in sups {
                    if let Ok(id) = k.parse::<i64>() {
                        let nm = v.get("n").and_then(|x| x.as_str()).unwrap_or("").to_string();
                        let evs = v
                            .get("ev")
                            .and_then(|x| x.as_array())
                            .map(|a| {
                                a.iter()
                                    .filter_map(|x| x.as_str().and_then(|s| s.parse::<i64>().ok()).or_else(|| x.as_i64()))
                                    .collect()
                            })
                            .unwrap_or_default();
                        parent_supports.insert(id, (nm, evs));
                    }
                }
            }
            if let Some(J::Object(trs)) = pe.get("trainees") {
                for (k, v) in trs {
                    if let Ok(id) = k.parse::<i64>() {
                        let nm = v.get("n").and_then(|x| x.as_str()).unwrap_or("").to_string();
                        let evs = v
                            .get("ev")
                            .and_then(|x| x.as_array())
                            .map(|a| {
                                a.iter()
                                    .filter_map(|x| x.as_str().and_then(|s| s.parse::<i64>().ok()).or_else(|| x.as_i64()))
                                    .collect()
                            })
                            .unwrap_or_default();
                        parent_trainees.insert(id, (nm, evs));
                    }
                }
            }
            if let Some(J::Object(evs)) = pe.get("events") {
                for (k, v) in evs {
                    if let Some(meta) = parse_event_meta(v) {
                        parent_events.insert(k.clone(), meta);
                    }
                }
            }
            if let Some(J::Object(ovs)) = pe.get("overrides") {
                for (k, v) in ovs {
                    if let Some(meta) = parse_event_meta(v) {
                        if let Some((sid_part, _)) = k.split_once(':') {
                            override_sids.insert(sid_part.to_string());
                        }
                        parent_overrides.insert(k.clone(), meta);
                    }
                }
            }
        }

        SweepyCatalog {
            chara_names,
            races,
            squares,
            skill_names,
            filter_rows,
            schedule_presets,
            valid_turn_programs,
            parent_skills,
            parent_skill_map,
            parent_supports,
            parent_trainees,
            parent_events,
            parent_overrides,
            override_sids,
        }
    })
}

impl SweepyCatalog {
    pub fn chara_name(&self, card_id: i64) -> String {
        if let Some(nm) = self.chara_names.get(&card_id) {
            return nm.clone();
        }
        let fallback = crate::names::chara_name(card_id);
        if !fallback.is_empty() {
            return fallback;
        }
        format!("Trainee #{card_id}")
    }

    pub fn skill_name(&self, skill_id: i64) -> String {
        if let Some(nm) = self.skill_names.get(&skill_id) {
            return nm.clone();
        }
        format!("Skill #{skill_id}")
    }

    pub fn race_info(&self, program_id: i64) -> RaceInfo {
        self.races.get(&program_id).cloned().unwrap_or(RaceInfo {
            program_id,
            name: format!("Race #{program_id}"),
            grade: String::new(),
            track: String::new(),
            distance: 0,
            ground: String::new(),
        })
    }

    pub fn square_info(&self, square_id: i64) -> SquareInfo {
        self.squares.get(&square_id).cloned().unwrap_or(SquareInfo {
            title: format!("Square #{square_id}"),
            effect: String::new(),
            kind: "lesson".into(),
        })
    }

    pub fn story_name(&self, story_id: i64) -> String {
        let from_ts = crate::event_titles::event_title(story_id);
        if !from_ts.is_empty() {
            return from_ts;
        }
        if let Some(ev) = self.parent_events.get(&story_id.to_string()) {
            if !ev.title.is_empty() {
                return ev.title.clone();
            }
        }
        format!("Event #{story_id}")
    }

    pub fn lookup_event_for_story(&self, story_id: i64, support_ids: &[i64]) -> Option<&ParentEventMeta> {
        let sid_s = story_id.to_string();
        for &scid in support_ids {
            let key = format!("{sid_s}:{scid}");
            if let Some(ev) = self.parent_overrides.get(&key) {
                return Some(ev);
            }
        }
        self.parent_events.get(&sid_s)
    }

    pub fn lookup_event_by_key(&self, key: &str) -> Option<&ParentEventMeta> {
        if let Some(ev) = self.parent_overrides.get(key) {
            return Some(ev);
        }
        if let Some((sid, owner_s)) = key.split_once(':') {
            let ev = self.parent_events.get(sid)?;
            if let Ok(oid) = owner_s.parse::<i64>() {
                if !ev.owners.is_empty() && !ev.owners.contains(&oid) {
                    return None;
                }
            }
            return Some(ev);
        }
        self.parent_events.get(key)
    }

    pub fn owner_label(&self, key: &str, ev: &ParentEventMeta) -> String {
        if let Some((_, owner_s)) = key.split_once(':') {
            if let Ok(oid) = owner_s.parse::<i64>() {
                if let Some((nm, _)) = self.parent_supports.get(&oid) {
                    return nm.clone();
                }
                if let Some((nm, _)) = self.parent_trainees.get(&oid) {
                    return nm.clone();
                }
            }
        }
        if let Some(&first) = ev.owners.first() {
            if ev.kind == "support" {
                if let Some((nm, _)) = self.parent_supports.get(&first) {
                    return if ev.owners.len() > 1 {
                        format!("{nm} (+{})", ev.owners.len() - 1)
                    } else {
                        nm.clone()
                    };
                }
            } else if ev.kind == "trainee" {
                if let Some((nm, _)) = self.parent_trainees.get(&first) {
                    return if ev.owners.len() > 1 {
                        format!("{nm} (+{})", ev.owners.len() - 1)
                    } else {
                        nm.clone()
                    };
                }
            }
        }
        if ev.kind.is_empty() { "Scenario".into() } else { ev.kind.clone() }
    }

    pub fn collect_deck_events(&self, card_id: i64, support_ids: &[i64]) -> Vec<DeckEventRecord> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();

        let mut push_key = |key: String, owner_label: String| {
            if !seen.insert(key.clone()) {
                return;
            }
            if let Some(ev) = self.lookup_event_by_key(&key) {
                out.push(DeckEventRecord {
                    key,
                    title: ev.title.clone(),
                    owner_label,
                    choices: ev.choices.iter().map(|c| c.summary.clone()).collect(),
                });
            }
        };

        if let Some((tr_name, evs)) = self.parent_trainees.get(&card_id) {
            for &sid in evs {
                push_key(sid.to_string(), tr_name.clone());
            }
        }
        for &scid in support_ids {
            if let Some((sup_name, evs)) = self.parent_supports.get(&scid) {
                for &sid in evs {
                    let ov_key = format!("{sid}:{scid}");
                    if self.parent_overrides.contains_key(&ov_key) {
                        push_key(ov_key, sup_name.clone());
                    } else {
                        push_key(sid.to_string(), sup_name.clone());
                    }
                }
            }
        }
        out
    }

    pub fn deck_skill_ids(&self, card_id: i64, support_ids: &[i64]) -> HashSet<i64> {
        let mut out = HashSet::new();
        for rec in self.collect_deck_events(card_id, support_ids) {
            if let Some(ev) = self.lookup_event_by_key(&rec.key) {
                for c in &ev.choices {
                    for &sid in &c.skill_ids {
                        out.insert(sid);
                    }
                }
                for &sid in &ev.down_skills {
                    out.insert(sid);
                }
            }
        }
        out
    }
}

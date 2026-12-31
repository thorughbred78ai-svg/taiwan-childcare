//! taiwan-childcare — 台灣托育幼兒園查詢 (unofficial, MIT, by HHHuang)
//! Data: keyless open data only. Institution-level fields only:
//! owner / person-in-charge / penalty actor names and any child or parent
//! data are dropped at ingest and never stored or served.
#[cfg(feature = "mimalloc")]
service_core::define_global_allocator!();

use axum::{
    extract::{Path, Query, State},
    http::{header, StatusCode},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

mod ai_feature;
mod ai_status;
#[allow(dead_code)]
mod pmtiles;
const PORT: u16 = 8934;
const PRESCHOOL_URLS: &[&str] = &[
    "https://cdn.jsdelivr.net/gh/kiang/ap.ece.moe.edu.tw@master/docs/preschools.json",
    "https://raw.githubusercontent.com/kiang/ap.ece.moe.edu.tw/master/docs/preschools.json",
];
const PUNISH_URLS: &[&str] = &[
    "https://cdn.jsdelivr.net/gh/kiang/ap.ece.moe.edu.tw@master/docs/punish_all.json",
    "https://raw.githubusercontent.com/kiang/ap.ece.moe.edu.tw/master/docs/punish_all.json",
];
const BABYCARE_URLS: &[&str] = &[
    "https://cdn.jsdelivr.net/gh/kiang/ncwisweb.sfaa.gov.tw@master/docs/babycare.json",
    "https://raw.githubusercontent.com/kiang/ncwisweb.sfaa.gov.tw/master/docs/babycare.json",
];
const REVOKED_TAOYUAN: &str = "https://opendata.tycg.gov.tw/api/dataset/250bf414-56b7-4045-97eb-6496b141b364/resource/909b6145-cd37-47bd-a14e-495ce594adee/download";
const REVOKED_TAICHUNG: &str = "https://newdatacenter.taichung.gov.tw/api/v1/no-auth/resource.download?rid=eaff96e1-08c1-456e-94ec-c79f43cf8963";

#[derive(Clone, Serialize, Deserialize, Default)]
struct Institution {
    id: String,
    kind: String, // preschool | nursery
    name: String,
    city: String,
    town: String,
    #[serde(rename = "type")]
    typ: String,
    address: String,
    phone: String,
    capacity: Option<i64>,       // approved capacity (核定名額/收托), NOT live vacancy
    monthly_fee: Option<i64>,    // preschools only; mirror field, before subsidy deduction
    quasi_public: String,        // 準公共期程 or "" ; nursery: unknown => ""
    active: Option<bool>,
    penalty_count: i64,          // aggregated records; 0 = none found, never "safe"
    penalty_latest: String,
    penalty_laws: Vec<String>,
    lat: Option<f64>,
    lng: Option<f64>,
}

#[derive(Clone, Serialize, Deserialize, Default)]
struct Revoked {
    city: String,
    town: String,
    name: String,
    revoked_date: String,
}

#[derive(Clone, Serialize, Deserialize, Default)]
struct Store {
    fetched_at: u64,
    institutions: Vec<Institution>,
    revoked: Vec<Revoked>,
    notes: Vec<String>,
}

struct App {
    store: RwLock<Store>,
    last_activity: AtomicU64,
    push_subs: RwLock<Vec<PushSubscription>>,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn data_dir() -> std::path::PathBuf {
    if let Ok(d) = std::env::var("DATA_DIR") {
        return d.into();
    }
    let exe = std::env::current_exe().unwrap_or_default();
    if let Some(p) = exe.parent().and_then(|p| p.parent()) {
        let d = p.join("data");
        if d.is_dir() {
            return d;
        }
    }
    "data".into()
}

fn curl(url: &str) -> Option<Vec<u8>> {
    let out = std::process::Command::new("curl")
        .args(["-sL", "--compressed", "--retry", "2", "--max-time", "180", "-A", "taiwan-childcare/1.0 (unofficial open-data client)", url])
        .output()
        .ok()?;
    if out.status.success() && out.stdout.len() > 100 {
        Some(out.stdout)
    } else {
        None
    }
}

fn curl_any(urls: &[&str]) -> Option<Vec<u8>> {
    urls.iter().find_map(|u| curl(u))
}

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(|x| x.as_str()).unwrap_or("").trim().to_string()
}

fn parse_preschools(bytes: &[u8], punish: &BTreeMap<String, (i64, String, Vec<String>)>) -> Vec<Institution> {
    let Ok(j) = serde_json::from_slice::<Value>(bytes) else { return vec![] };
    let Some(feats) = j.get("features").and_then(|f| f.as_array()) else { return vec![] };
    feats
        .iter()
        .map(|f| {
            let p = f.get("properties").cloned().unwrap_or(Value::Null);
            // NOTE: p["owner"] (負責人) is deliberately never read.
            let id = s(&p, "id");
            let (pc, pl, laws) = punish.get(&id).cloned().unwrap_or_default();
            let coords = f.pointer("/geometry/coordinates").and_then(|c| c.as_array());
            let pre = s(&p, "pre_public");
            Institution {
                id,
                kind: "preschool".into(),
                name: s(&p, "title"),
                city: s(&p, "city"),
                town: s(&p, "town"),
                typ: s(&p, "type"),
                address: s(&p, "address"),
                phone: s(&p, "tel"),
                capacity: s(&p, "count_approved").replace(',', "").parse().ok(),
                monthly_fee: p.get("monthly").and_then(|m| m.as_i64()).filter(|m| *m > 0),
                quasi_public: if pre == "無" { String::new() } else { pre },
                active: p.get("is_active").and_then(|a| a.as_i64()).map(|a| a == 1),
                penalty_count: pc,
                penalty_latest: pl,
                penalty_laws: laws,
                lng: coords.and_then(|c| c.first()).and_then(|v| v.as_f64()),
                lat: coords.and_then(|c| c.get(1)).and_then(|v| v.as_f64()),
            }
        })
        .filter(|i| !i.name.is_empty())
        .collect()
}

/// Aggregate penalty records per institution id. The source is keyed by
/// person name (行為人/負責人); names are dropped here and never stored.
fn parse_punish(bytes: &[u8]) -> BTreeMap<String, (i64, String, Vec<String>)> {
    let mut map: BTreeMap<String, (i64, String, Vec<String>)> = BTreeMap::new();
    let Ok(j) = serde_json::from_slice::<Value>(bytes) else { return map };
    let Some(obj) = j.as_object() else { return map };
    for records in obj.values() {
        // key (person name) intentionally unused
        if let Some(arr) = records.as_array() {
            for r in arr {
                let id = s(r, "id");
                if id.is_empty() {
                    continue;
                }
                let e = map.entry(id).or_default();
                e.0 += 1;
                let d = s(r, "date");
                if d > e.1 {
                    e.1 = d;
                }
                let law = s(r, "law");
                if !law.is_empty() && !e.2.contains(&law) && e.2.len() < 6 {
                    e.2.push(law);
                }
            }
        }
    }
    map
}

fn parse_babycare(bytes: &[u8]) -> Vec<Institution> {
    let Ok(j) = serde_json::from_slice::<Value>(bytes) else { return vec![] };
    let Some(feats) = j.get("features").and_then(|f| f.as_array()) else { return vec![] };
    feats
        .iter()
        .map(|f| {
            let p = f.get("properties").cloned().unwrap_or(Value::Null);
            let city_full = s(&p, "city"); // e.g. 新北市新店區
            let (city, town) = split_city(&city_full);
            let coords = f.pointer("/geometry/coordinates").and_then(|c| c.as_array());
            Institution {
                id: s(&p, "id"),
                kind: "nursery".into(),
                name: s(&p, "name"),
                city,
                town,
                typ: String::new(), // source has no public/private field: unknown, not guessed
                address: s(&p, "address"),
                phone: s(&p, "phone"),
                capacity: p.get("capacity").and_then(|c| c.as_i64()),
                monthly_fee: None, // no fee field in source: unknown
                quasi_public: String::new(), // unknown from this source
                active: p.get("is_active").and_then(|a| a.as_bool()),
                penalty_count: 0,
                penalty_latest: String::new(),
                penalty_laws: vec![],
                lng: coords.and_then(|c| c.first()).and_then(|v| v.as_f64()),
                lat: coords.and_then(|c| c.get(1)).and_then(|v| v.as_f64()),
            }
        })
        .filter(|i| !i.name.is_empty())
        .collect()
}

fn split_city(full: &str) -> (String, String) {
    let chars: Vec<char> = full.chars().collect();
    if chars.len() > 3 {
        (chars[..3].iter().collect(), chars[3..].iter().collect())
    } else {
        (full.to_string(), String::new())
    }
}

fn parse_revoked_taichung(bytes: &[u8]) -> Vec<Revoked> {
    let Ok(j) = serde_json::from_slice::<Value>(bytes) else { return vec![] };
    let Some(arr) = j.as_array() else { return vec![] };
    arr.iter()
        .map(|r| Revoked {
            city: s(r, "縣市"),
            town: s(r, "鄉鎮"),
            name: s(r, "幼兒園名稱"),
            revoked_date: s(r, "廢止日期"),
        })
        .filter(|r| !r.name.is_empty())
        .collect()
}

/// Taoyuan XML: repeated <element> blocks; extract text nodes in order.
fn parse_revoked_taoyuan(bytes: &[u8]) -> Vec<Revoked> {
    let text = String::from_utf8_lossy(bytes);
    let mut out = Vec::new();
    for block in text.split("<element>").skip(1) {
        let cells: Vec<String> = block
            .split('<')
            .filter_map(|part| part.split('>').nth(1))
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect();
        // header rows contain 編號/鄉鎮/幼兒園名稱 labels; data rows start with a number
        if cells.len() >= 5 && cells[0].chars().all(|c| c.is_ascii_digit()) {
            out.push(Revoked {
                city: "桃園市".into(),
                town: cells[1].clone(),
                name: cells[2].clone(),
                revoked_date: cells.get(4).cloned().unwrap_or_default(),
            });
        }
    }
    out
}

fn fetch_store() -> Store {
    // Parallel fetch: mirrors can be slow; never block startup on them.
    let t_punish = std::thread::spawn(|| curl_any(PUNISH_URLS));
    let t_pre = std::thread::spawn(|| curl_any(PRESCHOOL_URLS));
    let t_baby = std::thread::spawn(|| curl_any(BABYCARE_URLS));
    let t_tc = std::thread::spawn(|| curl(REVOKED_TAICHUNG));
    let t_ty = std::thread::spawn(|| curl(REVOKED_TAOYUAN));
    let mut notes = Vec::new();
    let punish = match t_punish.join().ok().flatten() {
        Some(b) => parse_punish(&b),
        None => {
            notes.push("punish fetch failed".into());
            BTreeMap::new()
        }
    };
    let mut institutions = Vec::new();
    match t_pre.join().ok().flatten() {
        Some(b) => institutions.extend(parse_preschools(&b, &punish)),
        None => notes.push("preschools fetch failed".into()),
    }
    match t_baby.join().ok().flatten() {
        Some(b) => institutions.extend(parse_babycare(&b)),
        None => notes.push("babycare fetch failed".into()),
    }
    let mut revoked = Vec::new();
    match t_tc.join().ok().flatten() {
        Some(b) => revoked.extend(parse_revoked_taichung(&b)),
        None => notes.push("revoked taichung fetch failed".into()),
    }
    match t_ty.join().ok().flatten() {
        Some(b) => revoked.extend(parse_revoked_taoyuan(&b)),
        None => notes.push("revoked taoyuan fetch failed".into()),
    }
    Store { fetched_at: now(), institutions, revoked, notes }
}

fn cache_path() -> std::path::PathBuf {
    data_dir().join("cache.json")
}

fn load_cache() -> Option<Store> {
    let b = std::fs::read(cache_path()).ok()?;
    let st = serde_json::from_slice::<Store>(&b).ok()?;
    if st.institutions.is_empty() {
        None
    } else {
        Some(st)
    }
}

fn save_cache(st: &Store) {
    let _ = std::fs::create_dir_all(data_dir());
    if let Ok(b) = serde_json::to_vec(st) {
        let _ = std::fs::write(cache_path(), b);
    }
}

#[derive(Deserialize, Default)]
struct Filter {
    q: Option<String>,
    city: Option<String>,
    kind: Option<String>,
    #[serde(rename = "type")]
    typ: Option<String>,
    quasi: Option<String>,
    penalty: Option<String>,
    max_fee: Option<i64>,
    min_capacity: Option<i64>,
    limit: Option<usize>,
}

fn apply_filter<'a>(items: &'a [Institution], f: &Filter) -> Vec<&'a Institution> {
    items
        .iter()
        .filter(|i| {
            if let Some(q) = &f.q {
                if !q.is_empty() && !i.name.contains(q.as_str()) && !i.address.contains(q.as_str()) && !i.town.contains(q.as_str()) {
                    return false;
                }
            }
            if let Some(c) = &f.city {
                if !c.is_empty() && &i.city != c {
                    return false;
                }
            }
            if let Some(k) = &f.kind {
                if !k.is_empty() && &i.kind != k {
                    return false;
                }
            }
            if let Some(t) = &f.typ {
                if !t.is_empty() && &i.typ != t {
                    return false;
                }
            }
            if f.quasi.as_deref() == Some("1") && i.quasi_public.is_empty() {
                return false;
            }
            if f.penalty.as_deref() == Some("1") && i.penalty_count == 0 {
                return false;
            }
            if let Some(mf) = f.max_fee {
                match i.monthly_fee {
                    Some(fee) if fee <= mf => {}
                    _ => return false,
                }
            }
            if let Some(mc) = f.min_capacity {
                match i.capacity {
                    Some(c) if c >= mc => {}
                    _ => return false,
                }
            }
            true
        })
        .collect()
}

async fn health(State(app): State<Arc<App>>) -> impl IntoResponse {
    app.last_activity.store(now(), Ordering::Relaxed);
    let st = app.store.read().unwrap();
    Json(json!({
        "ok": true, "service": "taiwan-childcare", "version": env!("CARGO_PKG_VERSION"),
        "port": PORT, "fetched_at": st.fetched_at,
        "institutions": st.institutions.len(), "revoked": st.revoked.len(),
        "pwa": true, "push_enabled": vapid_public_key().is_some(),
        "notes": st.notes,
    }))
}

async fn institutions(State(app): State<Arc<App>>, Query(f): Query<Filter>) -> impl IntoResponse {
    app.last_activity.store(now(), Ordering::Relaxed);
    let st = app.store.read().unwrap();
    let all = apply_filter(&st.institutions, &f);
    let total = all.len();
    let limit = f.limit.unwrap_or(200).min(2000);
    let page: Vec<&Institution> = all.into_iter().take(limit).collect();
    Json(json!({
        "total": total, "returned": page.len(), "fetched_at": st.fetched_at,
        "disclaimer": "penalty_count=0 means no record found in source, NOT safe. capacity is approved capacity, NOT live vacancy.",
        "items": page,
    }))
}

async fn summary(State(app): State<Arc<App>>) -> impl IntoResponse {
    app.last_activity.store(now(), Ordering::Relaxed);
    let st = app.store.read().unwrap();
    #[derive(Default)]
    struct Agg {
        preschool: i64,
        nursery: i64,
        public: i64,
        nonprofit: i64,
        private: i64,
        quasi: i64,
        capacity: i64,
        penalty_institutions: i64,
        penalty_records: i64,
        fees: Vec<i64>,
    }
    let mut by_city: BTreeMap<String, Agg> = BTreeMap::new();
    for i in &st.institutions {
        let a = by_city.entry(i.city.clone()).or_default();
        if i.kind == "preschool" {
            a.preschool += 1;
        } else {
            a.nursery += 1;
        }
        match i.typ.as_str() {
            "公立" => a.public += 1,
            "非營利" => a.nonprofit += 1,
            "私立" => a.private += 1,
            _ => {}
        }
        if !i.quasi_public.is_empty() {
            a.quasi += 1;
        }
        a.capacity += i.capacity.unwrap_or(0);
        if i.penalty_count > 0 {
            a.penalty_institutions += 1;
            a.penalty_records += i.penalty_count;
        }
        if let Some(fee) = i.monthly_fee {
            a.fees.push(fee);
        }
    }
    let cities: Vec<Value> = by_city
        .into_iter()
        .map(|(city, mut a)| {
            a.fees.sort_unstable();
            let median = if a.fees.is_empty() { None } else { Some(a.fees[a.fees.len() / 2]) };
            json!({
                "city": city, "preschool": a.preschool, "nursery": a.nursery,
                "public": a.public, "nonprofit": a.nonprofit, "private": a.private,
                "quasi_public": a.quasi, "approved_capacity": a.capacity,
                "penalty_institutions": a.penalty_institutions,
                "penalty_records": a.penalty_records, "median_monthly_fee": median,
            })
        })
        .collect();
    Json(json!({"fetched_at": st.fetched_at, "cities": cities, "revoked_total": st.revoked.len()}))
}

async fn revoked(State(app): State<Arc<App>>, Query(f): Query<Filter>) -> impl IntoResponse {
    app.last_activity.store(now(), Ordering::Relaxed);
    let st = app.store.read().unwrap();
    let q = f.q.unwrap_or_default();
    let items: Vec<&Revoked> = st
        .revoked
        .iter()
        .filter(|r| q.is_empty() || r.name.contains(&q) || r.city.contains(&q))
        .take(f.limit.unwrap_or(200).min(2000))
        .collect();
    Json(json!({
        "total": st.revoked.len(), "returned": items.len(),
        "coverage": "Only Taoyuan & Taichung publish machine-readable revoked lists on data.gov.tw; absence elsewhere is unknown, NOT proof of good standing.",
        "items": items,
    }))
}

/// Central-government subsidy reference table (static, sourced; local
/// top-ups excluded). Amounts verified 2026-12 against MOHW/MOE scheme
/// descriptions; always confirm with the competent authority.
fn subsidy_table() -> Value {
    json!({
        "as_of": "2026-12-26",
        "note_zh": "中央金額，地方加碼未含；資格與金額以主管機關公告為準。育兒津貼與托育補助不可併領。",
        "note_en": "Central-government amounts only; local top-ups excluded. Confirm eligibility with the competent authority. Childcare allowance and care subsidy cannot be claimed together.",
        "childcare_allowance": {"age": "0-5 (under 2: MOHW; 2 to under 5: MOE)", "monthly_by_birth_order": [5000, 6000, 7000]},
        "nursery_subsidy": {
            "age": "under 3 (enrolled before age 2 may continue)",
            "public": {"general": [7000, 8000, 9000], "middle_low_income": [9000, 10000, 11000], "low_income_or_disadvantaged": [11000, 12000, 13000]},
            "quasi_public": {"general": [13000, 14000, 15000], "middle_low_income": [15000, 16000, 17000], "low_income_or_disadvantaged": [17000, 18000, 19000]}
        },
        "preschool_parent_monthly_cap": {
            "age": "2 to elementary school entry",
            "public": [1000, 0, 0], "nonprofit": [2000, 1000, 0], "quasi_public": [3000, 2000, 1000],
            "low_or_middle_low_income": 0,
            "excludes_zh": "不含學生團體保險、交通、家長會、延長照顧等費用",
            "excludes_en": "Excludes student insurance, transport, parent-association and extended-care fees"
        },
        "sources": [
            "https://www.sfaa.gov.tw/SFAA/Pages/List.aspx?nodeid=32",
            "https://www.ece.moe.edu.tw/ch/",
            "https://newpopstrategy.ndc.gov.tw/Content_List.aspx?n=97036104467C10DE"
        ]
    })
}

#[derive(Deserialize)]
struct SubsidyQuery {
    mode: String, // allowance | nursery_public | nursery_quasi | preschool_public | preschool_nonprofit | preschool_quasi
    birth_order: Option<usize>,
    income: Option<String>, // general | middle_low | low
}

async fn subsidy(Query(q): Query<SubsidyQuery>) -> impl IntoResponse {
    let idx = q.birth_order.unwrap_or(1).clamp(1, 3) - 1;
    let income = q.income.as_deref().unwrap_or("general");
    let (amount, kind): (Option<i64>, &str) = match q.mode.as_str() {
        "allowance" => (Some([5000, 6000, 7000][idx]), "monthly_allowance"),
        "nursery_public" => {
            let base = match income { "middle_low" => 9000, "low" => 11000, _ => 7000 };
            (Some(base + idx as i64 * 1000), "monthly_subsidy")
        }
        "nursery_quasi" => {
            let base = match income { "middle_low" => 15000, "low" => 17000, _ => 13000 };
            (Some(base + idx as i64 * 1000), "monthly_subsidy")
        }
        "preschool_public" => (Some(if income == "general" { [1000, 0, 0][idx] } else { 0 }), "parent_monthly_cap"),
        "preschool_nonprofit" => (Some(if income == "general" { [2000, 1000, 0][idx] } else { 0 }), "parent_monthly_cap"),
        "preschool_quasi" => (Some(if income == "general" { [3000, 2000, 1000][idx] } else { 0 }), "parent_monthly_cap"),
        _ => (None, "unknown_mode"),
    };
    let status = if amount.is_some() { StatusCode::OK } else { StatusCode::BAD_REQUEST };
    (status, Json(json!({"mode": q.mode, "birth_order": idx + 1, "income": income, "amount_twd": amount, "kind": kind, "table": subsidy_table()})))
}

async fn sources() -> impl IntoResponse {
    Json(json!({
        "unofficial": true,
        "sources": [
            {"name_zh": "全國教保資訊網幼兒園基本資料/裁罰（kiang 開源鏡像，CC-BY 標示）", "name_en": "National ECEC preschool & penalty data (kiang open mirror, CC-BY attribution)", "official": "https://ap.ece.moe.edu.tw/webecems/pubSearch.aspx", "mirror": "https://github.com/kiang/ap.ece.moe.edu.tw"},
            {"name_zh": "兒童托育媒合平台托嬰中心（kiang 開源鏡像，CC-BY 標示）", "name_en": "Childcare matching platform nurseries (kiang open mirror, CC-BY attribution)", "official": "https://ncwisweb.sfaa.gov.tw/home/childcare-center", "mirror": "https://github.com/kiang/ncwisweb.sfaa.gov.tw"},
            {"name_zh": "教育部幼兒園名錄（政府資料開放平臺 6086，交叉核對用）", "name_en": "MOE kindergarten directory (data.gov.tw dataset 6086, cross-check)", "official": "https://data.gov.tw/dataset/6086"},
            {"name_zh": "桃園市/臺中市撤銷及廢止立案幼兒園名冊（data.gov.tw 25926/84059）", "name_en": "Taoyuan/Taichung revoked preschool lists (data.gov.tw 25926/84059)", "official": "https://data.gov.tw/dataset/25926"}
        ],
        "privacy": "Institution-level fields only. Owner/actor names dropped at ingest; no child or parent data is ever collected.",
        "unknowns": [
            "Live vacancy is not published keylessly: capacity shown is approved capacity only.",
            "Nursery fees and quasi-public status are not in the nursery source: shown as unknown.",
            "No penalty record found does NOT mean safe; revoked lists cover only 2 cities in machine-readable form."
        ]
    }))
}

fn csv_escape(v: &str) -> String {
    tw_data_utils::csv_escape(v)
}

async fn export_csv(State(app): State<Arc<App>>, Query(f): Query<Filter>) -> impl IntoResponse {
    app.last_activity.store(now(), Ordering::Relaxed);
    let st = app.store.read().unwrap();
    let mut out = String::from("kind,name,city,town,type,address,phone,approved_capacity,monthly_fee_twd,quasi_public,active,penalty_count,penalty_latest,lat,lng\n");
    for i in apply_filter(&st.institutions, &f).into_iter().take(20000) {
        let row = [
            i.kind.clone(), i.name.clone(), i.city.clone(), i.town.clone(), i.typ.clone(),
            i.address.clone(), i.phone.clone(),
            i.capacity.map(|c| c.to_string()).unwrap_or_default(),
            i.monthly_fee.map(|c| c.to_string()).unwrap_or_default(),
            i.quasi_public.clone(),
            i.active.map(|a| a.to_string()).unwrap_or_default(),
            i.penalty_count.to_string(), i.penalty_latest.clone(),
            i.lat.map(|v| v.to_string()).unwrap_or_default(),
            i.lng.map(|v| v.to_string()).unwrap_or_default(),
        ];
        out.push_str(&row.iter().map(|c| csv_escape(c)).collect::<Vec<_>>().join(","));
        out.push('\n');
    }
    (
        [(header::CONTENT_TYPE, "text/csv; charset=utf-8"),
         (header::CONTENT_DISPOSITION, "attachment; filename=\"taiwan-childcare.csv\"")],
        out,
    )
}

async fn refresh(State(app): State<Arc<App>>) -> impl IntoResponse {
    app.last_activity.store(now(), Ordering::Relaxed);
    let st = tokio::task::spawn_blocking(fetch_store).await.unwrap_or_default();
    let n = st.institutions.len();
    if n > 0 {
        let _ = std::fs::create_dir_all(data_dir());
        if let Ok(b) = serde_json::to_vec(&st) {
            let _ = std::fs::write(cache_path(), b);
        }
        *app.store.write().unwrap() = st;
    }
    Json(json!({"ok": n > 0, "institutions": n}))
}

async fn index(State(app): State<Arc<App>>) -> impl IntoResponse {
    app.last_activity.store(now(), Ordering::Relaxed);
    Html(include_str!("index.html"))
}



// ---- v1.3.0 PWA offline + Web Push framework ----
// Manifest / service worker / offline page / icons are embedded so the
// single binary stays self-contained. The service worker precaches the
// app shell and serves same-origin API GETs stale-while-revalidate;
// cross-origin map tiles/CDN are network-only (offline map may be blank).
// Web Push: the VAPID *public* key comes from VAPID_PUBLIC_KEY only.
// When unset, push is honestly reported as cannot_judge / not enabled
// and subscriptions are refused (never a faked success). When set,
// subscriptions are stored locally only; this service never sends a
// push itself (no VAPID private key is read or held here).

#[derive(Clone, Serialize, Deserialize, Default)]
struct PushKeys {
    p256dh: String,
    auth: String,
}

#[derive(Clone, Serialize, Deserialize, Default)]
struct PushSubscription {
    endpoint: String,
    #[serde(default, rename = "expirationTime")]
    expiration_time: Option<Value>,
    keys: PushKeys,
}

fn vapid_public_key() -> Option<String> {
    std::env::var("VAPID_PUBLIC_KEY")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn push_subs_path() -> std::path::PathBuf {
    data_dir().join("push_subscriptions.json")
}

fn load_push_subs() -> Vec<PushSubscription> {
    std::fs::read(push_subs_path())
        .ok()
        .and_then(|b| serde_json::from_slice::<Vec<PushSubscription>>(&b).ok())
        .unwrap_or_default()
}

fn save_push_subs(subs: &[PushSubscription]) -> bool {
    // Local file only (data/ is gitignored); endpoints/keys are never
    // logged or returned by any endpoint.
    if std::fs::create_dir_all(data_dir()).is_err() {
        return false;
    }
    let Ok(bytes) = serde_json::to_vec(subs) else { return false };
    let tmp = data_dir().join("push_subscriptions.json.tmp");
    if std::fs::write(&tmp, &bytes).is_err() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&tmp, push_subs_path()).is_ok()
}

/// Validate a browser PushSubscription shape. Pure function for tests.
/// Push endpoints are https URLs issued by the browser push service;
/// anything else is refused rather than stored.
fn validate_subscription(sub: &PushSubscription) -> Result<(), &'static str> {
    if !sub.endpoint.starts_with("https://") || sub.endpoint.len() > 2048 {
        return Err("endpoint must be an https URL");
    }
    if sub.keys.p256dh.is_empty() || sub.keys.p256dh.len() > 512 {
        return Err("keys.p256dh missing or too long");
    }
    if sub.keys.auth.is_empty() || sub.keys.auth.len() > 256 {
        return Err("keys.auth missing or too long");
    }
    Ok(())
}

fn push_status_json(app: &Arc<App>) -> Value {
    let key = vapid_public_key();
    let enabled = key.is_some();
    json!({
        "enabled": enabled,
        "status": if enabled { "enabled" } else { "cannot_judge" },
        "vapid_public_key": key,
        "subscriptions": app.push_subs.read().unwrap().len(),
        "push_sent": false,
        "note_zh": if enabled {
            "推播訂閱已啟用：訂閱僅儲存於本機，本服務不主動外送推播。"
        } else {
            "推播未啟用（cannot_judge）：伺服器未設定 VAPID_PUBLIC_KEY，無法訂閱，也不會假造推播成功。"
        },
        "note_en": if enabled {
            "Push subscription is enabled: subscriptions are stored locally only; this service does not send pushes itself."
        } else {
            "Push is not enabled (cannot_judge): VAPID_PUBLIC_KEY is not set on the server, so subscribing is unavailable and no push success is faked."
        },
    })
}

async fn push_status(State(app): State<Arc<App>>) -> impl IntoResponse {
    touch(&app);
    Json(push_status_json(&app))
}

async fn push_subscribe(
    State(app): State<Arc<App>>,
    Json(sub): Json<PushSubscription>,
) -> Response {
    touch(&app);
    if vapid_public_key().is_none() {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({
                "ok": false, "status": "cannot_judge", "stored": false,
                "push_sent": false,
                "error_zh": "推播未啟用：未設定 VAPID_PUBLIC_KEY，訂閱未儲存。",
                "error_en": "Push not enabled: VAPID_PUBLIC_KEY is not set; subscription not stored."
            })),
        )
            .into_response();
    }
    if let Err(e) = validate_subscription(&sub) {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"ok": false, "status": "invalid", "stored": false,
                        "push_sent": false, "error_en": e})),
        )
            .into_response();
    }
    let mut subs = app.push_subs.write().unwrap();
    if let Some(existing) = subs.iter_mut().find(|s| s.endpoint == sub.endpoint) {
        *existing = sub;
    } else {
        subs.push(sub);
    }
    let count = subs.len();
    let saved = save_push_subs(&subs);
    (
        if saved { StatusCode::OK } else { StatusCode::INTERNAL_SERVER_ERROR },
        Json(json!({
            "ok": saved, "status": if saved { "stored" } else { "cannot_judge" },
            "stored": saved, "subscriptions": count, "push_sent": false,
            "note_zh": "訂閱已儲存於本機；本服務不外送推播，未寄送任何通知。",
            "note_en": "Subscription stored locally; this service sends no pushes and no notification was sent."
        })),
    )
        .into_response()
}

#[derive(Deserialize)]
struct PushUnsubscribe {
    endpoint: String,
}

async fn push_unsubscribe(
    State(app): State<Arc<App>>,
    Json(body): Json<PushUnsubscribe>,
) -> impl IntoResponse {
    touch(&app);
    let mut subs = app.push_subs.write().unwrap();
    let before = subs.len();
    subs.retain(|s| s.endpoint != body.endpoint);
    let removed = before - subs.len();
    let saved = save_push_subs(&subs);
    Json(json!({"ok": saved, "removed": removed, "subscriptions": subs.len(),
                "push_sent": false}))
}

async fn manifest(State(app): State<Arc<App>>) -> impl IntoResponse {
    touch(&app);
    (
        [
            (header::CONTENT_TYPE, "application/manifest+json; charset=utf-8"),
            (header::CACHE_CONTROL, "public, max-age=3600"),
        ],
        include_str!("manifest.webmanifest"),
    )
}

async fn service_worker(State(app): State<Arc<App>>) -> impl IntoResponse {
    touch(&app);
    (
        [
            (header::CONTENT_TYPE, "application/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, "no-cache"),
            (axum::http::HeaderName::from_static("service-worker-allowed"), "/"),
        ],
        include_str!("sw.js"),
    )
}

async fn offline_page(State(app): State<Arc<App>>) -> impl IntoResponse {
    touch(&app);
    Html(include_str!("offline.html"))
}

async fn icon_192(State(app): State<Arc<App>>) -> impl IntoResponse {
    touch(&app);
    ([(header::CONTENT_TYPE, "image/png"),
      (header::CACHE_CONTROL, "public, max-age=86400")],
     include_bytes!("icons/icon-192.png").as_slice())
}
async fn icon_512(State(app): State<Arc<App>>) -> impl IntoResponse {
    touch(&app);
    ([(header::CONTENT_TYPE, "image/png"),
      (header::CACHE_CONTROL, "public, max-age=86400")],
     include_bytes!("icons/icon-512.png").as_slice())
}
async fn icon_maskable_512(State(app): State<Arc<App>>) -> impl IntoResponse {
    touch(&app);
    ([(header::CONTENT_TYPE, "image/png"),
      (header::CACHE_CONTROL, "public, max-age=86400")],
     include_bytes!("icons/icon-maskable-512.png").as_slice())
}
async fn apple_touch_icon(State(app): State<Arc<App>>) -> impl IntoResponse {
    touch(&app);
    ([(header::CONTENT_TYPE, "image/png"),
      (header::CACHE_CONTROL, "public, max-age=86400")],
     include_bytes!("icons/apple-touch-icon.png").as_slice())
}

// ---- v1.2.0 OGC API - Features / WFS 2.0 / WMS 1.3 ----
// Collections = preschool (幼兒園) and nursery (托嬰中心) point layers,
// following the taiwan-water-hub template. Institution-level fields only:
// owner/actor names and child/parent data are never present (dropped at
// ingest). penalty_count=0 means no record found, never "safe"; capacity
// is approved capacity, never live vacancy; absence of a point (missing
// coordinates or upstream gaps) never means no institution exists.
// Revoked-license lists have no coordinates and are not published here.

const COLLECTIONS: &[&str] = &["preschool", "nursery"];

fn touch(app: &Arc<App>) {
    app.last_activity.store(now(), Ordering::Relaxed);
}
fn xml_escape(s: &str) -> String {
    tw_data_utils::xml_escape(s)
}
fn collection_title(cat: &str) -> (&'static str, &'static str) {
    match cat {
        "preschool" => ("幼兒園", "Preschools"),
        "nursery" => ("托嬰中心", "Nurseries (infant care centres)"),
        _ => ("", ""),
    }
}
fn parse_bbox(s: &str) -> Option<(f64, f64, f64, f64)> {
    ogc_features::parse_bbox_tuple(s)
}
fn in_bbox(i: &Institution, bb: Option<(f64, f64, f64, f64)>) -> bool {
    match bb {
        None => true,
        Some((minx, miny, maxx, maxy)) => match (i.lng, i.lat) {
            (Some(lon), Some(lat)) => lon >= minx && lon <= maxx && lat >= miny && lat <= maxy,
            _ => false,
        },
    }
}
fn feature_id(i: &Institution) -> String {
    if i.id.is_empty() { format!("{}-{}", i.kind, i.name) } else { i.id.clone() }
}
fn feature_geojson(i: &Institution) -> Value {
    let geometry = match (i.lng, i.lat) {
        (Some(lon), Some(lat)) => json!({"type":"Point","coordinates":[lon,lat]}),
        _ => Value::Null,
    };
    json!({"type":"Feature","id":feature_id(i),"geometry":geometry,
        "properties":{
            "id":feature_id(i),"kind":i.kind,"name":i.name,"city":i.city,
            "town":i.town,"type":i.typ,"address":i.address,"phone":i.phone,
            "capacity":i.capacity,"monthly_fee":i.monthly_fee,
            "quasi_public":i.quasi_public,"active":i.active,
            "penalty_count":i.penalty_count,"penalty_latest":i.penalty_latest,
            "penalty_laws":i.penalty_laws,"lat":i.lat,"lng":i.lng,"lon":i.lng}})
}
fn collection_json(cat: &str, count: usize) -> Value {
    let (zh, en) = collection_title(cat);
    json!({"id":cat,"title":format!("{en} / {zh}"),"itemType":"feature",
        "description":"Institution-level points only. penalty_count=0 means no record found, NOT safe. capacity is approved capacity, NOT live vacancy.",
        "crs":["http://www.opengis.net/def/crs/OGC/1.3/CRS84"],
        "extent":{"spatial":{"bbox":[[118.0,21.0,122.1,26.5]],
            "crs":"http://www.opengis.net/def/crs/OGC/1.3/CRS84"}},
        "numberMatched":count,
        "links":[{"href":format!("/ogc/collections/{cat}/items"),"rel":"items",
            "type":"application/geo+json","title":"Features"},
            {"href":format!("/ogc/collections/{cat}"),"rel":"self",
            "type":"application/json"}]})
}
#[derive(Deserialize, Default)]
struct OgcQ {
    limit: Option<usize>, offset: Option<usize>, bbox: Option<String>,
    q: Option<String>, city: Option<String>, town: Option<String>,
    county: Option<String>, district: Option<String>,
}
fn ogc_filter(items: &[Institution], cat: &str, q: &OgcQ) -> Vec<Institution> {
    let bb = q.bbox.as_deref().and_then(parse_bbox);
    let city = q.city.as_deref().or(q.county.as_deref());
    let town = q.town.as_deref().or(q.district.as_deref());
    items.iter()
        .filter(|i| i.kind == cat)
        .filter(|i| city.map(|c| c.is_empty() || i.city == c).unwrap_or(true))
        .filter(|i| town.map(|t| t.is_empty() || i.town == t).unwrap_or(true))
        .filter(|i| q.q.as_deref().map(|k| k.is_empty()
            || i.name.contains(k) || i.address.contains(k) || i.town.contains(k))
            .unwrap_or(true))
        .filter(|i| in_bbox(i, bb))
        .cloned().collect()
}
async fn ogc_landing(State(app): State<Arc<App>>) -> Json<Value> {
    touch(&app);
    Json(json!({"title":"Taiwan Childcare OGC API - Features",
        "description":"Preschool (幼兒園) and nursery (托嬰中心) institution points as OGC collections. Institution-level fields only; no owner/actor or child/parent data. penalty_count=0 means no record found, NOT safe; capacity is approved capacity, NOT live vacancy.",
        "links":[
            {"href":"/ogc","rel":"self","type":"application/json"},
            {"href":"/ogc/conformance","rel":"conformance","type":"application/json"},
            {"href":"/ogc/collections","rel":"data","type":"application/json"},
            {"href":"/wfs?service=WFS&version=2.0.0&request=GetCapabilities","rel":"wfs","type":"application/xml"},
            {"href":"/wms?service=WMS&version=1.3.0&request=GetCapabilities","rel":"wms","type":"application/xml"}]}))
}
async fn ogc_conformance(State(app): State<Arc<App>>) -> Json<Value> {
    touch(&app);
    Json(json!({"conformsTo":ogc_features::CONFORMANCE}))
}
async fn ogc_collections(State(app): State<Arc<App>>) -> Json<Value> {
    touch(&app);
    let st = app.store.read().unwrap();
    let cols: Vec<Value> = COLLECTIONS.iter().map(|c| collection_json(c,
        st.institutions.iter().filter(|i| &i.kind == c).count())).collect();
    Json(json!({"collections":cols,
        "links":[{"href":"/ogc/collections","rel":"self","type":"application/json"}]}))
}
async fn ogc_collection(State(app): State<Arc<App>>, Path(id): Path<String>) -> Response {
    touch(&app);
    if !COLLECTIONS.contains(&id.as_str()) {
        return (StatusCode::NOT_FOUND,
            Json(json!({"code":"NotFound","description":"unknown collection"}))).into_response();
    }
    let st = app.store.read().unwrap();
    let n = st.institutions.iter().filter(|i| i.kind == id).count();
    Json(collection_json(&id, n)).into_response()
}
async fn ogc_items(State(app): State<Arc<App>>, Path(id): Path<String>,
                   Query(q): Query<OgcQ>) -> Response {
    touch(&app);
    if !COLLECTIONS.contains(&id.as_str()) {
        return (StatusCode::NOT_FOUND,
            Json(json!({"code":"NotFound","description":"unknown collection"}))).into_response();
    }
    let rows = { let st = app.store.read().unwrap(); ogc_filter(&st.institutions, &id, &q) };
    let matched = rows.len();
    let limit = q.limit.unwrap_or(100).clamp(1, 1000);
    let offset = q.offset.unwrap_or(0);
    let page: Vec<Value> = rows.into_iter().skip(offset).take(limit)
        .map(|i| feature_geojson(&i)).collect();
    let returned = page.len();
    let mut links = vec![json!({"href":format!("/ogc/collections/{id}/items?limit={limit}&offset={offset}"),
        "rel":"self","type":"application/geo+json"})];
    if offset + returned < matched {
        links.push(json!({"href":format!("/ogc/collections/{id}/items?limit={limit}&offset={}",
            offset + returned),"rel":"next","type":"application/geo+json"}));
    }
    if offset > 0 {
        links.push(json!({"href":format!("/ogc/collections/{id}/items?limit={limit}&offset={}",
            offset.saturating_sub(limit)),"rel":"prev","type":"application/geo+json"}));
    }
    ([(header::CONTENT_TYPE, "application/geo+json")],
     Json(json!({"type":"FeatureCollection","features":page,
        "numberMatched":matched,"numberReturned":returned,"links":links}))).into_response()
}
async fn ogc_item(State(app): State<Arc<App>>, Path((id, fid)): Path<(String, String)>) -> Response {
    touch(&app);
    let st = app.store.read().unwrap();
    match st.institutions.iter().find(|i| i.kind == id && feature_id(i) == fid) {
        Some(i) => ([(header::CONTENT_TYPE, "application/geo+json")],
                    Json(feature_geojson(i))).into_response(),
        None => (StatusCode::NOT_FOUND,
            Json(json!({"code":"NotFound","description":"unknown feature"}))).into_response(),
    }
}
fn kv_lower(q: &HashMap<String, String>) -> HashMap<String, String> {
    q.iter().map(|(k, v)| (k.to_lowercase(), v.clone())).collect()
}
fn xml_response(body: String) -> Response {
    ([(header::CONTENT_TYPE, "application/xml; charset=utf-8")], body).into_response()
}
fn ows_exception(msg: &str) -> Response {
    (StatusCode::BAD_REQUEST, [(header::CONTENT_TYPE, "application/xml; charset=utf-8")],
     format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?><ows:ExceptionReport xmlns:ows=\"http://www.opengis.net/ows/1.1\" version=\"1.1.0\"><ows:Exception exceptionCode=\"InvalidParameterValue\"><ows:ExceptionText>{}</ows:ExceptionText></ows:Exception></ows:ExceptionReport>",
        xml_escape(msg))).into_response()
}
async fn wfs(State(app): State<Arc<App>>, Query(raw): Query<HashMap<String, String>>) -> Response {
    touch(&app);
    let q = kv_lower(&raw);
    let req = q.get("request").map(|s| s.to_lowercase()).unwrap_or_default();
    match req.as_str() {
        "getcapabilities" => {
            let types: String = COLLECTIONS.iter().map(|c| {
                let (zh, en) = collection_title(c);
                format!("<FeatureType><Name>childcare:{c}</Name><Title>{} / {}</Title><DefaultCRS>urn:ogc:def:crs:OGC:1.3:CRS84</DefaultCRS><WGS84BoundingBox><LowerCorner>118.0 21.0</LowerCorner><UpperCorner>122.1 26.5</UpperCorner></WGS84BoundingBox></FeatureType>",
                    xml_escape(en), xml_escape(zh))
            }).collect();
            xml_response(format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?><WFS_Capabilities xmlns=\"http://www.opengis.net/wfs/2.0\" xmlns:ows=\"http://www.opengis.net/ows/1.1\" xmlns:childcare=\"https://github.com/thorughbred78ai-svg/taiwan-childcare\" version=\"2.0.0\"><ows:ServiceIdentification><ows:Title>Taiwan Childcare WFS</ows:Title><ows:Abstract>Preschool and nursery institution points. Institution-level fields only. penalty_count=0 means no record found, NOT safe; capacity is approved capacity, NOT live vacancy.</ows:Abstract></ows:ServiceIdentification><ows:OperationsMetadata><ows:Operation name=\"GetCapabilities\"/><ows:Operation name=\"DescribeFeatureType\"/><ows:Operation name=\"GetFeature\"/></ows:OperationsMetadata><FeatureTypeList>{types}</FeatureTypeList></WFS_Capabilities>"))
        }
        "describefeaturetype" => xml_response(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><xsd:schema xmlns:xsd=\"http://www.w3.org/2001/XMLSchema\" xmlns:gml=\"http://www.opengis.net/gml/3.2\" targetNamespace=\"https://github.com/thorughbred78ai-svg/taiwan-childcare\" elementFormDefault=\"qualified\"><xsd:element name=\"feature\" type=\"childcare:FeatureType\" xmlns:childcare=\"https://github.com/thorughbred78ai-svg/taiwan-childcare\"/><xsd:complexType name=\"FeatureType\"><xsd:sequence><xsd:element name=\"geometry\" type=\"gml:PointPropertyType\" minOccurs=\"0\"/><xsd:element name=\"name\" type=\"xsd:string\"/><xsd:element name=\"kind\" type=\"xsd:string\"/><xsd:element name=\"city\" type=\"xsd:string\"/><xsd:element name=\"town\" type=\"xsd:string\"/><xsd:element name=\"type\" type=\"xsd:string\"/><xsd:element name=\"address\" type=\"xsd:string\"/><xsd:element name=\"phone\" type=\"xsd:string\"/><xsd:element name=\"capacity\" type=\"xsd:long\" minOccurs=\"0\"/><xsd:element name=\"monthly_fee\" type=\"xsd:long\" minOccurs=\"0\"/><xsd:element name=\"quasi_public\" type=\"xsd:string\"/><xsd:element name=\"active\" type=\"xsd:boolean\" minOccurs=\"0\"/><xsd:element name=\"penalty_count\" type=\"xsd:long\"/><xsd:element name=\"penalty_latest\" type=\"xsd:string\"/></xsd:sequence></xsd:complexType></xsd:schema>".into()),
        "getfeature" => {
            let type_names = q.get("typenames").or_else(|| q.get("typename"))
                .cloned().unwrap_or_else(|| "all".into());
            let cats: Vec<String> = if type_names == "all" {
                COLLECTIONS.iter().map(|s| s.to_string()).collect()
            } else {
                type_names.split(',').map(|t| t.trim().rsplit(':').next().unwrap_or("").to_string()).collect()
            };
            if cats.iter().any(|c| !COLLECTIONS.contains(&c.as_str())) {
                return ows_exception("unknown typeNames");
            }
            let oq = OgcQ { limit: None, offset: None, bbox: q.get("bbox").cloned(),
                q: q.get("q").cloned(),
                city: q.get("city").cloned(), town: q.get("town").cloned(),
                county: q.get("county").cloned(), district: q.get("district").cloned() };
            let mut rows: Vec<Institution> = Vec::new();
            { let st = app.store.read().unwrap();
              for c in &cats { rows.extend(ogc_filter(&st.institutions, c, &oq)); } }
            let matched = rows.len();
            let count = q.get("count").or_else(|| q.get("maxfeatures"))
                .and_then(|s| s.parse::<usize>().ok()).unwrap_or(1000).clamp(1, 10000);
            let start = q.get("startindex").and_then(|s| s.parse::<usize>().ok()).unwrap_or(0);
            let page: Vec<Institution> = rows.into_iter().skip(start).take(count).collect();
            let fmt = q.get("outputformat").map(|s| s.to_lowercase()).unwrap_or_default();
            if fmt.contains("json") || fmt.contains("geojson") {
                let feats: Vec<Value> = page.iter().map(feature_geojson).collect();
                ([(header::CONTENT_TYPE, "application/geo+json")],
                 Json(json!({"type":"FeatureCollection","features":feats,
                    "numberMatched":matched,"numberReturned":feats.len()}))).into_response()
            } else {
                let members: String = page.iter().map(|i| {
                    let geom = match (i.lat, i.lng) {
                        (Some(lat), Some(lon)) => format!("<childcare:geometry><gml:Point srsName=\"urn:ogc:def:crs:OGC:1.3:CRS84\"><gml:pos>{lon} {lat}</gml:pos></gml:Point></childcare:geometry>"),
                        _ => String::new(),
                    };
                    let cap = i.capacity.map(|v| format!("<childcare:capacity>{v}</childcare:capacity>")).unwrap_or_default();
                    let fee = i.monthly_fee.map(|v| format!("<childcare:monthly_fee>{v}</childcare:monthly_fee>")).unwrap_or_default();
                    let act = i.active.map(|v| format!("<childcare:active>{v}</childcare:active>")).unwrap_or_default();
                    format!("<wfs:member><childcare:feature gml:id=\"{}\">{geom}<childcare:name>{}</childcare:name><childcare:kind>{}</childcare:kind><childcare:city>{}</childcare:city><childcare:town>{}</childcare:town><childcare:type>{}</childcare:type><childcare:address>{}</childcare:address><childcare:phone>{}</childcare:phone>{cap}{fee}<childcare:quasi_public>{}</childcare:quasi_public>{act}<childcare:penalty_count>{}</childcare:penalty_count><childcare:penalty_latest>{}</childcare:penalty_latest></childcare:feature></wfs:member>",
                        xml_escape(&feature_id(i)), xml_escape(&i.name),
                        xml_escape(&i.kind), xml_escape(&i.city), xml_escape(&i.town),
                        xml_escape(&i.typ), xml_escape(&i.address), xml_escape(&i.phone),
                        xml_escape(&i.quasi_public), i.penalty_count,
                        xml_escape(&i.penalty_latest))
                }).collect();
                xml_response(format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?><wfs:FeatureCollection xmlns:wfs=\"http://www.opengis.net/wfs/2.0\" xmlns:gml=\"http://www.opengis.net/gml/3.2\" xmlns:childcare=\"https://github.com/thorughbred78ai-svg/taiwan-childcare\" numberMatched=\"{matched}\" numberReturned=\"{}\">{members}</wfs:FeatureCollection>", page.len()))
            }
        }
        _ => ows_exception("unsupported WFS request"),
    }
}
fn wms_bbox(q: &HashMap<String, String>) -> Option<(f64, f64, f64, f64)> {
    let bb = parse_bbox(q.get("bbox")?)?;
    let crs = q.get("crs").or_else(|| q.get("srs")).map(|s| s.to_uppercase()).unwrap_or_default();
    // WMS 1.3.0 EPSG:4326 axis order is lat,lon; CRS:84 is lon,lat.
    if crs.contains("4326") { Some((bb.1, bb.0, bb.3, bb.2)) } else { Some(bb) }
}
fn wms_layers(q: &HashMap<String, String>) -> Vec<String> {
    let raw = q.get("layers").or_else(|| q.get("query_layers")).cloned().unwrap_or_else(|| "all".into());
    if raw == "all" { COLLECTIONS.iter().map(|s| s.to_string()).collect() }
    else { raw.split(',').map(|t| t.trim().rsplit(':').next().unwrap_or("").to_string()).collect() }
}
async fn wms(State(app): State<Arc<App>>, Query(raw): Query<HashMap<String, String>>) -> Response {
    touch(&app);
    let q = kv_lower(&raw);
    let req = q.get("request").map(|s| s.to_lowercase()).unwrap_or_default();
    match req.as_str() {
        "getcapabilities" => {
            let layers: String = COLLECTIONS.iter().map(|c| {
                let (zh, en) = collection_title(c);
                format!("<Layer queryable=\"1\"><Name>{c}</Name><Title>{} / {}</Title><CRS>EPSG:4326</CRS><CRS>CRS:84</CRS><EX_GeographicBoundingBox><westBoundLongitude>118.0</westBoundLongitude><eastBoundLongitude>122.1</eastBoundLongitude><southBoundLatitude>21.0</southBoundLatitude><northBoundLatitude>26.5</northBoundLatitude></EX_GeographicBoundingBox></Layer>",
                    xml_escape(en), xml_escape(zh))
            }).collect();
            xml_response(format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?><WMS_Capabilities xmlns=\"http://www.opengis.net/wms\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" version=\"1.3.0\"><Service><Name>WMS</Name><Title>Taiwan Childcare WMS</Title><Abstract>Preschool (blue) and nursery (pink) institution point layers. Absence of a point never means no institution exists or that one is safe.</Abstract></Service><Capability><Request><GetCapabilities><Format>text/xml</Format></GetCapabilities><GetMap><Format>image/svg+xml</Format><Format>image/bmp</Format></GetMap><GetFeatureInfo><Format>application/json</Format></GetFeatureInfo></Request><Exception><Format>XML</Format></Exception><Layer><Title>Taiwan Childcare</Title><CRS>EPSG:4326</CRS><CRS>CRS:84</CRS>{layers}</Layer></Capability></WMS_Capabilities>"))
        }
        "getmap" | "getfeatureinfo" => {
            let cats = wms_layers(&q);
            if cats.iter().any(|c| !COLLECTIONS.contains(&c.as_str())) {
                return ows_exception("unknown layers");
            }
            let Some(bb) = wms_bbox(&q) else { return ows_exception("invalid bbox") };
            let width = q.get("width").and_then(|s| s.parse::<usize>().ok()).unwrap_or(800).clamp(64, 2048);
            let height = q.get("height").and_then(|s| s.parse::<usize>().ok()).unwrap_or(600).clamp(64, 2048);
            let rows: Vec<Institution> = { let st = app.store.read().unwrap();
                st.institutions.iter()
                    .filter(|i| cats.iter().any(|c| &i.kind == c) && in_bbox(i, Some(bb)))
                    .cloned().collect() };
            if req == "getfeatureinfo" {
                let px = q.get("i").or_else(|| q.get("x")).and_then(|s| s.parse::<f64>().ok()).unwrap_or(-1.0);
                let py = q.get("j").or_else(|| q.get("y")).and_then(|s| s.parse::<f64>().ok()).unwrap_or(-1.0);
                let mut best: Option<(f64, Value)> = None;
                for i in &rows {
                    let (lon, lat) = (i.lng.unwrap(), i.lat.unwrap());
                    let x = (lon - bb.0) / (bb.2 - bb.0) * width as f64;
                    let y = (bb.3 - lat) / (bb.3 - bb.1) * height as f64;
                    let d = ((x - px).powi(2) + (y - py).powi(2)).sqrt();
                    if d <= 12.0 && best.as_ref().map(|(bd, _)| d < *bd).unwrap_or(true) {
                        best = Some((d, feature_geojson(i)));
                    }
                }
                let feats: Vec<Value> = best.into_iter().map(|(_, f)| f).collect();
                return Json(json!({"type":"FeatureCollection","features":feats})).into_response();
            }
            let fmt = q.get("format").map(|s| s.to_lowercase()).unwrap_or_else(|| "image/svg+xml".into());
            if fmt.contains("bmp") {
                // 24-bit BMP point rendering (no image dependency).
                let row_bytes = ((width * 3 + 3) / 4) * 4;
                let img_size = row_bytes * height;
                let mut bmp = Vec::with_capacity(54 + img_size);
                bmp.extend_from_slice(b"BM");
                bmp.extend_from_slice(&((54 + img_size) as u32).to_le_bytes());
                bmp.extend_from_slice(&[0; 4]);
                bmp.extend_from_slice(&54u32.to_le_bytes());
                bmp.extend_from_slice(&40u32.to_le_bytes());
                bmp.extend_from_slice(&(width as i32).to_le_bytes());
                bmp.extend_from_slice(&(height as i32).to_le_bytes());
                bmp.extend_from_slice(&1u16.to_le_bytes());
                bmp.extend_from_slice(&24u16.to_le_bytes());
                bmp.extend_from_slice(&[0; 24]);
                bmp.extend_from_slice(&(img_size as u32).to_le_bytes());
                bmp.extend_from_slice(&[0; 16]);
                let mut pixels = vec![255u8; img_size];
                for i in &rows {
                    let (lon, lat) = (i.lng.unwrap(), i.lat.unwrap());
                    let cx = ((lon - bb.0) / (bb.2 - bb.0) * width as f64) as i32;
                    let cy = ((bb.3 - lat) / (bb.3 - bb.1) * height as f64) as i32;
                    for dy in -3..=3 { for dx in -3..=3 {
                        let (x, y) = (cx + dx, cy + dy);
                        if x >= 0 && y >= 0 && (x as usize) < width && (y as usize) < height
                            && dx * dx + dy * dy <= 9 {
                            let row = height - 1 - y as usize;
                            let idx = row * row_bytes + x as usize * 3;
                            // BGR: preschool #0284c7, nursery #db2777
                            let (b, g, r) = if i.kind == "nursery" { (119, 39, 219) } else { (199, 132, 2) };
                            pixels[idx] = b; pixels[idx + 1] = g; pixels[idx + 2] = r;
                        }
                    } }
                }
                bmp.extend_from_slice(&pixels);
                ([(header::CONTENT_TYPE, "image/bmp")], bmp).into_response()
            } else if fmt.contains("svg") {
                let circles: String = rows.iter().map(|i| {
                    let (lon, lat) = (i.lng.unwrap(), i.lat.unwrap());
                    let x = (lon - bb.0) / (bb.2 - bb.0) * width as f64;
                    let y = (bb.3 - lat) / (bb.3 - bb.1) * height as f64;
                    let fill = if i.kind == "nursery" { "#db2777" } else { "#0284c7" };
                    format!("<circle cx=\"{x:.1}\" cy=\"{y:.1}\" r=\"4\" fill=\"{fill}\"><title>{} ({})</title></circle>",
                        xml_escape(&i.name), xml_escape(&i.kind))
                }).collect();
                ([(header::CONTENT_TYPE, "image/svg+xml; charset=utf-8")],
                 format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?><svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"0 0 {width} {height}\"><rect width=\"100%\" height=\"100%\" fill=\"#fdf2f8\"/>{circles}</svg>")).into_response()
            } else {
                ows_exception("unsupported format; use image/svg+xml or image/bmp")
            }
        }
        _ => ows_exception("unsupported WMS request"),
    }
}


// ---- Batch B flagship rollout: local AI gate + evidence + PMTiles info ----
fn ai_gate_b() -> &'static std::sync::atomic::AtomicBool {
    static GATE: std::sync::OnceLock<std::sync::atomic::AtomicBool> = std::sync::OnceLock::new();
    GATE.get_or_init(|| std::sync::atomic::AtomicBool::new(
        std::env::var("AI_ENABLED").map(|v| v.trim() != "0").unwrap_or(true)))
}
fn ai_enabled_b() -> bool { ai_gate_b().load(std::sync::atomic::Ordering::Relaxed) }
async fn ai_status_h() -> axum::Json<serde_json::Value> {
    axum::Json(ai_feature::status(ai_enabled_b(), "127.0.0.1:11434"))
}
async fn ai_start_h() -> axum::Json<serde_json::Value> {
    ai_gate_b().store(true, std::sync::atomic::Ordering::Relaxed);
    axum::Json(ai_feature::status(ai_enabled_b(), "127.0.0.1:11434"))
}
async fn ai_stop_h() -> axum::Json<serde_json::Value> {
    ai_gate_b().store(false, std::sync::atomic::Ordering::Relaxed);
    axum::Json(ai_feature::status(false, "127.0.0.1:11434"))
}
async fn ai_task_h(axum::Json(req): axum::Json<serde_json::Value>) -> axum::Json<serde_json::Value> {
    let enabled = ai_enabled_b();
    axum::Json(tokio::task::spawn_blocking(move || {
        ai_feature::run_task(enabled, &req, "kindergartens and nurseries; no penalty found is not proof of safety, capacity is not realtime vacancy", "127.0.0.1:11434")
    }).await.unwrap_or_else(|_| serde_json::json!({"status":"cannot_judge","cannot_judge":true,"reason":"task_panicked"})))
}
async fn evidence_h() -> axum::Json<serde_json::Value> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs()).unwrap_or(0);
    axum::Json(serde_json::json!({
        "service": "taiwan-childcare",
        "evidence_status": "partial",
        "provenance_zh": "資料來源清單見 README.md 與 docs/API.md；本服務未儲存逐筆來源紀錄，未記錄者為 cannot_judge，不代表安全/正常/合格",
        "provenance_en": "Sources are listed in README.md and docs/API.md; per-record provenance is not stored by this service and unrecorded provenance is cannot_judge, never safe",
        "per_record_provenance": "cannot_judge",
        "ai_status_endpoint": "/api/ai/status",
        "generated_at_unix": now
    }))
}

async fn pmtiles_info_h() -> axum::Json<serde_json::Value> {
    axum::Json(serde_json::json!({
        "service": "taiwan-childcare", "status": "cannot_judge", "judgeable": false,
        "format": "PMTiles v3 (MVT, uncompressed)",
        "reason_zh": "PMTiles v3 writer 已納入 src/pmtiles.rs（含單元測試），但本批尚未將本服務 collection 接上封存產生；回 cannot_judge，絕不回空檔或臆測幾何",
        "reason_en": "PMTiles v3 writer is included (src/pmtiles.rs, unit-tested) but no collection of this service is wired to archive generation in this batch; cannot_judge, never an empty or guessed archive",
        "existing_geo_endpoints": ["/ogc/collections"],
        "max_zoom_range": [0, 14],
        "languages": ["zh-TW", "en", "ja", "ko", "fr", "de"],
        "i18n_note": "Homepage main copy only in six languages; untranslated content remains zh-TW/en (partial, labelled in UI)"
    }))
}

#[tokio::main]
async fn main() {
    // Serve immediately from cache (if any); refresh in background when stale.
    let cached = load_cache();
    let stale = cached.as_ref().map(|st| !st.notes.is_empty() || now().saturating_sub(st.fetched_at) >= 6 * 3600).unwrap_or(true);
    let store = cached.unwrap_or_default();
    eprintln!("taiwan-childcare: {} institutions, {} revoked (stale={stale})", store.institutions.len(), store.revoked.len());
    let app = Arc::new(App { store: RwLock::new(store), last_activity: AtomicU64::new(now()), push_subs: RwLock::new(load_push_subs()) });
    if stale {
        let app2 = app.clone();
        tokio::spawn(async move {
            if let Ok(st) = tokio::task::spawn_blocking(fetch_store).await {
                if !st.institutions.is_empty() {
                    save_cache(&st);
                    eprintln!("refreshed: {} institutions, {} revoked", st.institutions.len(), st.revoked.len());
                    *app2.store.write().unwrap() = st;
                }
            }
        });
    }

    // idle exit for socket activation (IDLE_TIMEOUT_SECS=0 disables)
    let idle: u64 = std::env::var("IDLE_TIMEOUT_SECS").ok().and_then(|v| v.parse().ok()).unwrap_or(600);
    if idle > 0 {
        let app2 = app.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(30)).await;
                if now().saturating_sub(app2.last_activity.load(Ordering::Relaxed)) >= idle {
                    eprintln!("idle {idle}s, exiting");
                    std::process::exit(0);
                }
            }
        });
    }

    let router = Router::new()
        .route("/", get(index))
        .route("/api/ai/status", axum::routing::get(ai_status_h))
        .route("/api/ai/start", axum::routing::post(ai_start_h))
        .route("/api/ai/stop", axum::routing::post(ai_stop_h))
        .route("/api/ai/task", axum::routing::post(ai_task_h))
        .route("/api/evidence", axum::routing::get(evidence_h))
        .route("/api/pmtiles", axum::routing::get(pmtiles_info_h))
        .route("/api/health", get(health))
        .route("/api/institutions", get(institutions))
        .route("/api/summary", get(summary))
        .route("/api/revoked", get(revoked))
        .route("/api/subsidy", get(subsidy))
        .route("/api/sources", get(sources))
        .route("/api/export.csv", get(export_csv))
        .route("/api/refresh", post(refresh))
        .route("/manifest.webmanifest", get(manifest))
        .route("/sw.js", get(service_worker))
        .route("/offline.html", get(offline_page))
        .route("/icons/icon-192.png", get(icon_192))
        .route("/icons/icon-512.png", get(icon_512))
        .route("/icons/icon-maskable-512.png", get(icon_maskable_512))
        .route("/icons/apple-touch-icon.png", get(apple_touch_icon))
        .route("/api/push/status", get(push_status))
        .route("/api/push/subscribe", post(push_subscribe))
        .route("/api/push/unsubscribe", post(push_unsubscribe))
        .route("/ogc", get(ogc_landing))
        .route("/ogc/conformance", get(ogc_conformance))
        .route("/ogc/collections", get(ogc_collections))
        .route("/ogc/collections/{id}", get(ogc_collection))
        .route("/ogc/collections/{id}/items", get(ogc_items))
        .route("/ogc/collections/{id}/items/{fid}", get(ogc_item))
        .route("/wfs", get(wfs))
        .route("/wms", get(wms))
        .with_state(app);

    // systemd socket activation: fd 3 when LISTEN_FDS set
    let addr = service_core::bind_from_env(PORT);
    let listener = match service_core::runtime::make_listener(&addr).await {
        Ok(v) => v,
        Err(e) => { eprintln!("error: cannot bind {addr}: {e} (address already in use or invalid; set PORT or BIND_ADDR to a free address)"); std::process::exit(1); }
    };
    eprintln!("listening on {}", listener.local_addr().map(|a| a.to_string()).unwrap_or_default());
    if let Err(e) = axum::serve(listener, router).await { eprintln!("error: server failed: {e}"); std::process::exit(1); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn punish_drops_names_and_aggregates() {
        let src = r#"{"行為人：王小明":[{"date":"2024/01/02","law":"第33條","punishment":"罰鍰","id":"abc"},{"date":"2025/03/04","law":"第16條","punishment":"罰鍰","id":"abc"}]}"#;
        let m = parse_punish(src.as_bytes());
        let (n, latest, laws) = &m["abc"];
        assert_eq!(*n, 2);
        assert_eq!(latest, "2025/03/04");
        assert_eq!(laws.len(), 2);
        let serialized = serde_json::to_string(&m).unwrap();
        assert!(!serialized.contains("王小明"), "person name must never be stored");
    }

    #[test]
    fn preschool_owner_dropped_and_quasi_parsed() {
        let src = r#"{"type":"FeatureCollection","features":[{"type":"Feature","properties":{"id":"x1","title":"測試幼兒園","owner":"陳大文","city":"桃園市","town":"中壢區","type":"私立","address":"中正路1號","tel":"03-000","count_approved":"120","monthly":3000,"pre_public":"113-115","is_active":1},"geometry":{"type":"Point","coordinates":[121.2,24.9]}}]}"#;
        let items = parse_preschools(src.as_bytes(), &BTreeMap::new());
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].capacity, Some(120));
        assert_eq!(items[0].quasi_public, "113-115");
        assert!(!serde_json::to_string(&items).unwrap().contains("陳大文"));
    }

    #[test]
    fn nursery_unknowns_stay_unknown() {
        let src = r#"{"type":"FeatureCollection","features":[{"type":"Feature","properties":{"id":"CW1","name":"測試托嬰中心","city":"桃園市中壢區","address":"x","phone":"03","capacity":30,"is_active":true},"geometry":{"type":"Point","coordinates":[121.2,24.9]}}]}"#;
        let items = parse_babycare(src.as_bytes());
        assert_eq!(items[0].city, "桃園市");
        assert_eq!(items[0].town, "中壢區");
        assert!(items[0].monthly_fee.is_none());
        assert!(items[0].typ.is_empty());
    }

    #[test]
    fn revoked_taichung_and_taoyuan_parse() {
        let tc = r#"[{"縣市":"臺中市","鄉鎮":"東區","幼兒園名稱":"甲幼兒園","廢止日期":"2014/8/1"}]"#;
        assert_eq!(parse_revoked_taichung(tc.as_bytes()).len(), 1);
        let ty = "<root><element><a>編號</a><column2>鄉鎮</column2><column3>幼兒園名稱</column3><column4>變更日期</column4><column5>廢止日期</column5></element><element><a>1</a><column2>中壢區</column2><column3>乙幼兒園</column3><column4>2020/1/1</column4><column5>2020/1/1</column5></element></root>";
        let v = parse_revoked_taoyuan(ty.as_bytes());
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].name, "乙幼兒園");
    }

    #[test]
    fn filter_and_csv_escape() {
        assert_eq!(csv_escape("a,\"b\""), "\"a,\"\"b\"\"\"");
        let items = vec![Institution { name: "甲幼兒園".into(), city: "桃園市".into(), kind: "preschool".into(), monthly_fee: Some(3000), ..Default::default() }];
        let f = Filter { max_fee: Some(2000), ..Default::default() };
        assert_eq!(apply_filter(&items, &f).len(), 0);
    }

    #[test]
    fn ogc_geojson_bbox_and_xml_escape() {
        assert_eq!(xml_escape("a<&>\"'"), "a&lt;&amp;&gt;&quot;&apos;");
        let items = vec![
            Institution { id: "p1".into(), kind: "preschool".into(), name: "甲<幼兒園>".into(),
                city: "桃園市".into(), town: "中壢區".into(), capacity: Some(120),
                lat: Some(24.9), lng: Some(121.2), ..Default::default() },
            Institution { id: "n1".into(), kind: "nursery".into(), name: "乙托嬰中心".into(),
                city: "桃園市".into(), lat: Some(25.0), lng: Some(121.3), ..Default::default() },
            Institution { id: "p2".into(), kind: "preschool".into(), name: "無座標幼兒園".into(),
                ..Default::default() },
        ];
        let q = OgcQ { bbox: Some("121.0,24.8,121.25,25.0".into()), ..Default::default() };
        let rows = ogc_filter(&items, "preschool", &q);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "p1");
        let f = feature_geojson(&rows[0]);
        assert_eq!(f["geometry"]["coordinates"][0], 121.2);
        assert_eq!(f["properties"]["capacity"], 120);
        assert!(f["properties"].get("owner").is_none());
        // no-coordinate feature keeps null geometry, never a faked point
        assert!(feature_geojson(&items[2])["geometry"].is_null());
        assert_eq!(collection_title("preschool").0, "幼兒園");
        assert_eq!(collection_title("nursery").0, "托嬰中心");
        // WMS 1.3 EPSG:4326 bbox is lat,lon and must be swapped
        let mut m = HashMap::new();
        m.insert("bbox".to_string(), "24.8,121.0,25.0,121.25".to_string());
        m.insert("crs".to_string(), "EPSG:4326".to_string());
        assert_eq!(wms_bbox(&m), Some((121.0, 24.8, 121.25, 25.0)));
        m.insert("crs".to_string(), "CRS:84".to_string());
        m.insert("bbox".to_string(), "121.0,24.8,121.25,25.0".to_string());
        assert_eq!(wms_bbox(&m), Some((121.0, 24.8, 121.25, 25.0)));
    }
    #[test]
    fn pwa_assets_and_push_validation() {
        let m: Value = serde_json::from_str(include_str!("manifest.webmanifest")).unwrap();
        assert_eq!(m["display"], "standalone");
        assert_eq!(m["start_url"], "/");
        assert!(m["name"].as_str().unwrap().contains("Taiwan Childcare"));
        assert!(m["name"].as_str().unwrap().contains("台灣托育"));
        let icons = m["icons"].as_array().unwrap();
        assert!(icons.iter().any(|i| i["sizes"] == "192x192"));
        assert!(icons.iter().any(|i| i["sizes"] == "512x512" && i["purpose"] == "maskable"));
        // PNG magic for embedded icons
        assert_eq!(&include_bytes!("icons/icon-192.png")[..4], b"\x89PNG");
        assert_eq!(&include_bytes!("icons/icon-512.png")[..4], b"\x89PNG");
        let sw = include_str!("sw.js");
        assert!(sw.contains("staleWhileRevalidate") || sw.contains("stale-while-revalidate"));
        assert!(sw.contains("/offline.html"));
        assert!(sw.contains("cannot_judge"));
        assert!(include_str!("offline.html").contains("You are offline"));
        // subscription validation: https + keys required, nothing faked
        let good = PushSubscription {
            endpoint: "https://push.example/sub/1".into(),
            expiration_time: None,
            keys: PushKeys { p256dh: "abc".into(), auth: "def".into() },
        };
        assert!(validate_subscription(&good).is_ok());
        let mut bad = good.clone();
        bad.endpoint = "http://push.example/sub/1".into();
        assert!(validate_subscription(&bad).is_err());
        let mut nokey = good.clone();
        nokey.keys.auth = String::new();
        assert!(validate_subscription(&nokey).is_err());
    }
}

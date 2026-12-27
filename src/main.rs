//! taiwan-childcare — 台灣托育幼兒園查詢 (unofficial, MIT, by HHHuang)
//! Data: keyless open data only. Institution-level fields only:
//! owner / person-in-charge / penalty actor names and any child or parent
//! data are dropped at ingest and never stored or served.
#[cfg(feature = "mimalloc")]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use axum::{
    extract::{Query, State},
    http::{header, StatusCode},
    response::{Html, IntoResponse},
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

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
    if v.contains([',', '"', '\n']) {
        format!("\"{}\"", v.replace('"', "\"\""))
    } else {
        v.to_string()
    }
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

#[tokio::main]
async fn main() {
    // Serve immediately from cache (if any); refresh in background when stale.
    let cached = load_cache();
    let stale = cached.as_ref().map(|st| !st.notes.is_empty() || now().saturating_sub(st.fetched_at) >= 6 * 3600).unwrap_or(true);
    let store = cached.unwrap_or_default();
    eprintln!("taiwan-childcare: {} institutions, {} revoked (stale={stale})", store.institutions.len(), store.revoked.len());
    let app = Arc::new(App { store: RwLock::new(store), last_activity: AtomicU64::new(now()) });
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
        .route("/api/health", get(health))
        .route("/api/institutions", get(institutions))
        .route("/api/summary", get(summary))
        .route("/api/revoked", get(revoked))
        .route("/api/subsidy", get(subsidy))
        .route("/api/sources", get(sources))
        .route("/api/export.csv", get(export_csv))
        .route("/api/refresh", post(refresh))
        .with_state(app);

    // systemd socket activation: fd 3 when LISTEN_FDS set
    #[cfg(unix)]
    let listener = if std::env::var("LISTEN_FDS").map(|v| v != "0").unwrap_or(false) {
        use std::os::unix::io::FromRawFd;
        let std_listener = unsafe { std::net::TcpListener::from_raw_fd(3) };
        if let Err(e) = std_listener.set_nonblocking(true) { eprintln!("error: socket-activation listener: {e}"); std::process::exit(1); }
        match tokio::net::TcpListener::from_std(std_listener) { Ok(v) => v, Err(e) => { eprintln!("error: socket-activation listener: {e}"); std::process::exit(1); } }
    } else {
        match tokio::net::TcpListener::bind(std::env::var("BIND_ADDR").unwrap_or_else(|_| format!("127.0.0.1:{}", std::env::var("PORT").ok().and_then(|v| v.parse::<u16>().ok()).unwrap_or(PORT)))).await { Ok(v) => v, Err(e) => { eprintln!("error: cannot bind: {e} (address already in use or invalid; set PORT or BIND_ADDR to a free address)"); std::process::exit(1); } }
    };
    #[cfg(not(unix))]
    let listener = {
        match tokio::net::TcpListener::bind(std::env::var("BIND_ADDR").unwrap_or_else(|_| format!("127.0.0.1:{}", std::env::var("PORT").ok().and_then(|v| v.parse::<u16>().ok()).unwrap_or(PORT)))).await { Ok(v) => v, Err(e) => { eprintln!("error: cannot bind: {e} (address already in use or invalid; set PORT or BIND_ADDR to a free address)"); std::process::exit(1); } }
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
}

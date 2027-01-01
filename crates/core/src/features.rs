use crate::baseline::{AreaBaseline, CellHistory, median_of};
use crate::config::CaiConfig;
use crate::feature::{Evidence, FeatureCode};
use crate::geo::{band_frequency_mhz, fspl_db, haversine_m};
use crate::model::{CellKey, CellSample, DataState, Observation, Rat, ServiceState};
use std::collections::{HashMap, HashSet, VecDeque};

#[derive(Clone, Debug, Default)]
pub struct KnownCell {
    pub key: CellKey,
    pub lat: f64,
    pub lon: f64,
    pub accuracy_m: Option<f32>,
}

#[derive(Clone, Debug, Default)]
pub struct ExternalContext {
    pub enabled: bool,
    pub known_cells: Vec<KnownCell>,
    pub area_known_count: usize,
    pub lookup_ok: bool,
    pub area_operator_known: Option<bool>,
    pub coverage_ok: bool,
}

impl ExternalContext {
    pub fn known_for(&self, key: &CellKey) -> Option<&KnownCell> {
        self.known_cells.iter().find(|c| &c.key == key)
    }
}

pub struct FeatureContext<'a> {
    pub cfg: &'a CaiConfig,
    pub area: Option<&'a AreaBaseline>,
    pub serving_history: Option<&'a CellHistory>,
    pub recent: &'a VecDeque<Observation>,
    pub external: &'a ExternalContext,
    pub neighbor_capable: bool,
}

fn ev(cfg: &CaiConfig, code: FeatureCode, a: f64, q: f64, params: &[(&str, String)]) -> Evidence {
    let mut evidence = Evidence::new(code, a, q, params);
    let weight = cfg.category_weights.get(code.category()) * cfg.weights.get(code);
    evidence.contribution = weight * evidence.q * evidence.a;
    evidence
}

fn f1(v: f64) -> String {
    format!("{v:.1}")
}

fn opt_i(v: Option<i32>) -> String {
    v.map(|x| x.to_string()).unwrap_or_else(|| "—".to_string())
}

fn opt_f32(v: Option<f32>) -> String {
    v.filter(|x| x.is_finite())
        .map(|x| f1(x as f64))
        .unwrap_or_else(|| "—".to_string())
}

fn geo_distance_m(a: &Observation, b: &Observation) -> Option<f64> {
    let ga = a.geo.as_ref()?;
    let gb = b.geo.as_ref()?;
    if !ga.is_valid() || !gb.is_valid() || ga.is_mock || gb.is_mock {
        return None;
    }
    Some(haversine_m(ga.lat, ga.lon, gb.lat, gb.lon))
}

fn neighbor_pcis(obs: &Observation) -> HashSet<u32> {
    obs.neighbors().iter().filter_map(|c| c.pci).collect()
}

fn serving_strong(obs: &Observation, cfg: &CaiConfig) -> bool {
    obs.serving()
        .map(|c| c.is_strong(cfg.watchdog_rsrp_dbm, cfg.strong_rssi_dbm))
        .unwrap_or(false)
}

pub fn evaluate(obs: &Observation, ctx: &FeatureContext<'_>) -> Vec<Evidence> {
    let cfg = ctx.cfg;
    vec![
        a1(obs, cfg),
        a2(obs, cfg),
        a3(obs, cfg),
        a4(obs, cfg),
        a5(obs, ctx),
        b1(obs, cfg),
        b2(obs, ctx),
        b3(obs, ctx),
        b4(obs, ctx),
        b5(obs, ctx),
        c1(obs, ctx),
        c2(obs, ctx),
        c3(obs, ctx),
        c4(obs, ctx),
        c5(obs, ctx),
        d1(obs, ctx),
        d2(obs, ctx),
        d3(obs, ctx),
        d4(obs, ctx),
        d5(obs, ctx),
        e1(obs, ctx),
        e2(obs, ctx),
        e3(obs, ctx),
        e4(obs, ctx),
    ]
}

// ---------------------------------------------------------------------------
// A. Identity and configuration (IDN)
// ---------------------------------------------------------------------------

fn a1(obs: &Observation, cfg: &CaiConfig) -> Evidence {
    let code = FeatureCode::A1;
    let Some(serving) = obs.serving() else {
        return ev(cfg, code, 0.0, 0.0, &[]);
    };
    let strong = obs.strong_cells(cfg.strong_rsrp_dbm, cfg.strong_rssi_dbm);
    let distinct: HashSet<&crate::model::Plmn> = strong
        .iter()
        .filter(|c| c.key.plmn.is_complete())
        .map(|c| &c.key.plmn)
        .collect();
    let multi_plmn = distinct.len() >= 2 && strong.len() >= 3;
    let roaming = obs.sim.roaming.unwrap_or(false);

    if let Some(home) = obs.sim.home_plmn() {
        let mismatch = serving.key.plmn.is_complete() && serving.key.plmn != home;
        let anomalous = (mismatch && !roaming) || (multi_plmn && !roaming);
        let detail = if mismatch {
            "mismatch".to_string()
        } else if multi_plmn {
            "multi".to_string()
        } else {
            "ok".to_string()
        };
        ev(
            cfg,
            code,
            if anomalous { 1.0 } else { 0.0 },
            if serving.key.plmn.is_complete() {
                1.0
            } else {
                0.0
            },
            &[
                ("serving", serving.key.plmn.display()),
                ("home", home.display()),
                ("roaming", roaming.to_string()),
                ("detail", detail),
                ("count", distinct.len().to_string()),
            ],
        )
    } else if multi_plmn {
        ev(
            cfg,
            code,
            0.8,
            1.0,
            &[
                ("serving", serving.key.plmn.display()),
                ("home", "—".into()),
                ("roaming", roaming.to_string()),
                ("detail", "multi".to_string()),
                ("count", distinct.len().to_string()),
            ],
        )
    } else {
        ev(cfg, code, 0.0, 0.0, &[])
    }
}

fn a2(obs: &Observation, cfg: &CaiConfig) -> Evidence {
    let code = FeatureCode::A2;
    let Some(serving) = obs.serving() else {
        return ev(cfg, code, 0.0, 0.0, &[]);
    };
    let plmn = &serving.key.plmn;
    if !plmn.is_complete() {
        return ev(cfg, code, 0.0, 0.0, &[]);
    }
    let invalid = !plmn.is_plausible();
    ev(
        cfg,
        code,
        if invalid { 1.0 } else { 0.0 },
        1.0,
        &[
            ("plmn", plmn.display()),
            ("mcc", plmn.mcc.clone()),
            ("mnc", plmn.mnc.clone()),
        ],
    )
}

fn a3(obs: &Observation, cfg: &CaiConfig) -> Evidence {
    let code = FeatureCode::A3;
    let strong = obs.strong_cells(cfg.strong_rsrp_dbm, cfg.strong_rssi_dbm);
    let with_ci: Vec<&&CellSample> = strong.iter().filter(|c| c.key.ci > 0).collect();
    let available = with_ci.iter().filter(|c| c.pci.is_some()).count() >= 2
        || with_ci.len() >= 2
        || strong
            .iter()
            .filter(|c| c.pci.is_some() && c.arfcn.is_some())
            .count()
            >= 2;
    let q = if available { 1.0 } else { 0.0 };

    type CellIdentity = (Rat, crate::model::Plmn, Option<u32>, u64);
    type PciArfcnPair = (Option<u32>, Option<u32>);
    let mut by_ci: HashMap<CellIdentity, HashSet<PciArfcnPair>> = HashMap::new();
    for cell in &with_ci {
        let key = (
            cell.key.rat,
            cell.key.plmn.clone(),
            cell.key.area,
            cell.key.ci,
        );
        by_ci.entry(key).or_default().insert((cell.pci, cell.arfcn));
    }
    for ((_rat, plmn, area, ci), variants) in &by_ci {
        if variants.len() > 1 && *ci > 0 {
            return ev(
                cfg,
                code,
                1.0,
                q,
                &[
                    ("kind", "ci".into()),
                    (
                        "detail",
                        format!(
                            "{} {} CI {} встречается с разными PCI/ARFCN",
                            plmn.display(),
                            area.map(|a| a.to_string()).unwrap_or_default(),
                            ci
                        ),
                    ),
                ],
            );
        }
    }

    let mut by_pci: HashMap<(Rat, Option<u32>, u32), HashSet<u64>> = HashMap::new();
    for cell in &strong {
        if cell.key.ci > 0
            && let (Some(pci), Some(arfcn)) = (cell.pci, cell.arfcn)
        {
            by_pci
                .entry((cell.key.rat, Some(arfcn), pci))
                .or_default()
                .insert(cell.key.ci);
        }
    }
    for ((_rat, arfcn, pci), cis) in &by_pci {
        if cis.len() > 1 {
            return ev(
                cfg,
                code,
                1.0,
                q,
                &[
                    ("kind", "pci".into()),
                    ("pci", pci.to_string()),
                    ("arfcn", arfcn.map(|a| a.to_string()).unwrap_or_default()),
                    ("count", cis.len().to_string()),
                    (
                        "detail",
                        format!(
                            "PCI {pci} на ARFCN {} у {} сот",
                            arfcn.map(|a| a.to_string()).unwrap_or_default(),
                            cis.len()
                        ),
                    ),
                ],
            );
        }
    }

    ev(cfg, code, 0.0, q, &[])
}

fn a4(obs: &Observation, cfg: &CaiConfig) -> Evidence {
    let code = FeatureCode::A4;
    let Some(serving) = obs.serving() else {
        return ev(cfg, code, 0.0, 0.0, &[]);
    };
    let mut violations: Vec<String> = Vec::new();
    if serving.key.ci == 0 {
        violations.push("CI=0".into());
    }
    if serving.key.rat.requires_tac() && serving.key.area.is_none() {
        violations.push("TAC отсутствует".into());
    }
    if serving.key.area == Some(0) {
        violations.push("TAC=0".into());
    }
    if !serving.key.plmn.is_complete() {
        violations.push("PLMN неполный".into());
    }
    if let (Some(pci), Some(max)) = (serving.pci, serving.key.rat.pci_max())
        && pci > max
    {
        violations.push(format!("PCI {pci} вне диапазона 0..{max}"));
    }
    if violations.is_empty() {
        return ev(cfg, code, 0.0, 1.0, &[]);
    }
    let a = (0.5 * violations.len() as f64).min(1.0);
    ev(
        cfg,
        code,
        a,
        1.0,
        &[
            ("field", violations[0].clone()),
            ("value", violations.join("; ")),
            ("count", violations.len().to_string()),
        ],
    )
}

fn a5(obs: &Observation, ctx: &FeatureContext<'_>) -> Evidence {
    let code = FeatureCode::A5;
    let cfg = ctx.cfg;
    let Some(serving) = obs.serving() else {
        return ev(cfg, code, 0.0, 0.0, &[]);
    };
    let window_ms = 180_000;
    let ts = obs.ts_utc_ms;
    let mut areas: Vec<(i64, u32, Option<&Observation>)> = Vec::new();
    for old in ctx.recent.iter().filter(|o| ts - o.ts_utc_ms <= window_ms) {
        if let Some(old_serving) = old.serving()
            && old_serving.key.rat == serving.key.rat
            && old_serving.key.plmn == serving.key.plmn
            && let Some(area) = old_serving.key.area
        {
            areas.push((old.ts_utc_ms, area, Some(old)));
        }
    }
    let Some(current_area) = serving.key.area else {
        return ev(cfg, code, 0.0, 0.0, &[]);
    };
    areas.push((ts, current_area, Some(obs)));

    if areas.len() < 2 {
        return ev(cfg, code, 0.0, 0.0, &[]);
    }
    let mut changes = 0u32;
    let from_area = areas[0].1;
    let mut prev_area = areas[0].1;
    for (_, area, _) in areas.iter().skip(1) {
        if *area != prev_area {
            changes += 1;
            prev_area = *area;
        }
    }
    if changes == 0 {
        return ev(cfg, code, 0.0, 0.8, &[]);
    }
    let movement = match (
        areas
            .first()
            .and_then(|(_, _, o)| *o)
            .and_then(|o| geo_distance_m(obs, o)),
        obs.geo.as_ref(),
    ) {
        (Some(d), _) => Some(d),
        _ => None,
    };
    let moved_far = movement.map(|d| d > 500.0).unwrap_or(false);
    let q = if obs.geo.is_some() { 0.8 } else { 0.4 };
    if moved_far {
        return ev(cfg, code, 0.0, q, &[]);
    }
    let a = (0.6 + 0.2 * (changes.saturating_sub(1) as f64)).clamp(0.6, 1.0);
    ev(
        cfg,
        code,
        a,
        q,
        &[
            ("from", from_area.to_string()),
            ("to", current_area.to_string()),
            ("changes", changes.to_string()),
            (
                "distance",
                movement
                    .map(|d| format!("{d:.0}"))
                    .unwrap_or_else(|| "—".into()),
            ),
        ],
    )
}

// ---------------------------------------------------------------------------
// B. Radio-physical plausibility (SIG)
// ---------------------------------------------------------------------------

fn b1(obs: &Observation, cfg: &CaiConfig) -> Evidence {
    let code = FeatureCode::B1;
    let Some(serving) = obs.serving() else {
        return ev(cfg, code, 0.0, 0.0, &[]);
    };
    let Some(rsrp) = serving.signal.rsrp else {
        return ev(cfg, code, 0.0, 0.0, &[]);
    };
    let rsrq = serving.signal.rsrq;
    let sinr = serving.signal.sinr;
    let q = if rsrq.is_some() {
        1.0
    } else if sinr.is_some() {
        0.8
    } else {
        0.0
    };
    if q == 0.0 {
        return ev(cfg, code, 0.0, 0.0, &[]);
    }
    let bad_quality = rsrq.map(|v| v as f64 <= cfg.rsrq_bad_dbm).unwrap_or(false)
        || sinr.map(|v| v as f64 <= cfg.sinr_bad_db).unwrap_or(false);
    let conflict = (rsrp >= cfg.very_strong_rsrp_dbm && bad_quality)
        || (rsrp >= -75
            && (rsrq.map(|v| v as f64 <= -12.0).unwrap_or(false)
                || sinr.map(|v| v < 3.0).unwrap_or(false)));
    ev(
        cfg,
        code,
        if conflict { 1.0 } else { 0.0 },
        q,
        &[
            ("rsrp", rsrp.to_string()),
            ("rsrq", opt_i(rsrq)),
            ("sinr", opt_f32(sinr)),
        ],
    )
}

fn b2(obs: &Observation, ctx: &FeatureContext<'_>) -> Evidence {
    let code = FeatureCode::B2;
    let cfg = ctx.cfg;
    let Some(serving) = obs.serving() else {
        return ev(cfg, code, 0.0, 0.0, &[]);
    };
    let Some(area) = ctx.area else {
        return ev(cfg, code, 0.0, 0.0, &[]);
    };
    if !area.is_ready(cfg) || serving.signal.rsrp.is_none() || !serving.signal.has_quality_metric()
    {
        return ev(cfg, code, 0.0, 0.0, &[]);
    }
    let cur_rsrp = serving.signal.rsrp.unwrap() as f64;
    let base_rsrp = area.rsrp.median().unwrap_or(cur_rsrp);
    let rsrp_delta = (cur_rsrp - base_rsrp).abs();

    let mut drop_db = f64::NEG_INFINITY;
    let mut params: Vec<(&str, String)> = vec![
        ("rsrp_from", f1(base_rsrp)),
        ("rsrp_to", f1(cur_rsrp)),
        ("rsrq_from", "—".into()),
        ("rsrq_to", opt_i(serving.signal.rsrq)),
        ("sinr_from", "—".into()),
        ("sinr_to", opt_f32(serving.signal.sinr)),
        ("rsrq_delta", "0".into()),
        ("sinr_delta", "0".into()),
    ];
    let mut set = |key: &str, value: String| {
        if let Some(slot) = params.iter_mut().find(|(k, _)| *k == key) {
            slot.1 = value;
        }
    };
    if let (Some(cur_rsrq), Some(base_rsrq)) = (serving.signal.rsrq, area.rsrq.median()) {
        let delta = base_rsrq - cur_rsrq as f64;
        if delta > drop_db {
            drop_db = delta;
        }
        set("rsrq_from", f1(base_rsrq));
        set("rsrq_delta", f1(delta.max(0.0)));
    }
    if let (Some(cur_sinr), Some(base_sinr)) = (serving.signal.sinr, area.sinr.median()) {
        let delta = base_sinr - cur_sinr as f64;
        if delta > drop_db {
            drop_db = delta;
        }
        set("sinr_from", f1(base_sinr));
        set("sinr_delta", f1(delta.max(0.0)));
    }
    if !drop_db.is_finite() {
        return ev(cfg, code, 0.0, 0.0, &[]);
    }
    if drop_db >= cfg.quality_drop_db && rsrp_delta <= cfg.rsrp_stable_db {
        let a = (drop_db / 10.0).clamp(0.4, 1.0);
        ev(cfg, code, a, 1.0, &params)
    } else {
        ev(cfg, code, 0.0, 1.0, &[])
    }
}

fn b3(obs: &Observation, ctx: &FeatureContext<'_>) -> Evidence {
    let code = FeatureCode::B3;
    let cfg = ctx.cfg;
    let Some(serving) = obs.serving() else {
        return ev(cfg, code, 0.0, 0.0, &[]);
    };
    let (Some(geo), Some(rsrp)) = (obs.geo.as_ref(), serving.signal.rsrp) else {
        return ev(cfg, code, 0.0, 0.0, &[]);
    };
    if !geo.is_valid() || geo.is_mock || ctx.external.known_cells.is_empty() {
        return ev(cfg, code, 0.0, 0.0, &[]);
    }
    let Some(known) = ctx.external.known_for(&serving.key) else {
        return ev(cfg, code, 0.0, 0.0, &[]);
    };
    let acc = geo.accuracy_or_default();
    if acc > 200.0 {
        return ev(cfg, code, 0.0, 0.0, &[]);
    }
    let distance_km = haversine_m(geo.lat, geo.lon, known.lat, known.lon) / 1000.0;
    if !(0.05..=50.0).contains(&distance_km) {
        return ev(cfg, code, 0.0, 0.0, &[]);
    }
    let freq = band_frequency_mhz(serving.band);
    let Some(fspl) = fspl_db(distance_km, freq) else {
        return ev(cfg, code, 0.0, 0.0, &[]);
    };
    // Conservative ceiling: 30 dBm EIRP minus FSPL plus 25 dB of allowed uncertainty.
    let expected = 30.0 - fspl;
    let excess = rsrp as f64 - (expected + 25.0);
    let q = if acc <= 100.0 { 0.8 } else { 0.4 };
    let a = if excess > 0.0 {
        (excess / 20.0).clamp(0.0, 1.0)
    } else {
        0.0
    };
    ev(
        cfg,
        code,
        a,
        q,
        &[
            ("distance_km", f1(distance_km)),
            ("rsrp", rsrp.to_string()),
            ("expected", format!("{:.0}", expected)),
            ("accuracy", f1(acc as f64)),
        ],
    )
}

fn b4(obs: &Observation, ctx: &FeatureContext<'_>) -> Evidence {
    let code = FeatureCode::B4;
    let cfg = ctx.cfg;
    let Some(serving) = obs.serving() else {
        return ev(cfg, code, 0.0, 0.0, &[]);
    };
    let Some(step) = serving.key.rat.ta_step_m() else {
        return ev(cfg, code, 0.0, 0.0, &[]);
    };
    let (Some(ta), Some(geo)) = (serving.signal.ta.filter(|t| *t > 0), obs.geo.as_ref()) else {
        return ev(cfg, code, 0.0, 0.0, &[]);
    };
    if !geo.is_valid() || geo.is_mock {
        return ev(cfg, code, 0.0, 0.0, &[]);
    }
    let Some(known) = ctx.external.known_for(&serving.key) else {
        return ev(cfg, code, 0.0, 0.0, &[]);
    };
    let d_ta = ta as f64 * step;
    let d_geo = haversine_m(geo.lat, geo.lon, known.lat, known.lon);
    let threshold = 600.0_f64.max(0.5 * d_geo);
    let diff = (d_ta - d_geo).abs();
    let acc = geo.accuracy_or_default();
    let q = if acc <= 100.0 { 0.8 } else { 0.4 };
    let a = if diff > threshold {
        (diff - threshold) / 1000.0_f64.max(0.5 * d_geo)
    } else {
        0.0
    }
    .clamp(0.0, 1.0);
    ev(
        cfg,
        code,
        a,
        q,
        &[
            ("d_ta", format!("{d_ta:.0}")),
            ("d_geo", format!("{d_geo:.0}")),
            ("diff", format!("{diff:.0}")),
        ],
    )
}

fn b5(obs: &Observation, ctx: &FeatureContext<'_>) -> Evidence {
    let code = FeatureCode::B5;
    let cfg = ctx.cfg;
    let Some(serving) = obs.serving() else {
        return ev(cfg, code, 0.0, 0.0, &[]);
    };
    let ts = obs.ts_utc_ms;
    let previous = ctx.recent.iter().rev().find(|o| {
        o.serving().map(|s| s.key == serving.key).unwrap_or(false)
            && ts - o.ts_utc_ms <= 30_000
            && ts - o.ts_utc_ms >= 500
    });
    let Some(previous) = previous else {
        return ev(cfg, code, 0.0, 0.0, &[]);
    };
    let prev_serving = previous.serving().unwrap();

    if let Some(distance) = geo_distance_m(obs, previous)
        && distance > 200.0
    {
        return ev(cfg, code, 0.0, 0.0, &[]);
    }

    let candidates: Vec<(&str, f64, f64, f64)> = vec![
        (
            "RSRP",
            serving.signal.rsrp.map(|v| v as f64).unwrap_or(f64::NAN),
            prev_serving
                .signal
                .rsrp
                .map(|v| v as f64)
                .unwrap_or(f64::NAN),
            cfg.local_jump_rsrp_db,
        ),
        (
            "RSRQ",
            serving.signal.rsrq.map(|v| v as f64).unwrap_or(f64::NAN),
            prev_serving
                .signal
                .rsrq
                .map(|v| v as f64)
                .unwrap_or(f64::NAN),
            cfg.local_jump_rsrq_db,
        ),
        (
            "SINR",
            serving.signal.sinr.map(|v| v as f64).unwrap_or(f64::NAN),
            prev_serving
                .signal
                .sinr
                .map(|v| v as f64)
                .unwrap_or(f64::NAN),
            cfg.local_jump_sinr_db,
        ),
    ];
    let best = candidates
        .into_iter()
        .filter(|(_, cur, prev, _)| cur.is_finite() && prev.is_finite())
        .max_by(|(_, c1, p1, t1), (_, c2, p2, t2)| {
            let r1 = (c1 - p1).abs() / t1;
            let r2 = (c2 - p2).abs() / t2;
            r1.total_cmp(&r2)
        });
    let Some((metric, cur, prev, threshold)) = best else {
        return ev(cfg, code, 0.0, 0.0, &[]);
    };
    let delta = (cur - prev).abs();
    if delta < threshold {
        return ev(cfg, code, 0.0, 0.8, &[]);
    }
    // Require a second, older confirmation from the same cell; otherwise mark as single outlier.
    let older: Vec<&Observation> = ctx
        .recent
        .iter()
        .rev()
        .filter(|o| {
            o.ts_utc_ms < previous.ts_utc_ms
                && ts - o.ts_utc_ms <= 60_000
                && o.serving().map(|s| s.key == serving.key).unwrap_or(false)
        })
        .take(2)
        .collect();
    let confirmed = older.iter().any(|o| {
        let old_val = match metric {
            "RSRP" => o.serving().and_then(|s| s.signal.rsrp).map(|v| v as f64),
            "RSRQ" => o.serving().and_then(|s| s.signal.rsrq).map(|v| v as f64),
            _ => o.serving().and_then(|s| s.signal.sinr).map(|v| v as f64),
        };
        old_val
            .map(|v| (v - cur).abs() >= 0.6 * delta && (v - prev).abs() >= 0.8 * delta)
            .unwrap_or(false)
    });
    let a = if confirmed { 0.8 } else { 0.3 };
    ev(
        cfg,
        code,
        a,
        0.8,
        &[
            ("metric", metric.to_string()),
            ("from", f1(prev)),
            ("to", f1(cur)),
            (
                "confirmed",
                if confirmed {
                    "да".into()
                } else {
                    "нет".into()
                },
            ),
        ],
    )
}

// ---------------------------------------------------------------------------
// C. Topology and neighbourhood (TOP)
// ---------------------------------------------------------------------------

fn c1(obs: &Observation, ctx: &FeatureContext<'_>) -> Evidence {
    let code = FeatureCode::C1;
    let cfg = ctx.cfg;
    let Some(area) = ctx.area else {
        return ev(cfg, code, 0.0, 0.0, &[]);
    };
    if !ctx.neighbor_capable || !area.is_ready(cfg) || !serving_strong(obs, cfg) {
        return ev(cfg, code, 0.0, 0.0, &[]);
    }
    let expected = area.expected_neighbors(2);
    if expected < 2 {
        return ev(cfg, code, 0.0, 0.8, &[]);
    }
    let current = neighbor_pcis(obs);
    let common = area
        .neighbor_counts
        .keys()
        .filter(|pci| current.contains(pci))
        .count();
    let lost = expected.saturating_sub(common);
    let fraction = lost as f64 / expected as f64;
    let a = if fraction >= 0.5 {
        fraction.clamp(0.0, 1.0)
    } else {
        0.0
    };
    ev(
        cfg,
        code,
        a,
        0.8,
        &[
            ("expected", expected.to_string()),
            ("current", current.len().to_string()),
            ("lost", lost.to_string()),
        ],
    )
}

fn c2(obs: &Observation, ctx: &FeatureContext<'_>) -> Evidence {
    let code = FeatureCode::C2;
    let cfg = ctx.cfg;
    let Some(serving) = obs.serving() else {
        return ev(cfg, code, 0.0, 0.0, &[]);
    };
    if !ctx.neighbor_capable || !serving_strong(obs, cfg) || !obs.neighbors().is_empty() {
        return ev(cfg, code, 0.0, 0.0, &[]);
    }
    let is_new = ctx
        .serving_history
        .map(|h| h.observations <= 3)
        .unwrap_or(true);
    if !is_new {
        return ev(cfg, code, 0.0, 0.0, &[]);
    }
    let ts = obs.ts_utc_ms;
    let mut consecutive = 1u32;
    let mut earliest = ts;
    let mut last_ts = ts;
    for old in ctx.recent.iter().rev() {
        if last_ts - old.ts_utc_ms > 15_000 {
            break;
        }
        let Some(old_serving) = old.serving() else {
            break;
        };
        if old_serving.key != serving.key
            || !old_serving.is_strong(cfg.watchdog_rsrp_dbm, cfg.strong_rssi_dbm)
            || !old.neighbors().is_empty()
        {
            break;
        }
        consecutive += 1;
        earliest = old.ts_utc_ms;
        last_ts = old.ts_utc_ms;
    }
    let seconds = (ts - earliest).max(0) / 1000;
    let a = if consecutive >= 3 { 1.0 } else { 0.0 };
    ev(
        cfg,
        code,
        a,
        0.8,
        &[
            ("cell", serving.key.display()),
            ("seconds", seconds.to_string()),
            ("samples", consecutive.to_string()),
        ],
    )
}

fn c3(obs: &Observation, ctx: &FeatureContext<'_>) -> Evidence {
    let code = FeatureCode::C3;
    let cfg = ctx.cfg;
    let strong = obs.strong_cells(cfg.strong_rsrp_dbm, cfg.strong_rssi_dbm);
    let capable = strong
        .iter()
        .filter(|c| c.pci.is_some() && c.arfcn.is_some() && c.key.ci > 0)
        .count()
        >= 2;

    let mut by_pci_arfcn: HashMap<(Rat, u32, u32), HashSet<u64>> = HashMap::new();
    for cell in &strong {
        if let (Some(pci), Some(arfcn)) = (cell.pci, cell.arfcn)
            && cell.key.ci > 0
        {
            by_pci_arfcn
                .entry((cell.key.rat, arfcn, pci))
                .or_default()
                .insert(cell.key.ci);
        }
    }
    for ((_rat, arfcn, pci), cis) in &by_pci_arfcn {
        if cis.len() > 1 {
            return ev(
                cfg,
                code,
                1.0,
                1.0,
                &[
                    ("kind", "collision".into()),
                    ("pci", pci.to_string()),
                    ("arfcn", arfcn.to_string()),
                    ("count", cis.len().to_string()),
                    (
                        "detail",
                        format!("PCI {pci} на ARFCN {arfcn} у {} сот", cis.len()),
                    ),
                ],
            );
        }
    }

    // Same PCI/ARFCN with a different ECI while the signal stays continuous.
    if let Some(serving) = obs.serving()
        && let (Some(pci), Some(arfcn), Some(rsrp)) =
            (serving.pci, serving.arfcn, serving.signal.rsrp)
    {
        for old in ctx
            .recent
            .iter()
            .rev()
            .filter(|o| obs.ts_utc_ms - o.ts_utc_ms <= 30_000)
        {
            if let Some(old_serving) = old.serving()
                && old_serving.key.ci != serving.key.ci
                && old_serving.pci == Some(pci)
                && old_serving.arfcn == Some(arfcn)
                && old_serving.key.rat == serving.key.rat
                && old_serving
                    .signal
                    .rsrp
                    .map(|v| (v - rsrp).abs() <= 6)
                    .unwrap_or(false)
            {
                return ev(
                    cfg,
                    code,
                    0.8,
                    0.9,
                    &[
                        ("kind", "pci_change".into()),
                        ("pci", pci.to_string()),
                        ("arfcn", arfcn.to_string()),
                        ("count", "2".into()),
                        (
                            "detail",
                            format!(
                                "PCI {pci}/ARFCN {arfcn}: CI {} → {}",
                                old_serving.key.ci, serving.key.ci
                            ),
                        ),
                    ],
                );
            }
        }
    }
    ev(cfg, code, 0.0, if capable { 0.8 } else { 0.0 }, &[])
}

fn c4(obs: &Observation, ctx: &FeatureContext<'_>) -> Evidence {
    let code = FeatureCode::C4;
    let cfg = ctx.cfg;
    let Some(area) = ctx.area else {
        return ev(cfg, code, 0.0, 0.0, &[]);
    };
    if !ctx.neighbor_capable
        || !area.is_ready(cfg)
        || !obs.neighbors().is_empty()
        || !serving_strong(obs, cfg)
    {
        return ev(cfg, code, 0.0, 0.0, &[]);
    }
    let baseline_neighbors = area.neighbors.median().unwrap_or(0.0);
    if baseline_neighbors < 2.0 {
        return ev(cfg, code, 0.0, 0.0, &[]);
    }
    let ts = obs.ts_utc_ms;
    let previous_with_neighbors = ctx
        .recent
        .iter()
        .rev()
        .find(|o| ts - o.ts_utc_ms <= 120_000 && o.neighbors().len() >= 2);
    let Some(prev) = previous_with_neighbors else {
        return ev(cfg, code, 0.0, 0.0, &[]);
    };
    let seconds = (ts - prev.ts_utc_ms).max(0) / 1000;
    ev(
        cfg,
        code,
        1.0,
        0.8,
        &[
            ("previous", prev.neighbors().len().to_string()),
            ("seconds", seconds.to_string()),
        ],
    )
}

fn c5(obs: &Observation, ctx: &FeatureContext<'_>) -> Evidence {
    let code = FeatureCode::C5;
    let cfg = ctx.cfg;
    if !ctx.neighbor_capable {
        return ev(cfg, code, 0.0, 0.0, &[]);
    }
    let ts = obs.ts_utc_ms;
    let Some(old) = ctx
        .recent
        .iter()
        .rev()
        .find(|o| ts - o.ts_utc_ms >= 30_000 && ts - o.ts_utc_ms <= 120_000)
    else {
        return ev(cfg, code, 0.0, 0.0, &[]);
    };
    let old_set: HashSet<u32> = old.neighbors().iter().filter_map(|c| c.pci).collect();
    let current = neighbor_pcis(obs);
    if old_set.len() < 2 || current.is_empty() {
        return ev(cfg, code, 0.0, 0.8, &[]);
    }
    if let Some(distance) = geo_distance_m(obs, old)
        && distance > 200.0
    {
        return ev(cfg, code, 0.0, 0.8, &[]);
    }
    let new_count = current.difference(&old_set).count();
    let fraction = new_count as f64 / current.len() as f64;
    let q = if obs.geo.is_some() { 0.8 } else { 0.4 };
    let a = if new_count >= 3 && fraction >= 0.5 {
        fraction.clamp(0.0, 1.0)
    } else {
        0.0
    };
    ev(
        cfg,
        code,
        a,
        q,
        &[
            ("new", new_count.to_string()),
            ("current", current.len().to_string()),
            ("old", old_set.len().to_string()),
            ("seconds", ((ts - old.ts_utc_ms) / 1000).to_string()),
        ],
    )
}

// ---------------------------------------------------------------------------
// D. Mobility and service dynamics (MOB)
// ---------------------------------------------------------------------------

fn serving_sequence(
    obs: &Observation,
    recent: &VecDeque<Observation>,
    window_ms: i64,
) -> Vec<(i64, CellKey)> {
    let ts = obs.ts_utc_ms;
    let mut seq: Vec<(i64, CellKey)> = recent
        .iter()
        .filter(|o| ts - o.ts_utc_ms <= window_ms)
        .filter_map(|o| o.serving().map(|s| (o.ts_utc_ms, s.key.clone())))
        .collect();
    if let Some(serving) = obs.serving() {
        seq.push((ts, serving.key.clone()));
    }
    seq
}

fn movement_in_window(
    obs: &Observation,
    recent: &VecDeque<Observation>,
    window_ms: i64,
) -> Option<f64> {
    let ts = obs.ts_utc_ms;
    recent
        .iter()
        .filter(|o| ts - o.ts_utc_ms <= window_ms)
        .filter_map(|o| geo_distance_m(obs, o))
        .fold(None, |acc: Option<f64>, d| {
            Some(acc.map(|a| a.max(d)).unwrap_or(d))
        })
}

fn d1(obs: &Observation, ctx: &FeatureContext<'_>) -> Evidence {
    let code = FeatureCode::D1;
    let cfg = ctx.cfg;
    let ts = obs.ts_utc_ms;
    let seq = serving_sequence(obs, ctx.recent, 60_000);
    if seq.len() < 4 {
        return ev(cfg, code, 0.0, 0.0, &[]);
    }
    let cells: HashSet<&CellKey> = seq.iter().map(|(_, k)| k).collect();
    let switches = seq.windows(2).filter(|w| w[0].1 != w[1].1).count() as u32;
    let distance = movement_in_window(obs, ctx.recent, 60_000);
    let stationary = distance.map(|d| d < 200.0).unwrap_or(true);
    let q = if obs.geo.is_some() { 1.0 } else { 0.5 };
    let ping_pong = cells.len() == 2 && switches >= 4 && stationary;
    let a = if ping_pong {
        (0.4 + 0.15 * (switches as f64 - 4.0)).clamp(0.4, 1.0)
    } else {
        0.0
    };
    let seconds = (ts - seq[0].0).max(0) / 1000;
    ev(
        cfg,
        code,
        a,
        q,
        &[
            ("switches", switches.to_string()),
            ("seconds", seconds.to_string()),
            ("cells", cells.len().to_string()),
        ],
    )
}

fn d2(obs: &Observation, ctx: &FeatureContext<'_>) -> Evidence {
    let code = FeatureCode::D2;
    let cfg = ctx.cfg;
    let (Some(serving), Some(geo)) = (obs.serving(), obs.geo.as_ref()) else {
        return ev(cfg, code, 0.0, 0.0, &[]);
    };
    if !geo.is_valid() || geo.is_mock {
        return ev(cfg, code, 0.0, 0.0, &[]);
    }
    let previous_changed = ctx
        .recent
        .iter()
        .rev()
        .find_map(|o| o.serving())
        .map(|s| s.key != serving.key)
        .unwrap_or(false);
    if !previous_changed {
        return ev(cfg, code, 0.0, 0.0, &[]);
    }
    let Some(known) = ctx.external.known_for(&serving.key) else {
        return ev(cfg, code, 0.0, 0.0, &[]);
    };
    let distance_km = haversine_m(geo.lat, geo.lon, known.lat, known.lon) / 1000.0;
    let speed = geo.speed_mps.unwrap_or(0.0) as f64;
    let acc = geo.accuracy_or_default();
    let q = if acc <= 100.0 { 0.7 } else { 0.3 };
    let a = if distance_km > 15.0 && speed < 50.0 {
        ((distance_km - 15.0) / 15.0 + 0.3).clamp(0.3, 1.0)
    } else {
        0.0
    };
    ev(
        cfg,
        code,
        a,
        q,
        &[
            ("distance_km", f1(distance_km)),
            ("speed", f1(speed)),
            ("accuracy", f1(acc as f64)),
        ],
    )
}

fn d3(obs: &Observation, ctx: &FeatureContext<'_>) -> Evidence {
    let code = FeatureCode::D3;
    let cfg = ctx.cfg;
    let Some(serving) = obs.serving() else {
        return ev(cfg, code, 0.0, 0.0, &[]);
    };
    let ts = obs.ts_utc_ms;
    let mut seq: Vec<Option<u32>> = ctx
        .recent
        .iter()
        .filter(|o| ts - o.ts_utc_ms <= 60_000)
        .filter_map(|o| {
            o.serving()
                .filter(|s| s.key.rat == serving.key.rat && s.key.plmn == serving.key.plmn)
                .map(|s| s.key.area)
        })
        .collect();
    seq.push(serving.key.area);
    if seq.len() < 3 {
        return ev(cfg, code, 0.0, 0.0, &[]);
    }
    let changes = seq
        .windows(2)
        .filter(|w| w[0].is_some() && w[1].is_some() && w[0] != w[1])
        .count() as u32;
    let moved_far = movement_in_window(obs, ctx.recent, 60_000)
        .map(|d| d > 500.0)
        .unwrap_or(false);
    let q = if obs.geo.is_some() { 0.8 } else { 0.4 };
    let a = if changes >= 3 && !moved_far {
        ((changes as f64 - 1.0) / 3.0).clamp(0.4, 0.9)
    } else {
        0.0
    };
    ev(
        cfg,
        code,
        a,
        q,
        &[("changes", changes.to_string()), ("seconds", "60".into())],
    )
}

fn d4(obs: &Observation, ctx: &FeatureContext<'_>) -> Evidence {
    let code = FeatureCode::D4;
    let cfg = ctx.cfg;
    let ts = obs.ts_utc_ms;
    let mut states: Vec<(ServiceState, DataState)> = ctx
        .recent
        .iter()
        .filter(|o| ts - o.ts_utc_ms <= 60_000)
        .map(|o| (o.network.service_state, o.network.data_state))
        .collect();
    if states.len() < 4 {
        return ev(cfg, code, 0.0, 0.0, &[]);
    }
    states.push((obs.network.service_state, obs.network.data_state));
    let mut flips = 0u32;
    for pair in states.windows(2) {
        let service_flip = matches!(
            (pair[0].0, pair[1].0),
            (ServiceState::InService, ServiceState::OutOfService)
                | (ServiceState::OutOfService, ServiceState::InService)
                | (ServiceState::InService, ServiceState::Emergency)
                | (ServiceState::Emergency, ServiceState::InService)
        );
        let data_flip = matches!(
            (pair[0].1, pair[1].1),
            (DataState::Connected, DataState::Disconnected)
                | (DataState::Disconnected, DataState::Connected)
                | (DataState::Connected, DataState::Suspended)
                | (DataState::Suspended, DataState::Connected)
        );
        if service_flip || data_flip {
            flips += 1;
        }
    }
    let strong = serving_strong(obs, cfg);
    let a = if flips >= 4 && strong {
        (flips as f64 / 8.0).clamp(0.5, 1.0)
    } else {
        0.0
    };
    ev(
        cfg,
        code,
        a,
        1.0,
        &[("flips", flips.to_string()), ("seconds", "60".into())],
    )
}

fn d5(obs: &Observation, ctx: &FeatureContext<'_>) -> Evidence {
    let code = FeatureCode::D5;
    let cfg = ctx.cfg;
    let ts = obs.ts_utc_ms;
    let seq = serving_sequence(obs, ctx.recent, 60_000);
    if seq.len() < 5 {
        return ev(cfg, code, 0.0, 0.0, &[]);
    }
    let switches = seq.windows(2).filter(|w| w[0].1 != w[1].1).count() as u32;
    let speed = obs.geo.as_ref().and_then(|g| g.speed_mps).unwrap_or(0.0) as f64;
    let expected = ((speed * 60.0) / 500.0).floor().max(1.0);
    let moved_far = movement_in_window(obs, ctx.recent, 60_000)
        .map(|d| d > 300.0)
        .unwrap_or(false);
    let q = if obs.geo.is_some() { 0.8 } else { 0.4 };
    let a = if switches as f64 >= expected + 4.0 && !moved_far {
        0.5
    } else {
        0.0
    };
    ev(
        cfg,
        code,
        a,
        q,
        &[
            ("switches", switches.to_string()),
            ("expected", format!("{expected:.0}")),
            ("seconds", "60".into()),
            ("ts", ts.to_string()),
        ],
    )
}

// ---------------------------------------------------------------------------
// E. External and historical context (EXT)
// ---------------------------------------------------------------------------

fn e1(obs: &Observation, ctx: &FeatureContext<'_>) -> Evidence {
    let code = FeatureCode::E1;
    let cfg = ctx.cfg;
    let external = ctx.external;
    if !external.enabled || !external.lookup_ok || external.area_known_count < 5 {
        return ev(cfg, code, 0.0, 0.0, &[]);
    }
    let Some(serving) = obs.serving() else {
        return ev(cfg, code, 0.0, 0.0, &[]);
    };
    let known = external.known_for(&serving.key).is_some();
    ev(
        cfg,
        code,
        if known { 0.0 } else { 0.6 },
        1.0,
        &[
            ("count", external.area_known_count.to_string()),
            ("cell", serving.key.display()),
        ],
    )
}

fn e2(obs: &Observation, ctx: &FeatureContext<'_>) -> Evidence {
    let code = FeatureCode::E2;
    let cfg = ctx.cfg;
    let external = ctx.external;
    let Some(serving) = obs.serving() else {
        return ev(cfg, code, 0.0, 0.0, &[]);
    };
    if !external.enabled || !external.lookup_ok || !external.coverage_ok {
        return ev(cfg, code, 0.0, 0.0, &[]);
    }
    let unknown_operator = external.area_operator_known == Some(false);
    let roaming = obs.sim.roaming.unwrap_or(false);
    let a = if unknown_operator && !roaming {
        0.4
    } else {
        0.0
    };
    ev(cfg, code, a, 0.8, &[("plmn", serving.key.plmn.display())])
}

fn e3(obs: &Observation, ctx: &FeatureContext<'_>) -> Evidence {
    let code = FeatureCode::E3;
    let cfg = ctx.cfg;
    let Some(serving) = obs.serving() else {
        return ev(cfg, code, 0.0, 0.0, &[]);
    };
    if !serving.is_strong(cfg.watchdog_rsrp_dbm, cfg.strong_rssi_dbm) {
        return ev(cfg, code, 0.0, 0.0, &[]);
    }
    let (age_ms, observations) = match ctx.serving_history {
        Some(h) => ((obs.ts_utc_ms - h.first_seen_ms).max(0), h.observations),
        None => (0, 0),
    };
    let age_s = age_ms as f64 / 1000.0;
    let a = if observations <= 3 {
        0.5 * (-age_s / cfg.novelty_half_life_s.max(1.0) * std::f64::consts::LN_2).exp()
    } else {
        0.0
    };
    ev(
        cfg,
        code,
        a,
        1.0,
        &[
            ("cell", serving.key.display()),
            ("age", format!("{age_s:.0}")),
        ],
    )
}

fn e4(obs: &Observation, ctx: &FeatureContext<'_>) -> Evidence {
    let code = FeatureCode::E4;
    let cfg = ctx.cfg;
    let Some(serving) = obs.serving() else {
        return ev(cfg, code, 0.0, 0.0, &[]);
    };
    let (Some(history), Some(cur_rsrp)) = (ctx.serving_history, serving.signal.rsrp) else {
        return ev(cfg, code, 0.0, 0.0, &[]);
    };
    if history.observations < cfg.baseline_min_cell_history
        || history.served_count > 0
        || history.rsrp.len() < cfg.baseline_min_cell_history as usize
    {
        return ev(cfg, code, 0.0, 0.0, &[]);
    }
    let Some(median) = history.rsrp.median() else {
        return ev(cfg, code, 0.0, 0.0, &[]);
    };
    if median <= -100.0 && cur_rsrp as f64 >= -85.0 && (cur_rsrp as f64 - median) >= 15.0 {
        let a = (((cur_rsrp as f64 - median - 15.0) / 15.0) + 0.5).clamp(0.5, 0.8);
        ev(
            cfg,
            code,
            a,
            1.0,
            &[
                ("cell", serving.key.display()),
                ("from", format!("{median:.0}")),
                ("to", cur_rsrp.to_string()),
            ],
        )
    } else {
        ev(cfg, code, 0.0, 1.0, &[])
    }
}

/// Order evidences by positive contribution (largest first) for explanations.
pub fn top_reasons(evidences: &[Evidence], limit: usize) -> Vec<Evidence> {
    let mut sorted: Vec<Evidence> = evidences
        .iter()
        .filter(|e| e.q > 0.05 && e.a > 0.05 && e.contribution > 0.0)
        .cloned()
        .collect();
    sorted.sort_by(|a, b| b.contribution.total_cmp(&a.contribution));
    sorted.truncate(limit);
    sorted
}

/// Median of an iterator of finite values (re-exported for the controller baselines).
pub fn median_values(values: impl IntoIterator<Item = f64>) -> Option<f64> {
    median_of(values)
}

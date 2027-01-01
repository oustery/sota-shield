use crate::config::CaiConfig;
use crate::model::{CellKey, GeoPoint, Observation, Plmn, Rat};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Samples {
    #[serde(default)]
    pub values: VecDeque<f64>,
    #[serde(default)]
    pub max_values: usize,
}

impl Samples {
    pub fn push(&mut self, value: f64, max_values: usize) {
        if !value.is_finite() {
            return;
        }
        self.max_values = max_values.max(1);
        self.values.push_back(value);
        while self.values.len() > self.max_values {
            self.values.pop_front();
        }
    }

    pub fn len(&self) -> usize {
        self.values.len()
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    pub fn median(&self) -> Option<f64> {
        median_of(self.values.iter().copied())
    }

    pub fn mad(&self) -> Option<f64> {
        let median = self.median()?;
        median_of(self.values.iter().map(|v| (v - median).abs()))
    }
}

pub fn median_of(values: impl IntoIterator<Item = f64>) -> Option<f64> {
    let mut data: Vec<f64> = values.into_iter().filter(|v| v.is_finite()).collect();
    if data.is_empty() {
        return None;
    }
    data.sort_by(f64::total_cmp);
    let mid = data.len() / 2;
    if data.len() % 2 == 0 {
        Some((data[mid - 1] + data[mid]) / 2.0)
    } else {
        Some(data[mid])
    }
}

pub fn cell_id(key: &CellKey) -> String {
    format!(
        "{}:{}:{}:{:?}:{}",
        key.plmn.mcc,
        key.plmn.mnc,
        key.rat.as_str(),
        key.area,
        key.ci
    )
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CellHistory {
    pub key: CellKey,
    pub observations: u32,
    pub served_count: u32,
    pub first_seen_ms: i64,
    pub last_seen_ms: i64,
    pub rsrp: Samples,
    pub rsrq: Samples,
    pub sinr: Samples,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AreaBaseline {
    pub area_key: String,
    pub plmn: Plmn,
    pub rat: Rat,
    pub samples: u32,
    pub rsrp: Samples,
    pub rsrq: Samples,
    pub sinr: Samples,
    pub ta: Samples,
    pub neighbors: Samples,
    pub first_seen_ms: i64,
    pub last_updated_ms: i64,
    /// Neighbour PCI -> number of samples where it was observed.
    pub neighbor_counts: HashMap<u32, u32>,
}

impl AreaBaseline {
    pub fn is_ready(&self, cfg: &CaiConfig) -> bool {
        self.samples >= cfg.baseline_min_samples
            && self.rsrp.len() >= cfg.baseline_min_samples as usize
    }

    pub fn expected_neighbors(&self, min_count: u32) -> usize {
        self.neighbor_counts
            .values()
            .filter(|v| **v >= min_count)
            .count()
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct BaselineStore {
    pub areas: HashMap<String, AreaBaseline>,
    pub cells: HashMap<String, CellHistory>,
}

impl BaselineStore {
    pub fn area_key(geo: &GeoPoint, plmn: &Plmn, rat: Rat, grid_deg: f64) -> Option<String> {
        if !geo.is_valid() || !plmn.is_complete() || grid_deg <= 0.0 {
            return None;
        }
        let lat_i = (geo.lat / grid_deg).floor() as i64;
        let lon_i = (geo.lon / grid_deg).floor() as i64;
        Some(format!(
            "{}:{}:{}:{lat_i}:{lon_i}",
            plmn.mcc,
            plmn.mnc,
            rat.as_str()
        ))
    }

    pub fn area_for(&self, obs: &Observation, cfg: &CaiConfig) -> Option<&AreaBaseline> {
        let geo = obs.geo.as_ref()?;
        let serving = obs.serving()?;
        let key = Self::area_key(
            geo,
            &serving.key.plmn,
            serving.key.rat,
            cfg.baseline_grid_deg,
        )?;
        self.areas.get(&key)
    }

    pub fn cell_history(&self, key: &CellKey) -> Option<&CellHistory> {
        self.cells.get(&cell_id(key))
    }

    pub fn update(&mut self, obs: &Observation, cfg: &CaiConfig) {
        let ts = obs.ts_utc_ms;
        let serving = obs.serving().cloned();

        if let (Some(geo), Some(serving)) = (&obs.geo, &serving)
            && let Some(area_key) = Self::area_key(
                geo,
                &serving.key.plmn,
                serving.key.rat,
                cfg.baseline_grid_deg,
            )
        {
            let area = self
                .areas
                .entry(area_key.clone())
                .or_insert_with(|| AreaBaseline {
                    area_key,
                    plmn: serving.key.plmn.clone(),
                    rat: serving.key.rat,
                    first_seen_ms: ts,
                    ..Default::default()
                });
            if area.first_seen_ms == 0 {
                area.first_seen_ms = ts;
            }
            area.last_updated_ms = ts;
            if let Some(rsrp) = serving.signal.rsrp {
                area.rsrp.push(rsrp as f64, cfg.baseline_max_values);
            }
            if let Some(rsrq) = serving.signal.rsrq {
                area.rsrq.push(rsrq as f64, cfg.baseline_max_values);
            }
            if let Some(sinr) = serving.signal.sinr {
                area.sinr.push(sinr as f64, cfg.baseline_max_values);
            }
            if let Some(ta) = serving.signal.ta {
                area.ta.push(ta as f64, cfg.baseline_max_values);
            }
            if serving.signal.rsrp.is_some() {
                area.samples = area.samples.saturating_add(1);
                area.neighbors
                    .push(obs.neighbors().len() as f64, cfg.baseline_max_values);
            }
            for neighbor in obs.neighbors() {
                if let Some(pci) = neighbor.pci
                    && neighbor.is_strong(cfg.strong_rsrp_dbm, cfg.strong_rssi_dbm)
                {
                    *area.neighbor_counts.entry(pci).or_insert(0) += 1;
                }
            }
        }

        for cell in &obs.cells {
            let id = cell_id(&cell.key);
            let history = self.cells.entry(id).or_insert_with(|| CellHistory {
                key: cell.key.clone(),
                first_seen_ms: ts,
                ..Default::default()
            });
            if history.first_seen_ms == 0 {
                history.first_seen_ms = ts;
            }
            history.last_seen_ms = ts;
            history.observations = history.observations.saturating_add(1);
            if cell.registered {
                history.served_count = history.served_count.saturating_add(1);
            }
            if let Some(rsrp) = cell.signal.rsrp {
                history.rsrp.push(rsrp as f64, cfg.baseline_max_values);
            }
            if let Some(rsrq) = cell.signal.rsrq {
                history.rsrq.push(rsrq as f64, cfg.baseline_max_values);
            }
            if let Some(sinr) = cell.signal.sinr {
                history.sinr.push(sinr as f64, cfg.baseline_max_values);
            }
        }
    }

    pub fn reset(&mut self) {
        self.areas.clear();
        self.cells.clear();
    }

    pub fn prune_areas(&mut self, max_areas: usize) {
        if self.areas.len() <= max_areas {
            return;
        }
        let mut keys: Vec<(String, i64)> = self
            .areas
            .iter()
            .map(|(k, v)| (k.clone(), v.last_updated_ms))
            .collect();
        keys.sort_by_key(|(_, ts)| *ts);
        let remove = self.areas.len() - max_areas;
        for (key, _) in keys.into_iter().take(remove) {
            self.areas.remove(&key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn geo(lat: f64, lon: f64) -> GeoPoint {
        GeoPoint {
            lat,
            lon,
            accuracy_m: Some(10.0),
            altitude_m: None,
            speed_mps: None,
            bearing: None,
            provider: "gps".into(),
            is_mock: false,
            age_ms: Some(0),
            ts_ms: 0,
        }
    }

    #[test]
    fn median_and_mad_are_robust() {
        let s: Vec<f64> = vec![1.0, 2.0, 3.0, 4.0, 100.0];
        assert_eq!(median_of(s), Some(3.0));
        let mut samples = Samples::default();
        for v in [1.0, 2.0, 3.0, 4.0, 100.0] {
            samples.push(v, 10);
        }
        assert_eq!(samples.median(), Some(3.0));
        assert_eq!(samples.mad(), Some(1.0));
    }

    #[test]
    fn grid_key_is_stable_inside_a_cell_and_differs_across_plmn() {
        let g = geo(55.7501, 37.6201);
        let a = BaselineStore::area_key(&g, &Plmn::new("250", "01"), Rat::Lte, 0.002).unwrap();
        let g2 = geo(55.7504, 37.6204);
        let b = BaselineStore::area_key(&g2, &Plmn::new("250", "01"), Rat::Lte, 0.002).unwrap();
        let c = BaselineStore::area_key(&g2, &Plmn::new("250", "02"), Rat::Lte, 0.002).unwrap();
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert!(
            BaselineStore::area_key(&geo(0.0, 0.0), &Plmn::new("250", "01"), Rat::Lte, 0.002)
                .is_none()
        );
    }
}

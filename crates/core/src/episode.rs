use crate::feature::{CategoryContributions, Evidence};
use crate::model::{CellKey, GeoPoint};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const MAX_EPISODE_VALUES: usize = 600;
pub const MAX_TOP_REASONS: usize = 5;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ActiveEpisode {
    pub started_ms: i64,
    pub last_above_ms: i64,
    pub last_seen_ms: i64,
    pub peak_cai: f64,
    pub sum_cai: f64,
    pub samples: u32,
    pub values: Vec<f64>,
    pub peak_confidence: f64,
    pub sum_confidence: f64,
    pub categories: CategoryContributions,
    pub top: Vec<Evidence>,
    pub cells: Vec<CellKey>,
    pub geo: Option<GeoPoint>,
    pub algorithm_version: String,
    pub gap_merged: bool,
    pub last_notify_ms: Option<i64>,
    pub notified_level: u8,
}

impl ActiveEpisode {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        ts_ms: i64,
        cai: f64,
        confidence: f64,
        categories: CategoryContributions,
        evidences: &[Evidence],
        cell: Option<&CellKey>,
        geo: Option<&GeoPoint>,
        algorithm_version: &str,
    ) -> Self {
        let mut episode = Self {
            started_ms: ts_ms,
            last_above_ms: ts_ms,
            last_seen_ms: ts_ms,
            algorithm_version: algorithm_version.to_string(),
            ..Default::default()
        };
        episode.absorb(ts_ms, cai, confidence, categories, evidences, cell, geo);
        episode
    }

    #[allow(clippy::too_many_arguments)]
    pub fn absorb(
        &mut self,
        ts_ms: i64,
        cai: f64,
        confidence: f64,
        categories: CategoryContributions,
        evidences: &[Evidence],
        cell: Option<&CellKey>,
        geo: Option<&GeoPoint>,
    ) {
        if self.samples > 0 && ts_ms.saturating_sub(self.last_seen_ms) > 15_000 {
            self.gap_merged = true;
        }
        self.last_seen_ms = ts_ms;
        self.last_above_ms = ts_ms;
        self.samples = self.samples.saturating_add(1);
        self.peak_cai = self.peak_cai.max(cai);
        self.sum_cai += cai;
        self.peak_confidence = self.peak_confidence.max(confidence);
        self.sum_confidence += confidence;
        if self.values.len() < MAX_EPISODE_VALUES {
            self.values.push(cai);
        }
        self.categories.max_merge(categories);

        let mut merged: BTreeMap<String, Evidence> = BTreeMap::new();
        for evidence in self.top.iter().chain(evidences.iter()) {
            if evidence.q <= 0.05 || evidence.a <= 0.05 {
                continue;
            }
            let key = evidence.code.code().to_string();
            match merged.get(&key) {
                Some(existing) if existing.contribution >= evidence.contribution => {}
                _ => {
                    merged.insert(key, evidence.clone());
                }
            }
        }
        let mut top: Vec<Evidence> = merged.into_values().collect();
        top.sort_by(|a, b| b.contribution.total_cmp(&a.contribution));
        top.truncate(MAX_TOP_REASONS);
        self.top = top;

        if let Some(cell) = cell
            && !self.cells.contains(cell)
            && self.cells.len() < 16
        {
            self.cells.push(cell.clone());
        }
        if let Some(geo) = geo
            && geo.is_valid()
            && !geo.is_mock
        {
            self.geo = Some(geo.clone());
        }
    }

    pub fn finish(self, ended_ms: i64) -> FinishedEpisode {
        let ended = ended_ms.max(self.started_ms);
        let count = self.samples.max(1) as f64;
        let mut sorted = self.values.clone();
        sorted.sort_by(f64::total_cmp);
        let median = if sorted.is_empty() {
            self.peak_cai
        } else if sorted.len() % 2 == 0 {
            (sorted[sorted.len() / 2 - 1] + sorted[sorted.len() / 2]) / 2.0
        } else {
            sorted[sorted.len() / 2]
        };
        FinishedEpisode {
            started_ms: self.started_ms,
            ended_ms: ended,
            duration_ms: (ended - self.started_ms).max(0),
            peak_cai: self.peak_cai,
            mean_cai: self.sum_cai / count,
            median_cai: median,
            peak_confidence: self.peak_confidence,
            mean_confidence: self.sum_confidence / count,
            categories: self.categories,
            top: self.top,
            cells: self.cells,
            geo: self.geo,
            algorithm_version: self.algorithm_version,
            samples: self.samples,
            gap_merged: self.gap_merged,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct FinishedEpisode {
    pub started_ms: i64,
    pub ended_ms: i64,
    pub duration_ms: i64,
    pub peak_cai: f64,
    pub mean_cai: f64,
    pub median_cai: f64,
    pub peak_confidence: f64,
    pub mean_confidence: f64,
    pub categories: CategoryContributions,
    pub top: Vec<Evidence>,
    pub cells: Vec<CellKey>,
    pub geo: Option<GeoPoint>,
    pub algorithm_version: String,
    pub samples: u32,
    pub gap_merged: bool,
}

impl FinishedEpisode {
    pub fn cai_level(&self) -> &'static str {
        if self.peak_cai >= 80.0 {
            "critical"
        } else if self.peak_cai >= 60.0 {
            "high"
        } else if self.peak_cai >= 40.0 {
            "anomaly"
        } else if self.peak_cai >= 20.0 {
            "watch"
        } else {
            "baseline"
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub enum EpisodeEvent {
    #[default]
    None,
    Started,
    Updated,
    Ended(Box<FinishedEpisode>),
}

impl EpisodeEvent {
    pub fn is_started(&self) -> bool {
        matches!(self, EpisodeEvent::Started)
    }

    pub fn is_ended(&self) -> bool {
        matches!(self, EpisodeEvent::Ended(_))
    }
}

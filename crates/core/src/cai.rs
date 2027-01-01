use crate::baseline::BaselineStore;
use crate::confidence::{ConfidenceInputs, ConfidenceParts, compute, has_critical_missing_fields};
use crate::config::CaiConfig;
use crate::episode::{ActiveEpisode, EpisodeEvent};
use crate::feature::{Category, CategoryContributions, Evidence};
use crate::features::{ExternalContext, FeatureContext, top_reasons};
use crate::model::{ALGORITHM_VERSION, Observation};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

const MAX_RECENT: usize = 90;
const NEIGHBOR_CAPABILITY_TTL_MS: i64 = 600_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Zone {
    Baseline,
    Watch,
    Anomaly,
    High,
    Critical,
}

impl Zone {
    pub fn from_cai(cai: f64, cfg: &CaiConfig) -> Self {
        if cai >= cfg.critical_threshold {
            Zone::Critical
        } else if cai >= cfg.high_threshold {
            Zone::High
        } else if cai >= cfg.anomaly_threshold {
            Zone::Anomaly
        } else if cai >= cfg.watch_threshold {
            Zone::Watch
        } else {
            Zone::Baseline
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Zone::Baseline => "baseline",
            Zone::Watch => "watch",
            Zone::Anomaly => "anomaly",
            Zone::High => "high",
            Zone::Critical => "critical",
        }
    }

    pub fn parse(code: &str) -> Self {
        match code {
            "watch" => Zone::Watch,
            "anomaly" => Zone::Anomaly,
            "high" => Zone::High,
            "critical" => Zone::Critical,
            _ => Zone::Baseline,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GuardApplied {
    pub code: String,
    pub cap: f64,
    pub detail: String,
}

#[derive(Clone, Debug)]
pub struct Evaluation {
    pub ts_ms: i64,
    pub cai_raw: f64,
    pub cai: f64,
    pub zone: Zone,
    pub confidence: f64,
    pub confidence_parts: ConfidenceParts,
    pub categories: CategoryContributions,
    pub positive_categories: Vec<Category>,
    pub evidences: Vec<Evidence>,
    pub top_reasons: Vec<Evidence>,
    pub guards: Vec<GuardApplied>,
    pub high_confirmed: bool,
    pub should_notify: bool,
    pub notify_level: Option<u8>,
    pub episode_event: EpisodeEvent,
    pub neighbor_capable: bool,
    pub critical_missing_fields: bool,
    pub window_samples: u32,
    pub window_duration_ms: i64,
    pub algorithm_version: String,
}

impl Evaluation {
    pub fn weighted_sum_e(&self) -> f64 {
        self.categories.idn
            + self.categories.sig
            + self.categories.top
            + self.categories.mob
            + self.categories.ext
    }

    pub fn active_evidences(&self) -> Vec<&Evidence> {
        let mut active: Vec<&Evidence> = self
            .evidences
            .iter()
            .filter(|e| e.q > 0.05 && e.a.abs() > 0.01)
            .collect();
        active.sort_by(|a, b| b.contribution.abs().total_cmp(&a.contribution.abs()));
        active
    }
}

pub struct CaiEngine {
    pub config: CaiConfig,
    pub baseline: BaselineStore,
    pub external: ExternalContext,
    recent: VecDeque<Observation>,
    ewma: Option<f64>,
    alert_confirmed: bool,
    above_streak: u32,
    below_streak: u32,
    above_since_ms: Option<i64>,
    below_since_ms: Option<i64>,
    window_start_ms: Option<i64>,
    window_samples: u32,
    window_duration_ms: i64,
    last_obs_ms: Option<i64>,
    neighbor_capability_until_ms: Option<i64>,
    pub active_episode: Option<ActiveEpisode>,
    pub episodes_started: u64,
}

impl Default for CaiEngine {
    fn default() -> Self {
        Self::new(CaiConfig::default())
    }
}

impl CaiEngine {
    pub fn new(config: CaiConfig) -> Self {
        Self {
            config,
            baseline: BaselineStore::default(),
            external: ExternalContext::default(),
            recent: VecDeque::new(),
            ewma: None,
            alert_confirmed: false,
            above_streak: 0,
            below_streak: 0,
            above_since_ms: None,
            below_since_ms: None,
            window_start_ms: None,
            window_samples: 0,
            window_duration_ms: 0,
            last_obs_ms: None,
            neighbor_capability_until_ms: None,
            active_episode: None,
            episodes_started: 0,
        }
    }

    pub fn recent(&self) -> &VecDeque<Observation> {
        &self.recent
    }

    pub fn reset_baseline(&mut self) {
        self.baseline.reset();
        self.recent.clear();
        self.window_start_ms = None;
        self.window_samples = 0;
        self.window_duration_ms = 0;
    }

    pub fn reset_all(&mut self) {
        let config = self.config.clone();
        let mut fresh = Self::new(config);
        fresh.external = self.external.clone();
        *self = fresh;
    }

    fn update_window(&mut self, ts_ms: i64) {
        match self.last_obs_ms {
            Some(prev)
                if ts_ms.saturating_sub(prev) <= self.config.window_gap_ms && ts_ms >= prev =>
            {
                self.window_samples = self.window_samples.saturating_add(1);
                self.window_duration_ms = ts_ms - self.window_start_ms.unwrap_or(ts_ms);
            }
            _ => {
                self.window_start_ms = Some(ts_ms);
                self.window_samples = 1;
                self.window_duration_ms = 0;
            }
        }
    }

    fn update_hysteresis(&mut self, ts_ms: i64, cai: f64) {
        let cfg = &self.config;
        if cai >= cfg.high_threshold {
            self.below_since_ms = None;
            self.below_streak = 0;
            if self.above_since_ms.is_none() {
                self.above_since_ms = Some(ts_ms);
            }
            self.above_streak = self.above_streak.saturating_add(1);
            if !self.alert_confirmed
                && (self.above_streak >= cfg.enter_samples
                    || ts_ms - self.above_since_ms.unwrap_or(ts_ms) >= cfg.enter_ms)
            {
                self.alert_confirmed = true;
            }
        } else {
            self.above_streak = 0;
            self.above_since_ms = None;
            if self.alert_confirmed {
                if self.below_since_ms.is_none() {
                    self.below_since_ms = Some(ts_ms);
                }
                self.below_streak = self.below_streak.saturating_add(1);
                if self.below_streak >= cfg.exit_samples
                    || ts_ms - self.below_since_ms.unwrap_or(ts_ms) >= cfg.exit_ms
                {
                    self.alert_confirmed = false;
                    self.below_streak = 0;
                    self.below_since_ms = None;
                }
            } else {
                self.below_streak = 0;
                self.below_since_ms = None;
            }
        }
    }

    pub fn evaluate(&mut self, obs: &Observation) -> Evaluation {
        let ts = if obs.ts_utc_ms > 0 {
            obs.ts_utc_ms
        } else {
            self.last_obs_ms.unwrap_or(0) + 1_000
        };
        let cfg = self.config.clone();

        if obs.neighbor_reporting == Some(true) || !obs.neighbors().is_empty() {
            self.neighbor_capability_until_ms = Some(ts + NEIGHBOR_CAPABILITY_TTL_MS);
        }
        let neighbor_capable = self
            .neighbor_capability_until_ms
            .map(|until| ts <= until)
            .unwrap_or(false);

        self.update_window(ts);

        let evidences = {
            let area = self.baseline.area_for(obs, &cfg);
            let serving_history = obs
                .serving()
                .and_then(|s| self.baseline.cell_history(&s.key));
            let ctx = FeatureContext {
                cfg: &cfg,
                area,
                serving_history,
                recent: &self.recent,
                external: &self.external,
                neighbor_capable,
            };
            crate::features::evaluate(obs, &ctx)
        };

        let mut categories = CategoryContributions::default();
        for evidence in &evidences {
            if evidence.q > 0.05 {
                categories.add(evidence.code.category(), evidence.contribution);
            }
        }
        let e = categories.idn + categories.sig + categories.top + categories.mob + categories.ext;
        let logit = cfg.beta0 + cfg.lambda * e;
        let cai_raw = 100.0 / (1.0 + (-logit).exp());
        let smoothed = match self.ewma {
            Some(prev) => cfg.ewma_alpha * cai_raw + (1.0 - cfg.ewma_alpha) * prev,
            None => cai_raw,
        };
        self.ewma = Some(smoothed);

        let previous_gap_ms = self.last_obs_ms.map(|prev| ts.saturating_sub(prev));
        let confidence_inputs = ConfidenceInputs {
            obs,
            cfg: &cfg,
            window_samples: self.window_samples,
            window_duration_ms: self.window_duration_ms,
            previous_gap_ms,
            neighbor_capable,
            external_configured: self.external.enabled,
            external_lookup_ok: self.external.lookup_ok,
            external_coverage_ok: self.external.coverage_ok,
        };
        let (confidence, confidence_parts) = compute(&confidence_inputs);
        let critical_missing_fields = has_critical_missing_fields(obs);

        let positive_categories = categories.positive_categories(cfg.significant_cat_contribution);
        let mut guards: Vec<GuardApplied> = Vec::new();
        let mut cai = smoothed.clamp(0.0, 100.0);

        if positive_categories.len() <= 1 && cai > cfg.one_category_cap {
            cai = cfg.one_category_cap;
            guards.push(GuardApplied {
                code: "one_category_cap".into(),
                cap: cfg.one_category_cap,
                detail: "балл ограничен: положительный вклад только одной категории".into(),
            });
        }
        if cai >= cfg.high_threshold && positive_categories.len() < cfg.high_min_categories {
            cai = cai.min(cfg.one_category_cap);
            guards.push(GuardApplied {
                code: "high_needs_two_categories".into(),
                cap: cfg.one_category_cap,
                detail: format!(
                    "для зоны ≥60 нужны минимум {} категорий, активна {}",
                    cfg.high_min_categories,
                    positive_categories.len()
                ),
            });
        }
        if cai >= cfg.critical_threshold {
            let mut missing: Vec<String> = Vec::new();
            if positive_categories.len() < cfg.critical_min_categories {
                missing.push(format!("категорий < {}", cfg.critical_min_categories));
            }
            if confidence < cfg.critical_min_confidence {
                missing.push(format!(
                    "уверенность < {:.0}%",
                    cfg.critical_min_confidence * 100.0
                ));
            }
            if self.window_samples < cfg.critical_min_samples {
                missing.push(format!("сэмплов < {}", cfg.critical_min_samples));
            }
            if self.window_duration_ms < cfg.critical_min_duration_ms {
                missing.push(format!("окно < {} с", cfg.critical_min_duration_ms / 1000));
            }
            if critical_missing_fields {
                missing.push("критические поля неполны".into());
            }
            if !missing.is_empty() {
                cai = cai.min(cfg.noncritical_cap);
                guards.push(GuardApplied {
                    code: "critical_conditions".into(),
                    cap: cfg.noncritical_cap,
                    detail: missing.join("; "),
                });
            }
        }
        let zone = Zone::from_cai(cai, &cfg);

        self.update_hysteresis(ts, cai);
        let high_confirmed = self.alert_confirmed;

        let mut episode_event = EpisodeEvent::None;
        let mut finished_to_take = false;
        if let Some(episode) = self.active_episode.as_mut() {
            if cai >= cfg.episode_exit_threshold {
                episode.absorb(
                    ts,
                    cai,
                    confidence,
                    categories,
                    &evidences,
                    obs.serving().map(|s| &s.key),
                    obs.geo.as_ref(),
                );
                episode_event = EpisodeEvent::Updated;
            } else if ts.saturating_sub(episode.last_above_ms) <= cfg.episode_gap_merge_ms {
                episode.gap_merged = true;
                episode_event = EpisodeEvent::Updated;
            } else {
                finished_to_take = true;
            }
        } else if cai >= cfg.episode_start_threshold {
            let episode = ActiveEpisode::new(
                ts,
                cai,
                confidence,
                categories,
                &evidences,
                obs.serving().map(|s| &s.key),
                obs.geo.as_ref(),
                ALGORITHM_VERSION,
            );
            self.active_episode = Some(episode);
            self.episodes_started = self.episodes_started.saturating_add(1);
            episode_event = EpisodeEvent::Started;
        }
        if finished_to_take && let Some(episode) = self.active_episode.take() {
            let last_above_ms = episode.last_above_ms;
            let finished = episode.finish(last_above_ms);
            episode_event = EpisodeEvent::Ended(Box::new(finished));
        }

        let mut should_notify = false;
        let mut notify_level = None;
        if high_confirmed
            && confidence >= cfg.notify_confidence
            && cai >= cfg.notify_threshold
            && let Some(episode) = self.active_episode.as_mut()
        {
            let level: u8 = if cai >= cfg.critical_notify_level {
                80
            } else {
                60
            };
            if level > episode.notified_level {
                let cooldown_ok = episode
                    .last_notify_ms
                    .map(|last| ts.saturating_sub(last) >= cfg.notify_cooldown_ms)
                    .unwrap_or(true);
                if episode.notified_level == 0 || cooldown_ok {
                    episode.notified_level = level;
                    episode.last_notify_ms = Some(ts);
                    should_notify = true;
                    notify_level = Some(level);
                }
            }
        }

        let top = top_reasons(&evidences, 3);

        // Update learning state only after all features were computed against the previous history.
        self.baseline.update(obs, &cfg);
        self.baseline.prune_areas(512);
        self.recent.push_back(obs.clone());
        while self.recent.len() > MAX_RECENT {
            self.recent.pop_front();
        }
        self.last_obs_ms = Some(ts);

        Evaluation {
            ts_ms: ts,
            cai_raw,
            cai,
            zone,
            confidence,
            confidence_parts,
            categories,
            positive_categories,
            evidences,
            top_reasons: top,
            guards,
            high_confirmed,
            should_notify,
            notify_level,
            episode_event,
            neighbor_capable,
            critical_missing_fields,
            window_samples: self.window_samples,
            window_duration_ms: self.window_duration_ms,
            algorithm_version: ALGORITHM_VERSION.to_string(),
        }
    }
}

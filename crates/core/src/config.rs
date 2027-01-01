use crate::feature::{Category, FeatureCode};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct CategoryWeights {
    pub idn: f64,
    pub sig: f64,
    pub top: f64,
    pub mob: f64,
    pub ext: f64,
}

impl Default for CategoryWeights {
    fn default() -> Self {
        Self {
            idn: 0.25,
            sig: 0.25,
            top: 0.20,
            mob: 0.15,
            ext: 0.15,
        }
    }
}

impl CategoryWeights {
    pub fn get(&self, category: Category) -> f64 {
        match category {
            Category::Idn => self.idn,
            Category::Sig => self.sig,
            Category::Top => self.top,
            Category::Mob => self.mob,
            Category::Ext => self.ext,
        }
    }

    pub fn sum(&self) -> f64 {
        self.idn + self.sig + self.top + self.mob + self.ext
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct FeatureWeights {
    pub a1: f64,
    pub a2: f64,
    pub a3: f64,
    pub a4: f64,
    pub a5: f64,
    pub b1: f64,
    pub b2: f64,
    pub b3: f64,
    pub b4: f64,
    pub b5: f64,
    pub c1: f64,
    pub c2: f64,
    pub c3: f64,
    pub c4: f64,
    pub c5: f64,
    pub d1: f64,
    pub d2: f64,
    pub d3: f64,
    pub d4: f64,
    pub d5: f64,
    pub e1: f64,
    pub e2: f64,
    pub e3: f64,
    pub e4: f64,
}

impl Default for FeatureWeights {
    fn default() -> Self {
        Self {
            a1: 0.30,
            a2: 0.20,
            a3: 0.20,
            a4: 0.10,
            a5: 0.20,
            b1: 0.25,
            b2: 0.25,
            b3: 0.20,
            b4: 0.15,
            b5: 0.15,
            c1: 0.30,
            c2: 0.25,
            c3: 0.20,
            c4: 0.15,
            c5: 0.10,
            d1: 0.30,
            d2: 0.25,
            d3: 0.15,
            d4: 0.20,
            d5: 0.10,
            e1: 0.35,
            e2: 0.20,
            e3: 0.25,
            e4: 0.20,
        }
    }
}

impl FeatureWeights {
    pub fn get(&self, code: FeatureCode) -> f64 {
        match code {
            FeatureCode::A1 => self.a1,
            FeatureCode::A2 => self.a2,
            FeatureCode::A3 => self.a3,
            FeatureCode::A4 => self.a4,
            FeatureCode::A5 => self.a5,
            FeatureCode::B1 => self.b1,
            FeatureCode::B2 => self.b2,
            FeatureCode::B3 => self.b3,
            FeatureCode::B4 => self.b4,
            FeatureCode::B5 => self.b5,
            FeatureCode::C1 => self.c1,
            FeatureCode::C2 => self.c2,
            FeatureCode::C3 => self.c3,
            FeatureCode::C4 => self.c4,
            FeatureCode::C5 => self.c5,
            FeatureCode::D1 => self.d1,
            FeatureCode::D2 => self.d2,
            FeatureCode::D3 => self.d3,
            FeatureCode::D4 => self.d4,
            FeatureCode::D5 => self.d5,
            FeatureCode::E1 => self.e1,
            FeatureCode::E2 => self.e2,
            FeatureCode::E3 => self.e3,
            FeatureCode::E4 => self.e4,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct CaiConfig {
    pub beta0: f64,
    pub lambda: f64,
    pub ewma_alpha: f64,
    pub category_weights: CategoryWeights,
    pub weights: FeatureWeights,

    pub strong_rsrp_dbm: i32,
    pub strong_rssi_dbm: i32,
    pub very_strong_rsrp_dbm: i32,
    pub very_strong_rssi_dbm: i32,
    pub watchdog_rsrp_dbm: i32,
    pub rsrq_bad_dbm: f64,
    pub sinr_bad_db: f64,
    pub quality_drop_db: f64,
    pub rsrp_stable_db: f64,
    pub local_jump_rsrp_db: f64,
    pub local_jump_rsrq_db: f64,
    pub local_jump_sinr_db: f64,
    pub novelty_half_life_s: f64,

    pub baseline_min_samples: u32,
    pub baseline_grid_deg: f64,
    pub baseline_max_values: usize,

    pub significant_cat_contribution: f64,
    pub watch_threshold: f64,
    pub anomaly_threshold: f64,
    pub high_threshold: f64,
    pub critical_threshold: f64,
    pub high_min_categories: usize,
    pub critical_min_categories: usize,
    pub critical_min_confidence: f64,
    pub critical_min_samples: u32,
    pub critical_min_duration_ms: i64,
    pub one_category_cap: f64,
    pub noncritical_cap: f64,

    pub enter_samples: u32,
    pub enter_ms: i64,
    pub exit_samples: u32,
    pub exit_ms: i64,

    pub episode_start_threshold: f64,
    pub episode_exit_threshold: f64,
    pub episode_gap_merge_ms: i64,

    pub notify_threshold: f64,
    pub notify_confidence: f64,
    pub notify_cooldown_ms: i64,
    pub critical_notify_level: f64,

    pub window_gap_ms: i64,
    pub confidence_window_samples: u32,
    pub confidence_window_ms: i64,
    pub baseline_min_cell_history: u32,
}

impl Default for CaiConfig {
    fn default() -> Self {
        Self {
            beta0: -1.5,
            lambda: 5.0,
            ewma_alpha: 0.3,
            category_weights: CategoryWeights::default(),
            weights: FeatureWeights::default(),
            strong_rsrp_dbm: -105,
            strong_rssi_dbm: -87,
            very_strong_rsrp_dbm: -85,
            very_strong_rssi_dbm: -70,
            watchdog_rsrp_dbm: -100,
            rsrq_bad_dbm: -15.0,
            sinr_bad_db: 0.0,
            quality_drop_db: 4.0,
            rsrp_stable_db: 4.0,
            local_jump_rsrp_db: 12.0,
            local_jump_rsrq_db: 8.0,
            local_jump_sinr_db: 8.0,
            novelty_half_life_s: 300.0,
            baseline_min_samples: 12,
            baseline_grid_deg: 0.002,
            baseline_max_values: 50,
            significant_cat_contribution: 0.02,
            watch_threshold: 20.0,
            anomaly_threshold: 40.0,
            high_threshold: 60.0,
            critical_threshold: 80.0,
            high_min_categories: 2,
            critical_min_categories: 3,
            critical_min_confidence: 0.7,
            critical_min_samples: 8,
            critical_min_duration_ms: 20_000,
            one_category_cap: 59.0,
            noncritical_cap: 79.0,
            enter_samples: 2,
            enter_ms: 8_000,
            exit_samples: 3,
            exit_ms: 30_000,
            episode_start_threshold: 40.0,
            episode_exit_threshold: 30.0,
            episode_gap_merge_ms: 60_000,
            notify_threshold: 60.0,
            notify_confidence: 0.6,
            notify_cooldown_ms: 300_000,
            critical_notify_level: 80.0,
            window_gap_ms: 30_000,
            confidence_window_samples: 8,
            confidence_window_ms: 20_000,
            baseline_min_cell_history: 5,
        }
    }
}

impl CaiConfig {
    /// Validate that category and per-category feature weights sum to 1.
    pub fn validate(&self) -> Result<(), String> {
        if (self.category_weights.sum() - 1.0).abs() > 1e-6 {
            return Err(format!(
                "category weights sum to {}",
                self.category_weights.sum()
            ));
        }
        for category in Category::ALL {
            let sum: f64 = FeatureCode::ALL
                .iter()
                .filter(|c| c.category() == category)
                .map(|c| self.weights.get(*c))
                .sum();
            if (sum - 1.0).abs() > 1e-6 {
                return Err(format!("weights for {} sum to {sum}", category.code()));
            }
        }
        if self.beta0 > 0.0 || self.lambda <= 0.0 {
            return Err("beta0 must be <= 0 and lambda > 0".to_string());
        }
        if !(0.0..=1.0).contains(&self.ewma_alpha) {
            return Err("ewma_alpha must be in [0, 1]".to_string());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_weights_are_normalised() {
        CaiConfig::default().validate().unwrap();
    }

    #[test]
    fn calibration_reference_points() {
        let cfg = CaiConfig::default();
        for (e, expected) in [
            (0.0, 18.0),
            (0.1, 27.0),
            (0.2, 38.0),
            (0.3, 50.0),
            (0.5, 73.0),
            (0.7, 88.0),
            (1.0, 97.0),
        ] {
            let cai = 100.0 / (1.0 + (-(cfg.beta0 + cfg.lambda * e)).exp());
            assert!((cai - expected).abs() < 1.5, "E={e}: {cai} vs {expected}");
        }
    }
}

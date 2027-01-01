use crate::config::CaiConfig;
use crate::model::{Observation, Rat};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ConfidenceParts {
    pub time: f64,
    pub fields: f64,
    pub location: f64,
    pub external: f64,
    pub continuity: f64,
}

impl ConfidenceParts {
    pub fn total(&self) -> f64 {
        (0.30 * self.time
            + 0.30 * self.fields
            + 0.20 * self.location
            + 0.10 * self.external
            + 0.10 * self.continuity)
            .clamp(0.0, 1.0)
    }
}

pub struct ConfidenceInputs<'a> {
    pub obs: &'a Observation,
    pub cfg: &'a CaiConfig,
    pub window_samples: u32,
    pub window_duration_ms: i64,
    pub previous_gap_ms: Option<i64>,
    pub neighbor_capable: bool,
    pub external_configured: bool,
    pub external_lookup_ok: bool,
    pub external_coverage_ok: bool,
}

pub fn compute(inputs: &ConfidenceInputs<'_>) -> (f64, ConfidenceParts) {
    let cfg = inputs.cfg;
    let obs = inputs.obs;

    let time = {
        let n =
            (inputs.window_samples as f64 / cfg.confidence_window_samples.max(1) as f64).min(1.0);
        let d = (inputs.window_duration_ms.max(0) as f64 / cfg.confidence_window_ms.max(1) as f64)
            .min(1.0);
        (0.5 * n + 0.5 * d).clamp(0.0, 1.0)
    };

    let fields: f64 = match obs.serving() {
        None => 0.0,
        Some(serving) => {
            let mut score = 0.0;
            if serving.key.plmn.is_complete() && serving.key.ci > 0 {
                score += 0.30;
            }
            if serving.signal.rsrp.is_some() {
                score += 0.20;
            }
            if serving.signal.has_quality_metric() {
                score += 0.15;
            }
            if serving.pci.is_some() {
                score += 0.10;
            }
            if serving.key.area.is_some() || !serving.key.rat.requires_tac() {
                score += 0.10;
            }
            if serving.arfcn.is_some() {
                score += 0.05;
            }
            if inputs.neighbor_capable {
                score += 0.10;
            }
            score
        }
    };

    let location: f64 = match &obs.geo {
        None => 0.0,
        Some(geo) if geo.is_mock || geo.age_ms.map(|a| a > 120_000).unwrap_or(false) => 0.0,
        Some(geo) => {
            let acc = geo.accuracy_or_default() as f64;
            if acc <= 15.0 {
                1.0
            } else if acc <= 200.0 {
                1.0 - 0.8 * ((acc - 15.0) / 185.0)
            } else if acc <= 500.0 {
                0.2 * (1.0 - (acc - 200.0) / 300.0)
            } else {
                0.0
            }
        }
    };

    let external = if !inputs.external_configured {
        0.5
    } else if inputs.external_lookup_ok {
        if inputs.external_coverage_ok {
            1.0
        } else {
            0.6
        }
    } else {
        0.2
    };

    let continuity = match inputs.previous_gap_ms {
        None => 0.5,
        Some(gap) if gap <= 15_000 => 1.0,
        Some(gap) => (1.0 - (gap as f64 - 15_000.0) / 30_000.0).clamp(0.0, 1.0),
    };

    let parts = ConfidenceParts {
        time,
        fields: fields.clamp(0.0, 1.0),
        location,
        external,
        continuity,
    };
    (parts.total(), parts)
}

/// True when fields required for a trustworthy verdict are present.
pub fn has_critical_missing_fields(obs: &Observation) -> bool {
    let Some(serving) = obs.serving() else {
        return true;
    };
    if serving.key.ci == 0 || !serving.key.plmn.is_complete() {
        return true;
    }
    if serving.key.rat == Rat::Unknown {
        return true;
    }
    if serving.signal.best_dbm().is_none() {
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CellKey, CellSample, NetworkInfo, Plmn, Signal, SimInfo};

    fn observation(acc: Option<f32>, mock: bool) -> Observation {
        Observation {
            ts_utc_ms: 1_000_000,
            elapsed_ms: 0,
            geo: acc.map(|a| crate::model::GeoPoint {
                lat: 55.75,
                lon: 37.62,
                accuracy_m: Some(a),
                altitude_m: None,
                speed_mps: None,
                bearing: None,
                provider: "gps".into(),
                is_mock: mock,
                age_ms: Some(1000),
                ts_ms: 999_000,
            }),
            sim: SimInfo::default(),
            network: NetworkInfo::default(),
            cells: vec![CellSample {
                key: CellKey {
                    plmn: Plmn::new("250", "01"),
                    rat: Rat::Lte,
                    area: Some(1),
                    ci: 42,
                },
                pci: Some(100),
                arfcn: Some(1850),
                band: Some(3),
                signal: Signal {
                    rsrp: Some(-90),
                    rsrq: Some(-10),
                    rssi: None,
                    sinr: Some(10.0),
                    ta: None,
                    level: None,
                },
                registered: true,
                ts_utc_ms: 1_000_000,
                elapsed_ms: 0,
            }],
            neighbor_reporting: Some(true),
            errors: vec![],
        }
    }

    #[test]
    fn location_score_follows_spec() {
        let cfg = CaiConfig::default();
        let base = |acc: Option<f32>, mock: bool| {
            let obs = observation(acc, mock);
            let inputs = ConfidenceInputs {
                obs: &obs,
                cfg: &cfg,
                window_samples: 8,
                window_duration_ms: 20_000,
                previous_gap_ms: Some(5_000),
                neighbor_capable: true,
                external_configured: false,
                external_lookup_ok: false,
                external_coverage_ok: false,
            };
            compute(&inputs).1
        };
        assert_eq!(base(Some(10.0), false).location, 1.0);
        assert_eq!(base(Some(15.0), false).location, 1.0);
        assert!((base(Some(200.0), false).location - 0.2).abs() < 1e-6);
        assert_eq!(base(None, false).location, 0.0);
        assert_eq!(base(Some(10.0), true).location, 0.0);
        // External source disabled -> 0.5 by design.
        assert_eq!(base(Some(10.0), false).external, 0.5);
        assert_eq!(base(Some(10.0), false).time, 1.0);
    }
}

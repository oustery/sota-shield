use crate::model::{
    CellKey, CellSample, DataState, GeoPoint, NetworkInfo, Observation, Plmn, Rat, ServiceState,
    Signal, SimInfo,
};
use serde::{Deserialize, Serialize};

/// JSON contract emitted by the Android `PlatformBridge` (and by the desktop mock).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RawSnapshot {
    pub ts_ms: i64,
    pub elapsed_ms: u64,
    pub cells: Vec<RawCell>,
    pub location: Option<RawLocation>,
    pub sim: RawSim,
    pub network: RawNetwork,
    pub permission: RawPermission,
    pub neighbor_reporting: Option<bool>,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RawCell {
    pub rat: String,
    pub registered: bool,
    pub mcc: Option<String>,
    pub mnc: Option<String>,
    pub tac: Option<i64>,
    pub ci: Option<i64>,
    pub pci: Option<i64>,
    pub arfcn: Option<i64>,
    pub band: Option<i64>,
    pub rsrp: Option<i64>,
    pub rsrq: Option<i64>,
    pub rssi: Option<i64>,
    pub sinr: Option<f64>,
    pub ta: Option<i64>,
    pub level: Option<i64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RawLocation {
    pub lat: f64,
    pub lon: f64,
    pub accuracy: Option<f32>,
    pub altitude: Option<f32>,
    pub speed: Option<f32>,
    pub bearing: Option<f32>,
    pub provider: String,
    pub mock: bool,
    pub age_ms: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RawSim {
    pub mcc: Option<String>,
    pub mnc: Option<String>,
    pub roaming: Option<bool>,
    pub operator_name: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RawNetwork {
    pub rat: String,
    pub service_state: String,
    pub data_state: String,
    pub display_5g: Option<bool>,
    pub operator_numeric: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RawPermission {
    pub phone: bool,
    pub location: bool,
    pub notifications: bool,
}

fn to_u32(value: Option<i64>) -> Option<u32> {
    value.and_then(|v| u32::try_from(v).ok())
}

fn round_sinr(value: Option<f64>) -> Option<f32> {
    value.filter(|v| v.is_finite()).map(|v| v as f32)
}

impl RawSnapshot {
    /// Normalise device data into the domain model. Missing or impossible fields stay missing.
    pub fn into_observation(self, now_ms: i64) -> Observation {
        let ts_ms = if self.ts_ms > 0 { self.ts_ms } else { now_ms };
        let operator_plmn = self
            .network
            .operator_numeric
            .as_deref()
            .and_then(Plmn::from_numeric);
        let sim_plmn = match (&self.sim.mcc, &self.sim.mnc) {
            (Some(mcc), Some(mnc)) if !mcc.is_empty() && !mnc.is_empty() => {
                Some(Plmn::new(mcc, mnc))
            }
            _ => None,
        };

        let cells = self
            .cells
            .into_iter()
            .map(|raw| {
                let rat = Rat::parse(&raw.rat);
                let mut plmn = Plmn::new(raw.mcc.unwrap_or_default(), raw.mnc.unwrap_or_default());
                if plmn.is_empty()
                    && let Some(fallback) = if raw.registered {
                        operator_plmn.as_ref()
                    } else {
                        None
                    }
                {
                    plmn = fallback.clone();
                }
                CellSample {
                    key: CellKey {
                        plmn,
                        rat,
                        area: to_u32(raw.tac),
                        ci: raw.ci.and_then(|v| u64::try_from(v).ok()).unwrap_or(0),
                    },
                    pci: to_u32(raw.pci),
                    arfcn: to_u32(raw.arfcn),
                    band: to_u32(raw.band),
                    signal: Signal {
                        rsrp: raw.rsrp.and_then(|v| i32::try_from(v).ok()),
                        rsrq: raw.rsrq.and_then(|v| i32::try_from(v).ok()),
                        rssi: raw.rssi.and_then(|v| i32::try_from(v).ok()),
                        sinr: round_sinr(raw.sinr),
                        ta: to_u32(raw.ta),
                        level: raw.level.and_then(|v| i32::try_from(v).ok()),
                    },
                    registered: raw.registered,
                    ts_utc_ms: ts_ms,
                    elapsed_ms: self.elapsed_ms,
                }
            })
            .collect();

        let geo = self.location.and_then(|loc| {
            let point = GeoPoint {
                lat: loc.lat,
                lon: loc.lon,
                accuracy_m: loc.accuracy.filter(|v| v.is_finite() && *v >= 0.0),
                altitude_m: loc.altitude.filter(|v| v.is_finite()),
                speed_mps: loc.speed.filter(|v| v.is_finite() && *v >= 0.0),
                bearing: loc.bearing.filter(|v| v.is_finite()),
                provider: loc.provider,
                is_mock: loc.mock,
                age_ms: loc.age_ms,
                ts_ms: ts_ms - loc.age_ms.map(|v| v as i64).unwrap_or(0),
            };
            point.is_valid().then_some(point)
        });

        Observation {
            ts_utc_ms: ts_ms,
            elapsed_ms: self.elapsed_ms,
            geo,
            sim: SimInfo {
                mcc: self
                    .sim
                    .mcc
                    .or_else(|| sim_plmn.as_ref().map(|p| p.mcc.clone())),
                mnc: self
                    .sim
                    .mnc
                    .or_else(|| sim_plmn.as_ref().map(|p| p.mnc.clone())),
                roaming: self.sim.roaming,
                operator_name: self.sim.operator_name,
            },
            network: NetworkInfo {
                rat: Rat::parse(&self.network.rat),
                service_state: ServiceState::parse(&self.network.service_state),
                data_state: DataState::parse(&self.network.data_state),
                display_5g: self.network.display_5g,
            },
            cells,
            neighbor_reporting: self.neighbor_reporting,
            errors: self.errors,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_android_contract() {
        let json = r#"{
            "tsMs": 1700000000000,
            "elapsedMs": 123456,
            "cells": [
                {"rat":"LTE","registered":true,"mcc":"250","mnc":"01","tac":12345,"ci":123456789,
                 "pci":100,"arfcn":1850,"band":3,"rsrp":-81,"rsrq":-9,"sinr":12.5,"ta":12,"level":3},
                {"rat":"NR","registered":false,"mcc":"250","mnc":"01","tac":12345,"ci":68719476735,
                 "pci":321,"arfcn":627264,"band":78,"rsrp":-95,"rsrq":-11,"sinr":3.0}
            ],
            "location": {"lat":55.75,"lon":37.62,"accuracy":12.0,"provider":"gps","mock":false,"ageMs":1000},
            "sim": {"mcc":"250","mnc":"01","roaming":false,"operatorName":"MegaFon"},
            "network": {"rat":"LTE","serviceState":"in_service","dataState":"connected","display5g":false,"operatorNumeric":"25001"},
            "permission": {"phone":true,"location":true,"notifications":false},
            "neighborReporting": true,
            "errors": []
        }"#;
        let raw: RawSnapshot = serde_json::from_str(json).unwrap();
        let obs = raw.into_observation(0);
        assert_eq!(obs.ts_utc_ms, 1_700_000_000_000);
        assert_eq!(obs.cells.len(), 2);
        let serving = obs.serving().unwrap();
        assert_eq!(
            serving.key,
            CellKey {
                plmn: Plmn::new("250", "01"),
                rat: Rat::Lte,
                area: Some(12345),
                ci: 123456789,
            }
        );
        assert_eq!(serving.signal.rsrp, Some(-81));
        assert_eq!(obs.neighbors().len(), 1);
        assert_eq!(obs.geo.as_ref().unwrap().provider, "gps");
        assert_eq!(obs.network.service_state, ServiceState::InService);
        assert_eq!(obs.network.data_state, DataState::Connected);
    }

    #[test]
    fn drops_invalid_geolocation_and_keeps_missing_fields_missing() {
        let json = r#"{
            "tsMs": 0,
            "cells": [{"rat":"LTE","registered":true,"mcc":"250","mnc":"01"}],
            "location": {"lat": 0.0, "lon": 0.0},
            "sim": {},
            "network": {},
            "permission": {}
        }"#;
        let raw: RawSnapshot = serde_json::from_str(json).unwrap();
        let obs = raw.into_observation(42);
        assert_eq!(obs.ts_utc_ms, 42);
        assert!(obs.geo.is_none());
        let serving = obs.serving().unwrap();
        assert_eq!(serving.key.ci, 0);
        assert_eq!(serving.signal.rsrp, None);
        assert!(serving.key.plmn.is_plausible());
    }
}

use crate::traits::{PermissionState, Platform, PlatformError, PlatformResult};
use sota_core::i18n::Lang;
use sota_core::model::{
    CellKey, CellSample, DataState, GeoPoint, NetworkInfo, Observation, Plmn, Rat, ServiceState,
    Signal, SimInfo,
};
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};

pub struct MockPlatform {
    anomaly: AtomicBool,
    permissions_granted: AtomicBool,
    locale: Mutex<Lang>,
    secrets: Mutex<HashMap<String, String>>,
    notifications: Mutex<Vec<(String, String, u32)>>,
    shared: Mutex<Vec<String>>,
    base_ts: AtomicI64,
}

impl Default for MockPlatform {
    fn default() -> Self {
        Self::new()
    }
}

impl MockPlatform {
    pub fn new() -> Self {
        Self {
            anomaly: AtomicBool::new(false),
            permissions_granted: AtomicBool::new(true),
            locale: Mutex::new(Lang::Ru),
            secrets: Mutex::new(HashMap::new()),
            notifications: Mutex::new(Vec::new()),
            shared: Mutex::new(Vec::new()),
            base_ts: AtomicI64::new(sota_core::model::Observation::default().ts_utc_ms),
        }
    }

    pub fn set_anomaly(&self, enabled: bool) {
        self.anomaly.store(enabled, Ordering::Relaxed);
    }

    pub fn set_permissions(&self, granted: bool) {
        self.permissions_granted.store(granted, Ordering::Relaxed);
    }

    pub fn set_locale(&self, lang: Lang) {
        *self.locale.lock().unwrap() = lang;
    }

    pub fn notifications(&self) -> Vec<(String, String, u32)> {
        self.notifications.lock().unwrap().clone()
    }

    pub fn shared_texts(&self) -> Vec<String> {
        self.shared.lock().unwrap().clone()
    }

    #[allow(clippy::too_many_arguments)]
    fn cell(
        plmn: Plmn,
        rat: Rat,
        area: u32,
        ci: u64,
        pci: Option<u32>,
        arfcn: Option<u32>,
        rsrp: i32,
        rsrq: i32,
        sinr: f32,
        registered: bool,
        ts: i64,
        elapsed: u64,
    ) -> CellSample {
        CellSample {
            key: CellKey {
                plmn,
                rat,
                area: Some(area),
                ci,
            },
            pci,
            arfcn,
            band: Some(3),
            signal: Signal {
                rsrp: Some(rsrp),
                rsrq: Some(rsrq),
                rssi: None,
                sinr: Some(sinr),
                ta: None,
                level: None,
            },
            registered,
            ts_utc_ms: ts,
            elapsed_ms: elapsed,
        }
    }

    pub fn sample(&self) -> Observation {
        let ts = chrono::Utc::now().timestamp_millis();
        let elapsed = (ts - self.base_ts.load(Ordering::Relaxed)).max(0) as u64;
        let phase = (ts / 5_000) as f64 / 120.0;
        let lat = 55.7500 + phase.sin() * 0.0004;
        let lon = 37.6200 + phase.cos() * 0.0004;
        let home = Plmn::new("250", "01");
        let anomaly = self.anomaly.load(Ordering::Relaxed);

        let mut cells = Vec::new();
        if anomaly {
            let rogue = Plmn::new("001", "01");
            cells.push(Self::cell(
                rogue.clone(),
                Rat::Lte,
                1101,
                9999,
                Some(250),
                Some(1850),
                -61,
                -2,
                28.0,
                true,
                ts,
                elapsed,
            ));
            cells.push(Self::cell(
                home.clone(),
                Rat::Lte,
                1101,
                1001,
                Some(100),
                Some(1850),
                -105,
                -22,
                -3.0,
                false,
                ts,
                elapsed,
            ));
            cells.push(Self::cell(
                rogue,
                Rat::Lte,
                1102,
                9998,
                Some(250),
                Some(1950),
                -74,
                -6,
                18.0,
                false,
                ts,
                elapsed,
            ));
        } else {
            cells.push(Self::cell(
                home.clone(),
                Rat::Lte,
                1101,
                1001,
                Some(100),
                Some(1850),
                -82,
                -10,
                12.0,
                true,
                ts,
                elapsed,
            ));
            cells.push(Self::cell(
                home.clone(),
                Rat::Lte,
                1101,
                1002,
                Some(101),
                Some(1850),
                -96,
                -14,
                8.0,
                false,
                ts,
                elapsed,
            ));
            cells.push(Self::cell(
                home.clone(),
                Rat::Lte,
                1101,
                1003,
                Some(102),
                Some(1950),
                -101,
                -16,
                6.0,
                false,
                ts,
                elapsed,
            ));
            cells.push(Self::cell(
                home.clone(),
                Rat::Lte,
                1102,
                1004,
                Some(103),
                Some(1950),
                -104,
                -17,
                5.0,
                false,
                ts,
                elapsed,
            ));
            cells.push(Self::cell(
                home,
                Rat::Gsm,
                1101,
                1005,
                None,
                Some(42),
                -98,
                -9,
                0.0,
                false,
                ts,
                elapsed,
            ));
        }

        Observation {
            ts_utc_ms: ts,
            elapsed_ms: elapsed,
            geo: Some(GeoPoint {
                lat,
                lon,
                accuracy_m: Some(12.0),
                altitude_m: Some(150.0),
                speed_mps: Some(0.5),
                bearing: None,
                provider: "mock".into(),
                is_mock: false,
                age_ms: Some(0),
                ts_ms: ts,
            }),
            sim: SimInfo {
                mcc: Some("250".into()),
                mnc: Some("01".into()),
                roaming: Some(false),
                operator_name: Some("Mock Operator".into()),
            },
            network: NetworkInfo {
                rat: Rat::Lte,
                service_state: ServiceState::InService,
                data_state: DataState::Connected,
                display_5g: Some(false),
            },
            cells,
            neighbor_reporting: Some(true),
            errors: vec![],
        }
    }
}

impl Platform for MockPlatform {
    fn snapshot(&self) -> PlatformResult<Option<Observation>> {
        if !self.permissions_granted.load(Ordering::Relaxed) {
            return Err(PlatformError::Permission("location/cell_info"));
        }
        Ok(Some(self.sample()))
    }

    fn permissions(&self) -> PermissionState {
        let ok = self.permissions_granted.load(Ordering::Relaxed);
        PermissionState::compute(ok, ok, ok, ok)
    }

    fn notify(&self, title: &str, body: &str, id: u32) {
        self.notifications
            .lock()
            .unwrap()
            .push((title.to_string(), body.to_string(), id));
    }

    fn get_secret(&self, key: &str) -> Option<String> {
        self.secrets.lock().unwrap().get(key).cloned()
    }

    fn set_secret(&self, key: &str, value: &str) -> PlatformResult<()> {
        self.secrets
            .lock()
            .unwrap()
            .insert(key.to_string(), value.to_string());
        Ok(())
    }

    fn delete_secret(&self, key: &str) {
        self.secrets.lock().unwrap().remove(key);
    }

    fn share_text(&self, text: &str) -> PlatformResult<()> {
        self.shared.lock().unwrap().push(text.to_string());
        Ok(())
    }

    fn locale(&self) -> Lang {
        *self.locale.lock().unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mock_generates_serving_cell_and_honours_permissions() {
        let platform = MockPlatform::new();
        let obs = platform.snapshot().unwrap().unwrap();
        assert!(obs.serving().is_some());
        assert_eq!(obs.cells.len(), 5);
        platform.set_permissions(false);
        assert!(platform.snapshot().is_err());
        assert!(!platform.permissions().all_granted);
    }
}

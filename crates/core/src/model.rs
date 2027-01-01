use serde::{Deserialize, Serialize};
use std::fmt;

pub const ALGORITHM_VERSION: &str = "cai-1.0";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Rat {
    #[default]
    Unknown,
    Gsm,
    Wcdma,
    Lte,
    Nr,
    Cdma,
}

impl Rat {
    pub fn as_str(self) -> &'static str {
        match self {
            Rat::Unknown => "UNKNOWN",
            Rat::Gsm => "GSM",
            Rat::Wcdma => "WCDMA",
            Rat::Lte => "LTE",
            Rat::Nr => "NR",
            Rat::Cdma => "CDMA",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_uppercase().as_str() {
            "GSM" | "2G" | "GPRS" | "EDGE" => Rat::Gsm,
            "WCDMA" | "UMTS" | "HSPA" | "HSPAP" | "HSDPA" | "HSUPA" | "3G" => Rat::Wcdma,
            "LTE" | "4G" => Rat::Lte,
            "NR" | "5G" | "NRNSA" | "NR_NSA" => Rat::Nr,
            "CDMA" | "CDMA2000" | "EVDO" => Rat::Cdma,
            _ => Rat::Unknown,
        }
    }

    pub fn pci_max(self) -> Option<u32> {
        match self {
            Rat::Gsm => Some(63),
            Rat::Wcdma => Some(511),
            Rat::Lte => Some(503),
            Rat::Nr => Some(1007),
            Rat::Cdma => Some(1023),
            Rat::Unknown => None,
        }
    }

    /// Approximate one-way distance represented by one Timing Advance unit, metres.
    pub fn ta_step_m(self) -> Option<f64> {
        match self {
            Rat::Gsm => Some(553.5),
            Rat::Wcdma => None,
            Rat::Lte => Some(78.12),
            Rat::Nr => Some(39.06),
            Rat::Cdma | Rat::Unknown => None,
        }
    }

    pub fn requires_tac(self) -> bool {
        matches!(self, Rat::Lte | Rat::Nr | Rat::Wcdma)
    }
}

impl fmt::Display for Rat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Plmn {
    #[serde(default)]
    pub mcc: String,
    #[serde(default)]
    pub mnc: String,
}

impl Plmn {
    pub fn new(mcc: impl Into<String>, mnc: impl Into<String>) -> Self {
        Self {
            mcc: mcc.into().trim().to_string(),
            mnc: mnc.into().trim().to_string(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.mcc.is_empty() && self.mnc.is_empty()
    }

    pub fn is_complete(&self) -> bool {
        !self.mcc.is_empty() && !self.mnc.is_empty()
    }

    /// Format and test-network validity. Does not claim to be a full ITU table:
    /// MCC 000/001/999 and MCC outside 200..=799 are treated as invalid/test.
    pub fn is_plausible(&self) -> bool {
        let mcc_ok = self.mcc.len() == 3
            && self.mcc.bytes().all(|b| b.is_ascii_digit())
            && !matches!(self.mcc.as_str(), "000" | "001" | "999")
            && matches!(self.mcc.as_bytes().first(), Some(b'2'..=b'7'));
        let mnc_ok = (2..=3).contains(&self.mnc.len())
            && self.mnc.bytes().all(|b| b.is_ascii_digit())
            && !matches!(self.mnc.as_str(), "00" | "000");
        mcc_ok && mnc_ok
    }

    pub fn from_numeric(value: &str) -> Option<Plmn> {
        let digits: String = value.chars().filter(|c| c.is_ascii_digit()).collect();
        match digits.len() {
            5 => Some(Plmn::new(&digits[..3], &digits[3..])),
            6 => Some(Plmn::new(&digits[..3], &digits[3..])),
            _ => None,
        }
    }

    pub fn display(&self) -> String {
        if self.is_empty() {
            "—".to_string()
        } else if self.mnc.is_empty() {
            self.mcc.clone()
        } else {
            format!("{}-{}", self.mcc, self.mnc)
        }
    }
}

impl fmt::Display for Plmn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.display())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CellKey {
    pub plmn: Plmn,
    pub rat: Rat,
    pub area: Option<u32>,
    pub ci: u64,
}

impl CellKey {
    pub fn display(&self) -> String {
        let ci = if self.rat == Rat::Nr {
            format!("NCI {:X}", self.ci)
        } else {
            format!("CI {}", self.ci)
        };
        match self.area {
            Some(area) => format!("{} {} TAC {} {}", self.plmn, self.rat, area, ci),
            None => format!("{} {} {}", self.plmn, self.rat, ci),
        }
    }

    pub fn area_id(&self) -> Option<u32> {
        self.area
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Signal {
    pub rsrp: Option<i32>,
    pub rsrq: Option<i32>,
    pub rssi: Option<i32>,
    pub sinr: Option<f32>,
    pub ta: Option<u32>,
    pub level: Option<i32>,
}

impl Signal {
    pub fn best_dbm(&self) -> Option<i32> {
        self.rsrp.or(self.rssi)
    }

    pub fn is_strong(&self, rsrp_threshold: i32, rssi_threshold: i32) -> bool {
        match (self.rsrp, self.rssi) {
            (Some(rsrp), _) => rsrp >= rsrp_threshold,
            (None, Some(rssi)) => rssi >= rssi_threshold,
            _ => false,
        }
    }

    pub fn is_very_strong(&self, rsrp_threshold: i32, rssi_threshold: i32) -> bool {
        match (self.rsrp, self.rssi) {
            (Some(rsrp), _) => rsrp >= rsrp_threshold,
            (None, Some(rssi)) => rssi >= rssi_threshold + 15,
            _ => false,
        }
    }

    pub fn has_quality_metric(&self) -> bool {
        self.rsrq.is_some() || self.sinr.is_some()
    }

    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        if let Some(v) = self.rsrp {
            parts.push(format!("RSRP {v} дБм"));
        }
        if let Some(v) = self.rsrq {
            parts.push(format!("RSRQ {v} дБ"));
        }
        if let Some(v) = self.sinr {
            parts.push(format!("SINR {v:.1} дБ"));
        }
        if let Some(v) = self.rssi {
            parts.push(format!("RSSI {v} дБм"));
        }
        if parts.is_empty() {
            "—".to_string()
        } else {
            parts.join(" · ")
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CellSample {
    pub key: CellKey,
    pub pci: Option<u32>,
    pub arfcn: Option<u32>,
    pub band: Option<u32>,
    pub signal: Signal,
    pub registered: bool,
    pub ts_utc_ms: i64,
    pub elapsed_ms: u64,
}

impl CellSample {
    pub fn label(&self) -> String {
        match self.pci {
            Some(pci) => format!("{} · PCI {}", self.key.rat, pci),
            None => self.key.rat.to_string(),
        }
    }

    pub fn is_strong(&self, rsrp_threshold: i32, rssi_threshold: i32) -> bool {
        self.signal.is_strong(rsrp_threshold, rssi_threshold)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GeoPoint {
    pub lat: f64,
    pub lon: f64,
    pub accuracy_m: Option<f32>,
    pub altitude_m: Option<f32>,
    pub speed_mps: Option<f32>,
    pub bearing: Option<f32>,
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub is_mock: bool,
    pub age_ms: Option<u64>,
    #[serde(default)]
    pub ts_ms: i64,
}

impl GeoPoint {
    pub fn is_valid(&self) -> bool {
        self.lat.is_finite()
            && self.lon.is_finite()
            && (-90.0..=90.0).contains(&self.lat)
            && (-180.0..=180.0).contains(&self.lon)
            && !(self.lat == 0.0 && self.lon == 0.0)
    }

    pub fn accuracy_or_default(&self) -> f32 {
        self.accuracy_m
            .filter(|v| v.is_finite() && *v >= 0.0)
            .unwrap_or(500.0)
    }

    pub fn is_fresh(&self, now_ms: i64, max_age_ms: i64) -> bool {
        if self.is_mock {
            return false;
        }
        let age = self
            .age_ms
            .map(|v| v as i64)
            .unwrap_or_else(|| now_ms.saturating_sub(self.ts_ms).max(0));
        age <= max_age_ms
    }

    pub fn distance_m(&self, other: &GeoPoint) -> f64 {
        crate::geo::haversine_m(self.lat, self.lon, other.lat, other.lon)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SimInfo {
    pub mcc: Option<String>,
    pub mnc: Option<String>,
    pub roaming: Option<bool>,
    pub operator_name: Option<String>,
}

impl SimInfo {
    pub fn home_plmn(&self) -> Option<Plmn> {
        match (&self.mcc, &self.mnc) {
            (Some(mcc), Some(mnc)) if !mcc.is_empty() && !mnc.is_empty() => {
                Some(Plmn::new(mcc, mnc))
            }
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceState {
    InService,
    OutOfService,
    Emergency,
    #[default]
    Unknown,
}

impl ServiceState {
    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "in_service" | "inservice" | "normal" => ServiceState::InService,
            "out_of_service" | "outofservice" | "power_off" => ServiceState::OutOfService,
            "emergency" | "emergency_only" => ServiceState::Emergency,
            _ => ServiceState::Unknown,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DataState {
    Connected,
    Disconnected,
    Suspended,
    #[default]
    Unknown,
}

impl DataState {
    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "connected" | "connected_data" => DataState::Connected,
            "disconnected" | "disconnected_data" => DataState::Disconnected,
            "suspended" | "suspended_data" => DataState::Suspended,
            _ => DataState::Unknown,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NetworkInfo {
    pub rat: Rat,
    pub service_state: ServiceState,
    pub data_state: DataState,
    pub display_5g: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Observation {
    pub ts_utc_ms: i64,
    pub elapsed_ms: u64,
    pub geo: Option<GeoPoint>,
    pub sim: SimInfo,
    pub network: NetworkInfo,
    pub cells: Vec<CellSample>,
    pub neighbor_reporting: Option<bool>,
    pub errors: Vec<String>,
}

impl Observation {
    pub fn serving(&self) -> Option<&CellSample> {
        self.cells.iter().find(|c| c.registered).or_else(|| {
            if self.cells.len() == 1 {
                self.cells.first()
            } else {
                None
            }
        })
    }

    pub fn strongest(&self) -> Option<&CellSample> {
        self.cells
            .iter()
            .filter(|c| c.signal.best_dbm().is_some())
            .max_by_key(|c| c.signal.best_dbm().unwrap_or(i32::MIN))
    }

    pub fn neighbors(&self) -> Vec<&CellSample> {
        let serving = self.serving().map(|c| &c.key);
        self.cells
            .iter()
            .filter(|c| !c.registered && Some(&c.key) != serving)
            .collect()
    }

    pub fn strong_cells(&self, rsrp_threshold: i32, rssi_threshold: i32) -> Vec<&CellSample> {
        self.cells
            .iter()
            .filter(|c| c.is_strong(rsrp_threshold, rssi_threshold))
            .collect()
    }

    pub fn serving_strong(&self, rsrp_threshold: i32, rssi_threshold: i32) -> bool {
        self.serving()
            .map(|c| c.is_strong(rsrp_threshold, rssi_threshold))
            .unwrap_or(false)
    }
}

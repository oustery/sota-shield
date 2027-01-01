use crate::client::{CacheEntry, ExternalClient, NetError, Result, now_ms};
use serde::{Deserialize, Serialize};
use sota_core::features::KnownCell;
use sota_core::model::{CellKey, Rat};

pub const OPENCELLID_LICENSE: &str = "CC BY-SA 4.0";
pub const OPENCELLID_ATTRIBUTION: &str =
    "OpenCelliD (CC BY-SA 4.0) — https://docs.opencellid.org/docs/attribution";
const MAX_CREDITS_PER_DAY: u32 = 900;
const POSITIVE_TTL_MS: i64 = 14 * 86_400_000;
const NEGATIVE_TTL_MS: i64 = 86_400_000;
const MIN_INTERVAL_MS: i64 = 1_100;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CellGeo {
    pub key: CellKey,
    pub lat: f64,
    pub lon: f64,
    pub range_m: Option<u32>,
    pub source: String,
    pub fetched_at_ms: i64,
    pub license: String,
    pub attribution: String,
    pub stale: bool,
}

impl CellGeo {
    pub fn known_cell(&self) -> KnownCell {
        KnownCell {
            key: self.key.clone(),
            lat: self.lat,
            lon: self.lon,
            accuracy_m: self.range_m.map(|r| r as f32),
        }
    }
}

#[derive(Deserialize)]
struct OpenCellIdResponse {
    lat: f64,
    lon: f64,
    #[serde(default)]
    range: Option<u32>,
}

fn cache_key(key: &CellKey) -> String {
    format!(
        "opencellid:{}:{}:{}:{}:{}",
        key.plmn.mcc,
        key.plmn.mnc,
        key.rat.as_str(),
        key.area.unwrap_or(0),
        key.ci
    )
}

fn query_params(key: &CellKey, api_key: &str) -> Option<Vec<(&'static str, String)>> {
    if !key.plmn.is_complete() || key.ci == 0 {
        return None;
    }
    let (lac, cellid) = match key.rat {
        Rat::Nr => (key.area.unwrap_or(0), key.ci),
        _ => (key.area.unwrap_or(0), key.ci),
    };
    Some(vec![
        ("key", api_key.to_string()),
        ("mcc", key.plmn.mcc.clone()),
        ("mnc", key.plmn.mnc.clone()),
        ("lac", lac.to_string()),
        ("cellid", cellid.to_string()),
        ("format", "json".to_string()),
    ])
}

impl ExternalClient {
    pub async fn opencellid_lookup(&self, key: &CellKey, api_key: &str) -> Result<Option<CellGeo>> {
        if api_key.trim().is_empty() {
            return Err(NetError::Disabled);
        }
        let ck = cache_key(key);
        if let Some(entry) = self.cache_get::<CellGeo>(&ck)? {
            let stale = entry.is_stale();
            return Ok(entry.value.map(|mut c| {
                c.stale = stale;
                c
            }));
        }
        self.throttle("opencellid", MIN_INTERVAL_MS).await?;
        self.consume_credit("opencellid", MAX_CREDITS_PER_DAY)?;
        let params = query_params(key, api_key).ok_or(NetError::InvalidResponse)?;
        let response = self
            .http()
            .get("https://opencellid.org/cell/get")
            .query(&params)
            .send()
            .await?
            .error_for_status()?;
        let text = response.text().await?;
        let now = now_ms();
        let value: Option<CellGeo> = if text.trim().is_empty() || text.trim() == "{}" {
            None
        } else if let Ok(parsed) = serde_json::from_str::<OpenCellIdResponse>(&text) {
            if parsed.lat.is_finite() && parsed.lon.is_finite() {
                Some(CellGeo {
                    key: key.clone(),
                    lat: parsed.lat,
                    lon: parsed.lon,
                    range_m: parsed.range,
                    source: "opencellid".into(),
                    fetched_at_ms: now,
                    license: OPENCELLID_LICENSE.into(),
                    attribution: OPENCELLID_ATTRIBUTION.into(),
                    stale: false,
                })
            } else {
                None
            }
        } else {
            return Err(NetError::InvalidResponse);
        };
        let ttl = if value.is_some() {
            POSITIVE_TTL_MS
        } else {
            NEGATIVE_TTL_MS
        };
        let entry = CacheEntry {
            value: value.clone(),
            fetched_at_ms: now,
            expires_at_ms: now + ttl,
        };
        self.cache_set(&ck, &entry)?;
        let mut index: std::collections::HashMap<String, CacheEntry<CellGeo>> =
            self.db().kv_get("net:opencellid:all")?.unwrap_or_default();
        index.insert(ck, entry);
        self.db().kv_set("net:opencellid:all", &index)?;
        Ok(value)
    }

    pub fn cached_cell_geos(&self) -> Result<Vec<CellGeo>> {
        let index: std::collections::HashMap<String, CacheEntry<CellGeo>> =
            self.db().kv_get("net:opencellid:all")?.unwrap_or_default();
        let mut out = Vec::new();
        for entry in index.values() {
            if let Some(c) = &entry.value {
                let mut c = c.clone();
                c.stale = entry.is_stale();
                out.push(c);
            }
        }
        Ok(out)
    }
}

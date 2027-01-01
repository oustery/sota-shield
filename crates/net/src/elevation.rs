use crate::client::{CacheEntry, ExternalClient, NetError, Result, now_ms};
use serde::{Deserialize, Serialize};

const TTL_MS: i64 = 30 * 86_400_000;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Elevation {
    pub elevation_m: f64,
    pub fetched_at_ms: i64,
}

#[derive(Deserialize)]
struct OpenMeteoResponse {
    #[serde(default)]
    elevation: Vec<f64>,
}

impl ExternalClient {
    pub async fn elevation(&self, lat: f64, lon: f64) -> Result<Option<Elevation>> {
        if !lat.is_finite() || !lon.is_finite() {
            return Err(NetError::InvalidResponse);
        }
        let ck = format!("elevation:{:.4}:{:.4}", lat, lon);
        if let Some(entry) = self.cache_get::<Elevation>(&ck)? {
            return Ok(entry.value);
        }
        self.throttle("open-meteo", 1_000).await?;
        let response = self
            .http()
            .get("https://api.open-meteo.com/v1/elevation")
            .query(&[
                ("latitude", &format!("{lat:.4}")),
                ("longitude", &format!("{lon:.4}")),
            ])
            .send()
            .await?
            .error_for_status()?;
        let parsed: OpenMeteoResponse = response.json().await?;
        let now = now_ms();
        let value = parsed.elevation.first().copied().and_then(|e| {
            e.is_finite().then_some(Elevation {
                elevation_m: e,
                fetched_at_ms: now,
            })
        });
        self.cache_set(
            &ck,
            &CacheEntry {
                value: value.clone(),
                fetched_at_ms: now,
                expires_at_ms: now + TTL_MS,
            },
        )?;
        Ok(value)
    }
}

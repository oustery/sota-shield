use crate::client::{CacheEntry, ExternalClient, NetError, Result, now_ms};
use serde::{Deserialize, Serialize};

const TTL_MS: i64 = 30 * 86_400_000;
const MIN_INTERVAL_MS: i64 = 1_100;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Place {
    pub display_name: String,
    pub lat: f64,
    pub lon: f64,
    pub fetched_at_ms: i64,
}

#[derive(Deserialize)]
struct NominatimResponse {
    #[serde(rename = "display_name", default)]
    display_name: String,
    #[serde(default)]
    lat: String,
    #[serde(default)]
    lon: String,
}

impl ExternalClient {
    pub async fn reverse_geocode(&self, lat: f64, lon: f64) -> Result<Option<Place>> {
        if !lat.is_finite() || !lon.is_finite() {
            return Err(NetError::InvalidResponse);
        }
        let ck = format!("nominatim:{:.4}:{:.4}", lat, lon);
        if let Some(entry) = self.cache_get::<Place>(&ck)? {
            return Ok(entry.value);
        }
        self.throttle("nominatim", MIN_INTERVAL_MS).await?;
        let response = self
            .http()
            .get("https://nominatim.openstreetmap.org/reverse")
            .query(&[
                ("format", "jsonv2"),
                ("lat", &format!("{lat:.6}")),
                ("lon", &format!("{lon:.6}")),
                ("zoom", "14"),
                ("addressdetails", "0"),
            ])
            .header("Accept-Language", "ru,en;q=0.8")
            .send()
            .await?
            .error_for_status()?;
        let parsed: NominatimResponse = response.json().await?;
        let now = now_ms();
        let value = if parsed.display_name.is_empty() {
            None
        } else {
            Some(Place {
                display_name: parsed.display_name,
                lat: parsed.lat.parse().unwrap_or(lat),
                lon: parsed.lon.parse().unwrap_or(lon),
                fetched_at_ms: now,
            })
        };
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

use serde::{Serialize, de::DeserializeOwned};
use sota_data::Database;
use std::sync::Arc;
use std::time::Duration;
use thiserror::Error;
use tokio::sync::Mutex;

pub const USER_AGENT: &str = "SotaShield/0.1.0 (+https://github.com/oustery/sota-shield)";

#[derive(Debug, Error)]
pub enum NetError {
    #[error("offline mode")]
    Offline,
    #[error("disabled")]
    Disabled,
    #[error("rate limit or daily quota reached")]
    RateLimited,
    #[error("http: {0}")]
    Http(#[from] reqwest::Error),
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("database: {0}")]
    Db(#[from] sota_data::DataError),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid response")]
    InvalidResponse,
}

pub type Result<T> = std::result::Result<T, NetError>;

#[derive(Clone, Debug, Serialize, serde::Deserialize)]
pub struct CacheEntry<T> {
    pub value: Option<T>,
    pub fetched_at_ms: i64,
    pub expires_at_ms: i64,
}

impl<T> CacheEntry<T> {
    pub fn is_stale(&self) -> bool {
        crate::client::now_ms() > self.expires_at_ms
    }
}

pub struct ExternalClient {
    http: reqwest::Client,
    db: Arc<Database>,
    last_request: Mutex<std::collections::HashMap<&'static str, i64>>,
    offline: std::sync::atomic::AtomicBool,
}

#[derive(Clone, Debug, Serialize, serde::Deserialize, Default)]
pub struct UsageDay {
    pub day: String,
    pub counts: std::collections::HashMap<String, u32>,
}

impl ExternalClient {
    pub fn new(db: Arc<Database>) -> Result<Self> {
        let http = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(Duration::from_secs(8))
            .build()?;
        Ok(Self {
            http,
            db,
            last_request: Mutex::new(std::collections::HashMap::new()),
            offline: std::sync::atomic::AtomicBool::new(false),
        })
    }

    pub fn http(&self) -> &reqwest::Client {
        &self.http
    }

    pub fn db(&self) -> &Database {
        &self.db
    }

    pub fn set_offline(&self, offline: bool) {
        self.offline
            .store(offline, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn is_offline(&self) -> bool {
        self.offline.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub async fn throttle(&self, source: &'static str, min_interval_ms: i64) -> Result<()> {
        if self.is_offline() {
            return Err(NetError::Offline);
        }
        let mut map = self.last_request.lock().await;
        let now = now_ms();
        if let Some(last) = map.get(source)
            && now - *last < min_interval_ms
        {
            return Err(NetError::RateLimited);
        }
        map.insert(source, now);
        Ok(())
    }

    pub fn cache_get<T: DeserializeOwned>(&self, key: &str) -> Result<Option<CacheEntry<T>>> {
        Ok(self.db.kv_get::<CacheEntry<T>>(&format!("net:{key}"))?)
    }

    pub fn cache_set<T: Serialize>(&self, key: &str, entry: &CacheEntry<T>) -> Result<()> {
        Ok(self.db.kv_set(&format!("net:{key}"), entry)?)
    }

    pub fn usage_today(&self) -> Result<UsageDay> {
        let day = chrono::Utc::now().format("%Y-%m-%d").to_string();
        let mut usage: UsageDay = self
            .db
            .kv_get("net:usage:today")?
            .unwrap_or_else(|| UsageDay {
                day: day.clone(),
                counts: Default::default(),
            });
        if usage.day != day {
            usage = UsageDay {
                day,
                counts: Default::default(),
            };
            self.db.kv_set("net:usage:today", &usage)?;
        }
        Ok(usage)
    }

    pub fn credits_used(&self, source: &str) -> Result<u32> {
        Ok(self.usage_today()?.counts.get(source).copied().unwrap_or(0))
    }

    pub fn consume_credit(&self, source: &str, max_per_day: u32) -> Result<()> {
        let mut usage = self.usage_today()?;
        let current = usage.counts.get(source).copied().unwrap_or(0);
        if current >= max_per_day {
            return Err(NetError::RateLimited);
        }
        usage.counts.insert(source.to_string(), current + 1);
        self.db.kv_set("net:usage:today", &usage)?;
        Ok(())
    }
}

pub fn now_ms() -> i64 {
    sota_data::db::now_ms()
}

impl ExternalClient {
    pub fn tile_http() -> Result<reqwest::Client> {
        Ok(reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(Duration::from_secs(8))
            .build()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[tokio::test]
    async fn offline_blocks_throttle_and_cache_roundtrips() {
        let db = Arc::new(Database::open_in_memory().unwrap());
        let client = ExternalClient::new(db).unwrap();
        client.set_offline(true);
        assert!(matches!(
            client.throttle("opencellid", 1000).await,
            Err(NetError::Offline)
        ));
        client.set_offline(false);
        assert!(client.throttle("opencellid", 1000).await.is_ok());
        assert!(matches!(
            client.throttle("opencellid", 1000).await,
            Err(NetError::RateLimited)
        ));
        let entry = CacheEntry {
            value: Some("cached".to_string()),
            fetched_at_ms: now_ms(),
            expires_at_ms: now_ms() + 60_000,
        };
        client.cache_set("unit", &entry).unwrap();
        let loaded: Option<CacheEntry<String>> = client.cache_get("unit").unwrap();
        assert_eq!(loaded.unwrap().value.as_deref(), Some("cached"));
        assert!(client.consume_credit("opencellid", 1).is_ok());
        assert!(matches!(
            client.consume_credit("opencellid", 1),
            Err(NetError::RateLimited)
        ));
    }
}

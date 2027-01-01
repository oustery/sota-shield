use crate::client::ExternalClient;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, Serialize)]
pub struct SourceStatus {
    pub source: &'static str,
    pub enabled: bool,
    pub last_request_ms: Option<i64>,
    pub credits_today: u32,
    pub last_error: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct SourcesSnapshot {
    pub offline: bool,
    pub sources: BTreeMap<&'static str, SourceStatus>,
}

impl ExternalClient {
    pub fn status_snapshot(&self, keys_configured: bool) -> SourcesSnapshot {
        let credits = self.credits_used("opencellid").unwrap_or(0);
        let mut sources = BTreeMap::new();
        sources.insert(
            "opencellid",
            SourceStatus {
                source: "opencellid",
                enabled: keys_configured && !self.is_offline(),
                last_request_ms: None,
                credits_today: credits,
                last_error: if !keys_configured {
                    Some("not_configured".into())
                } else {
                    None
                },
            },
        );
        sources.insert(
            "nominatim",
            SourceStatus {
                source: "nominatim",
                enabled: !self.is_offline(),
                last_request_ms: None,
                credits_today: 0,
                last_error: None,
            },
        );
        sources.insert(
            "open-meteo",
            SourceStatus {
                source: "open-meteo",
                enabled: !self.is_offline(),
                last_request_ms: None,
                credits_today: 0,
                last_error: None,
            },
        );
        SourcesSnapshot {
            offline: self.is_offline(),
            sources,
        }
    }
}

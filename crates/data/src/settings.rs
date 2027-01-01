use serde::{Deserialize, Serialize};
use sota_core::i18n::Lang;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Settings {
    pub lang: Lang,
    pub monitoring_enabled: bool,
    pub external_sources_enabled: bool,
    pub notify_on_high: bool,
    pub notify_on_critical: bool,
    pub sample_period_ms: u64,
    pub retention_days: u32,
    pub save_baseline: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            lang: Lang::Ru,
            monitoring_enabled: true,
            external_sources_enabled: true,
            notify_on_high: true,
            notify_on_critical: true,
            sample_period_ms: 5_000,
            retention_days: 30,
            save_baseline: true,
        }
    }
}

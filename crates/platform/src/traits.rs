use serde::Serialize;
use sota_core::i18n::Lang;
use sota_core::model::Observation;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum PlatformError {
    #[error("permission denied: {0}")]
    Permission(&'static str),
    #[error("bridge: {0}")]
    Bridge(String),
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("jni: {0}")]
    Jni(String),
}

pub type PlatformResult<T> = std::result::Result<T, PlatformError>;

#[cfg(target_os = "android")]
impl From<jni::errors::Error> for PlatformError {
    fn from(value: jni::errors::Error) -> Self {
        PlatformError::Jni(value.to_string())
    }
}

#[derive(Clone, Debug, Default, Serialize, serde::Deserialize)]
pub struct PermissionState {
    pub location_fine: bool,
    pub location_background: bool,
    pub post_notifications: bool,
    pub foreground_service: bool,
    pub all_granted: bool,
}

impl PermissionState {
    pub fn compute(
        location_fine: bool,
        location_background: bool,
        post_notifications: bool,
        foreground_service: bool,
    ) -> Self {
        let all_granted = location_fine && location_background && foreground_service;
        Self {
            location_fine,
            location_background,
            post_notifications,
            foreground_service,
            all_granted,
        }
    }
}

pub trait Platform: Send + Sync {
    fn snapshot(&self) -> PlatformResult<Option<Observation>>;
    fn permissions(&self) -> PermissionState;
    fn notify(&self, title: &str, body: &str, id: u32);
    fn get_secret(&self, key: &str) -> Option<String>;
    fn set_secret(&self, key: &str, value: &str) -> PlatformResult<()>;
    fn delete_secret(&self, key: &str);
    fn share_text(&self, text: &str) -> PlatformResult<()>;
    fn locale(&self) -> Lang;
    fn data_dir(&self) -> std::path::PathBuf {
        std::env::temp_dir().join("sota-shield")
    }
    fn battery_low(&self) -> bool {
        false
    }
}

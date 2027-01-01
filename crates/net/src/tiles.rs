use crate::client::{ExternalClient, NetError, Result, USER_AGENT};
use std::fs;
use std::path::Path;
use std::time::Duration;

const MAX_CONCURRENT: usize = 4;
const MIN_CACHE_AGE_MS: i64 = 7 * 86_400_000;

pub struct TileClient {
    cache_dir: std::path::PathBuf,
    template: String,
    enabled: bool,
    semaphore: tokio::sync::Semaphore,
}

impl TileClient {
    pub fn new(cache_dir: std::path::PathBuf, template: Option<String>) -> Self {
        Self {
            cache_dir,
            template: template
                .unwrap_or_else(|| "https://tile.openstreetmap.org/{z}/{x}/{y}.png".into()),
            enabled: false,
            semaphore: tokio::sync::Semaphore::new(MAX_CONCURRENT),
        }
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn attribution(&self) -> &'static str {
        "© OpenStreetMap contributors (ODbL)"
    }

    pub async fn fetch(&self, z: u8, x: u32, y: u32) -> Result<Option<Vec<u8>>> {
        if !self.enabled {
            return Ok(None);
        }
        let path = self.cache_dir.join(format!("{z}/{x}/{y}.png"));
        if let Ok(meta) = fs::metadata(&path)
            && let Ok(modified) = meta.modified()
            && let Ok(age) = std::time::SystemTime::now().duration_since(modified)
        {
            if age < Duration::from_millis(MIN_CACHE_AGE_MS as u64) {
                return Ok(fs::read(&path).ok());
            }
        }
        let _permit = self
            .semaphore
            .acquire()
            .await
            .map_err(|_| NetError::InvalidResponse)?;
        let url = self
            .template
            .replace("{z}", &z.to_string())
            .replace("{x}", &x.to_string())
            .replace("{y}", &y.to_string());
        if !url.starts_with("https://") {
            return Err(NetError::InvalidResponse);
        }
        let client = ExternalClient::tile_http()?;
        let bytes = client
            .get(&url)
            .header("Referer", "")
            .header("User-Agent", USER_AGENT)
            .send()
            .await?
            .error_for_status()?
            .bytes()
            .await?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("tmp");
        fs::write(&tmp, &bytes)?;
        fs::rename(&tmp, &path)?;
        Ok(Some(bytes.to_vec()))
    }

    pub fn clear_cache(&self, dir: &Path) -> Result<()> {
        if dir.exists() {
            fs::remove_dir_all(dir)?;
        }
        Ok(())
    }
}

use crate::settings::Settings;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sota_core::baseline::{BaselineStore, cell_id};
use sota_core::cai::{Evaluation, Zone};
use sota_core::episode::FinishedEpisode;
use sota_core::i18n::Lang;
use sota_core::model::{CellKey, Observation};
use std::fs;
use std::path::Path;
use std::sync::Mutex;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum DataError {
    #[error("sqlite: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, DataError>;

#[derive(Clone, Debug, Serialize)]
pub struct HistoryPoint {
    pub ts_utc_ms: i64,
    pub cai: f64,
    pub confidence: f64,
    pub zone: Zone,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CellCacheEntry {
    pub key: CellKey,
    pub first_seen_ms: i64,
    pub last_seen_ms: i64,
    pub seen_count: u32,
    pub label: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Stats {
    pub observations: u64,
    pub episodes: u64,
    pub known_cells: u64,
    pub oldest_observation_ms: Option<i64>,
}

pub struct Database {
    conn: Mutex<Connection>,
}

impl Database {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        Self::from_connection(conn)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::from_connection(Connection::open_in_memory()?)
    }

    fn from_connection(conn: Connection) -> Result<Self> {
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;
             PRAGMA busy_timeout = 5000;",
        )?;
        let db = Self {
            conn: Mutex::new(conn),
        };
        db.migrate()?;
        Ok(db)
    }

    fn migrate(&self) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS meta (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS observations (
                ts_utc_ms INTEGER PRIMARY KEY,
                cai REAL NOT NULL,
                confidence REAL NOT NULL,
                zone TEXT NOT NULL,
                json TEXT NOT NULL
             );
             CREATE INDEX IF NOT EXISTS idx_observations_ts ON observations(ts_utc_ms);
             CREATE TABLE IF NOT EXISTS episodes (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                started_ms INTEGER NOT NULL,
                ended_ms INTEGER NOT NULL,
                json TEXT NOT NULL
             );
             CREATE INDEX IF NOT EXISTS idx_episodes_started ON episodes(started_ms);
             CREATE TABLE IF NOT EXISTS cell_cache (
                cell_id TEXT PRIMARY KEY,
                first_seen_ms INTEGER NOT NULL,
                last_seen_ms INTEGER NOT NULL,
                seen_count INTEGER NOT NULL,
                json TEXT NOT NULL
             );
             CREATE INDEX IF NOT EXISTS idx_cell_cache_seen ON cell_cache(last_seen_ms);
             CREATE TABLE IF NOT EXISTS kv (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL,
                updated_ms INTEGER NOT NULL
             );",
        )?;
        conn.execute(
            "INSERT OR REPLACE INTO meta(key, value) VALUES('schema_version', '1')",
            [],
        )?;
        Ok(())
    }

    pub fn record_evaluation(&self, obs: &Observation, evaluation: &Evaluation) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        let json = serde_json::to_string(obs)?;
        conn.execute(
            "INSERT OR REPLACE INTO observations(ts_utc_ms, cai, confidence, zone, json)
             VALUES(?1, ?2, ?3, ?4, ?5)",
            params![
                obs.ts_utc_ms,
                evaluation.cai,
                evaluation.confidence,
                evaluation.zone.code(),
                json
            ],
        )?;
        Ok(())
    }

    pub fn prune(&self, max_age_days: u32) -> Result<u64> {
        let cutoff = now_ms() - (max_age_days as i64) * 86_400_000;
        let conn = self.conn.lock().unwrap();
        let removed = conn.execute(
            "DELETE FROM observations WHERE ts_utc_ms < ?1",
            params![cutoff],
        )?;
        conn.execute("DELETE FROM episodes WHERE ended_ms < ?1", params![cutoff])?;
        conn.execute(
            "DELETE FROM cell_cache WHERE last_seen_ms < ?1",
            params![cutoff],
        )?;
        Ok(removed as u64)
    }

    pub fn history(&self, hours: u32, limit: usize) -> Result<Vec<HistoryPoint>> {
        let cutoff = now_ms() - (hours as i64) * 3_600_000;
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT ts_utc_ms, cai, confidence, zone FROM observations
             WHERE ts_utc_ms >= ?1 ORDER BY ts_utc_ms ASC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![cutoff, limit as i64], |row| {
            let zone_code: String = row.get(3)?;
            Ok(HistoryPoint {
                ts_utc_ms: row.get(0)?,
                cai: row.get(1)?,
                confidence: row.get(2)?,
                zone: Zone::parse(&zone_code),
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn record_episode(&self, episode: &FinishedEpisode) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        let json = serde_json::to_string(episode)?;
        conn.execute(
            "INSERT INTO episodes(started_ms, ended_ms, json) VALUES(?1, ?2, ?3)",
            params![episode.started_ms, episode.ended_ms, json],
        )?;
        Ok(())
    }

    pub fn episodes(&self, limit: usize) -> Result<Vec<FinishedEpisode>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt =
            conn.prepare("SELECT json FROM episodes ORDER BY started_ms DESC LIMIT ?1")?;
        let rows = stmt.query_map(params![limit as i64], |row| {
            let json: String = row.get(0)?;
            Ok(serde_json::from_str::<FinishedEpisode>(&json).unwrap_or_default())
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn observe_cells(&self, obs: &Observation) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        let ts = obs.ts_utc_ms;
        for cell in &obs.cells {
            let id = cell_id(&cell.key);
            let existing: Option<(i64, u32)> = conn
                .query_row(
                    "SELECT first_seen_ms, seen_count FROM cell_cache WHERE cell_id = ?1",
                    params![id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;
            let (first, count) = existing.unwrap_or((ts, 0));
            let entry = CellCacheEntry {
                key: cell.key.clone(),
                first_seen_ms: first,
                last_seen_ms: ts.max(first),
                seen_count: count.saturating_add(1),
                label: None,
            };
            let json = serde_json::to_string(&entry)?;
            conn.execute(
                "INSERT OR REPLACE INTO cell_cache(cell_id, first_seen_ms, last_seen_ms, seen_count, json)
                 VALUES(?1, ?2, ?3, ?4, ?5)",
                params![id, entry.first_seen_ms, entry.last_seen_ms, entry.seen_count, json],
            )?;
        }
        Ok(())
    }

    pub fn cell_cache(&self) -> Result<Vec<CellCacheEntry>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt =
            conn.prepare("SELECT json FROM cell_cache ORDER BY last_seen_ms DESC LIMIT 5000")?;
        let rows = stmt.query_map([], |row| {
            let json: String = row.get(0)?;
            Ok(serde_json::from_str::<CellCacheEntry>(&json).unwrap_or_default())
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn kv_set<T: Serialize>(&self, key: &str, value: &T) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        let json = serde_json::to_string(value)?;
        conn.execute(
            "INSERT OR REPLACE INTO kv(key, value, updated_ms) VALUES(?1, ?2, ?3)",
            params![key, json, now_ms()],
        )?;
        Ok(())
    }

    pub fn kv_get<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let conn = self.conn.lock().unwrap();
        let raw: Option<String> = conn
            .query_row("SELECT value FROM kv WHERE key = ?1", params![key], |row| {
                row.get(0)
            })
            .optional()?;
        match raw {
            None => Ok(None),
            Some(json) => Ok(Some(serde_json::from_str(&json)?)),
        }
    }

    pub fn save_baseline(&self, baseline: &BaselineStore) -> Result<()> {
        self.kv_set("baseline", baseline)
    }

    pub fn load_baseline(&self) -> Result<BaselineStore> {
        Ok(self
            .kv_get::<BaselineStore>("baseline")?
            .unwrap_or_default())
    }

    pub fn save_settings(&self, settings: &Settings) -> Result<()> {
        self.kv_set("settings", settings)
    }

    pub fn load_settings(&self) -> Result<Settings> {
        Ok(self
            .kv_get::<Settings>("settings")?
            .unwrap_or_else(|| Settings {
                lang: detect_lang(),
                ..Default::default()
            }))
    }

    pub fn clear_history(&self) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute_batch("DELETE FROM observations; DELETE FROM episodes;")?;
        Ok(())
    }

    pub fn reset_baseline(&self) -> Result<()> {
        self.kv_set("baseline", &BaselineStore::default())
    }

    pub fn stats(&self) -> Result<Stats> {
        let conn = self.conn.lock().unwrap();
        let observations: i64 =
            conn.query_row("SELECT COUNT(*) FROM observations", [], |r| r.get(0))?;
        let episodes: i64 = conn.query_row("SELECT COUNT(*) FROM episodes", [], |r| r.get(0))?;
        let known_cells: i64 =
            conn.query_row("SELECT COUNT(*) FROM cell_cache", [], |r| r.get(0))?;
        let oldest: Option<i64> =
            conn.query_row("SELECT MIN(ts_utc_ms) FROM observations", [], |r| r.get(0))?;
        Ok(Stats {
            observations: observations.max(0) as u64,
            episodes: episodes.max(0) as u64,
            known_cells: known_cells.max(0) as u64,
            oldest_observation_ms: oldest,
        })
    }

    pub fn raw_observations(&self, hours: u32, limit: usize) -> Result<Vec<Observation>> {
        let cutoff = now_ms() - (hours as i64) * 3_600_000;
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT json FROM observations WHERE ts_utc_ms >= ?1 ORDER BY ts_utc_ms ASC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![cutoff, limit as i64], |row| {
            let json: String = row.get(0)?;
            Ok(serde_json::from_str::<Observation>(&json).unwrap_or_default())
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }
}

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub fn detect_lang() -> Lang {
    let locale = std::env::var("LANG")
        .or_else(|_| std::env::var("LC_ALL"))
        .unwrap_or_default();
    Lang::from_locale(&locale)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sota_core::config::CaiConfig;
    use sota_core::i18n::Lang;

    #[test]
    fn persists_evaluation_baseline_settings_and_episodes() {
        let db = Database::open_in_memory().unwrap();
        let obs = Observation {
            ts_utc_ms: now_ms(),
            ..Default::default()
        };
        let cfg = CaiConfig::default();
        let mut engine = sota_core::cai::CaiEngine::new(cfg.clone());
        let ev = engine.evaluate(&obs);
        db.record_evaluation(&obs, &ev).unwrap();
        db.record_episode(&FinishedEpisode::default()).unwrap();
        db.save_baseline(&BaselineStore::default()).unwrap();
        let settings = Settings {
            lang: Lang::En,
            ..Default::default()
        };
        db.save_settings(&settings).unwrap();
        assert_eq!(db.history(24, 100).unwrap().len(), 1);
        assert_eq!(db.episodes(10).unwrap().len(), 1);
        assert_eq!(db.load_settings().unwrap().lang, Lang::En);
        assert_eq!(db.stats().unwrap().observations, 1);
    }
}

use crate::db::Database;
use crate::settings::Settings;
use serde::Serialize;
use sota_core::baseline::BaselineStore;
use sota_core::episode::FinishedEpisode;
use sota_core::model::{ALGORITHM_VERSION, Observation};
use std::fmt::Write;

#[derive(Serialize)]
struct ExportEnvelope<'a> {
    app: &'static str,
    algorithm_version: &'static str,
    disclaimer: &'a str,
    exported_at_ms: i64,
    settings: &'a Settings,
    history: &'a [crate::db::HistoryPoint],
    episodes: &'a [FinishedEpisode],
    observations: &'a [Observation],
    baseline: &'a BaselineStore,
}

pub fn export_json(
    db: &Database,
    hours: u32,
    lang: sota_core::i18n::Lang,
) -> Result<String, crate::db::DataError> {
    let settings = db.load_settings()?;
    let history = db.history(hours, 20_000)?;
    let episodes = db.episodes(500)?;
    let observations = db.raw_observations(hours, 5_000)?;
    let baseline = db.load_baseline()?;
    let envelope = ExportEnvelope {
        app: "Sota Shield",
        algorithm_version: ALGORITHM_VERSION,
        disclaimer: sota_core::i18n::disclaimer(lang),
        exported_at_ms: crate::db::now_ms(),
        settings: &settings,
        history: &history,
        episodes: &episodes,
        observations: &observations,
        baseline: &baseline,
    };
    Ok(serde_json::to_string_pretty(&envelope)?)
}

pub fn export_csv(db: &Database, hours: u32) -> Result<String, crate::db::DataError> {
    let history = db.history(hours, 100_000)?;
    let mut out = String::from("ts_utc_ms,cai,confidence,zone\n");
    for point in history {
        let _ = writeln!(
            out,
            "{},{:.2},{:.3},{}",
            point.ts_utc_ms,
            point.cai,
            point.confidence,
            point.zone.code()
        );
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_produces_valid_json_and_csv() {
        let db = Database::open_in_memory().unwrap();
        let json = export_json(&db, 24, sota_core::i18n::Lang::Ru).unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["app"], "Sota Shield");
        let csv = export_csv(&db, 24).unwrap();
        assert!(csv.starts_with("ts_utc_ms,cai,confidence,zone\n"));
    }
}

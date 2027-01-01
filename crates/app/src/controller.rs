use crate::{AppWindow, CellItem, EpisodeItem, ReasonItem};
use slint::{ComponentHandle, ModelRc, VecModel};
use sota_core::cai::{CaiEngine, Evaluation, Zone};
use sota_core::config::CaiConfig;
use sota_core::episode::{EpisodeEvent, FinishedEpisode};
use sota_core::i18n::{self, Lang};
use sota_core::model::{CellSample, Observation, Rat};
use sota_data::{Database, Settings};
use sota_net::ExternalClient;
use sota_platform::Platform;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const MAX_HISTORY: usize = 60;

struct Inner {
    platform: Arc<dyn Platform>,
    db: Arc<Database>,
    net: Arc<ExternalClient>,
    settings: Settings,
    engine: CaiEngine,
    history: VecDeque<f32>,
    last_observation: Option<Observation>,
    last_evaluation: Option<Evaluation>,
    episodes: Vec<EpisodeItem>,
    lang: Lang,
}

pub struct Controller {
    inner: Arc<Mutex<Inner>>,
    monitoring: Arc<AtomicBool>,
}

impl Controller {
    pub fn new(
        platform: Arc<dyn Platform>,
        db: Arc<Database>,
        net: Arc<ExternalClient>,
        settings: Settings,
    ) -> Self {
        let lang = settings.lang;
        let monitoring = Arc::new(AtomicBool::new(settings.monitoring_enabled));
        let inner = Arc::new(Mutex::new(Inner {
            platform,
            db,
            net,
            settings,
            engine: CaiEngine::new(CaiConfig::default()),
            history: VecDeque::new(),
            last_observation: None,
            last_evaluation: None,
            episodes: Vec::new(),
            lang,
        }));
        Self { inner, monitoring }
    }

    pub fn attach(&self, ui: &AppWindow) {
        self.install_callbacks(ui);
        self.push_static_state(ui);
        self.spawn_worker(ui);
    }

    fn install_callbacks(&self, ui: &AppWindow) {
        let base = ui.as_weak();

        let weak = base.clone();
        let monitoring = self.monitoring.clone();
        ui.on_toggle_monitoring(move || {
            let weak = weak.clone();
            let enabled = !monitoring.load(Ordering::Relaxed);
            monitoring.store(enabled, Ordering::Relaxed);
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak.upgrade() {
                    ui.set_monitoring(enabled);
                    ui.set_toast(if enabled {
                        "Мониторинг включён".into()
                    } else {
                        "Мониторинг на паузе".into()
                    });
                }
            });
        });

        let weak = base.clone();
        ui.on_select_tab(move |index| {
            let weak = weak.clone();
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak.upgrade() {
                    ui.set_tab(index);
                }
            });
        });

        let weak = base.clone();
        let inner = self.inner.clone();
        ui.on_set_lang(move |code| {
            let weak = weak.clone();
            let lang = Lang::parse(&code);
            let _ = slint::select_bundled_translation(lang.code());
            {
                let mut guard = inner.lock().unwrap();
                guard.lang = lang;
                guard.settings.lang = lang;
                let _ = guard.db.save_settings(&guard.settings);
            }
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak.upgrade() {
                    ui.set_lang(lang.code().into());
                }
            });
        });

        let weak = base.clone();
        let inner = self.inner.clone();
        let monitoring = self.monitoring.clone();
        ui.on_finish_onboarding(move || {
            let weak = weak.clone();
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak.upgrade() {
                    ui.set_onboarding(false);
                }
            });
            let mut guard = inner.lock().unwrap();
            guard.settings.monitoring_enabled = true;
            monitoring.store(true, Ordering::Relaxed);
            let _ = guard.db.save_settings(&guard.settings);
            let _ = guard.db.kv_set("onboarding_done", &true);
        });

        let inner = self.inner.clone();
        ui.on_toggle_external(move |enabled| {
            let mut guard = inner.lock().unwrap();
            guard.settings.external_sources_enabled = enabled;
            guard.net.set_offline(!enabled);
            let _ = guard.db.save_settings(&guard.settings);
        });

        let inner = self.inner.clone();
        ui.on_toggle_offline(move |offline| {
            let mut guard = inner.lock().unwrap();
            guard.settings.external_sources_enabled = !offline;
            guard.net.set_offline(offline);
            let _ = guard.db.save_settings(&guard.settings);
        });

        let inner = self.inner.clone();
        ui.on_toggle_map_tiles(move |enabled| {
            let mut guard = inner.lock().unwrap();
            guard.settings.external_sources_enabled = enabled;
            guard.net.set_offline(!enabled);
            let _ = guard.db.save_settings(&guard.settings);
        });

        let weak = base.clone();
        let inner = self.inner.clone();
        ui.on_clear_history(move || {
            let weak = weak.clone();
            let mut guard = inner.lock().unwrap();
            let _ = guard.db.clear_history();
            guard.engine.reset_all();
            guard.history.clear();
            guard.episodes.clear();
            drop(guard);
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak.upgrade() {
                    ui.set_history(ModelRc::new(VecModel::from(Vec::<f32>::new())));
                    ui.set_episodes(ModelRc::new(VecModel::from(Vec::<EpisodeItem>::new())));
                    ui.set_toast("Журнал очищен".into());
                }
            });
        });

        let weak = base.clone();
        let inner = self.inner.clone();
        ui.on_reset_baseline(move || {
            let weak = weak.clone();
            let mut guard = inner.lock().unwrap();
            let _ = guard.db.reset_baseline();
            guard.engine.reset_baseline();
            drop(guard);
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak.upgrade() {
                    ui.set_toast("Базис сброшен".into());
                }
            });
        });

        let weak = base.clone();
        let inner = self.inner.clone();
        ui.on_check_cells(move || {
            let weak = weak.clone();
            let guard = inner.lock().unwrap();
            let permissions = guard.platform.permissions();
            let message = if permissions.all_granted {
                match guard.platform.snapshot() {
                    Ok(Some(obs)) => format!("Сот в эфире: {}", obs.cells.len()),
                    Ok(None) => "Телефон не вернул список сот".to_string(),
                    Err(err) => format!("Ошибка доступа: {err}"),
                }
            } else {
                "Нужны разрешения: геолокация и данные сети".to_string()
            };
            drop(guard);
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak.upgrade() {
                    ui.set_toast(message.into());
                }
            });
        });

        let weak = base.clone();
        let inner = self.inner.clone();
        ui.on_select_cell(move |identity| {
            let weak = weak.clone();
            let guard = inner.lock().unwrap();
            let body = guard
                .last_observation
                .as_ref()
                .map(|obs| {
                    obs.cells
                        .iter()
                        .find(|c| cell_identity(c) == identity.as_str())
                        .map(|c| cell_detail(c, guard.lang))
                        .unwrap_or_else(|| "Нет деталей".to_string())
                })
                .unwrap_or_else(|| "Нет деталей".to_string());
            let title = identity.to_string();
            drop(guard);
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak.upgrade() {
                    ui.set_detail_title(title.into());
                    ui.set_detail_body(body.into());
                    ui.set_detail_open(true);
                }
            });
        });

        let weak = base.clone();
        ui.on_close_detail(move || {
            let weak = weak.clone();
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak.upgrade() {
                    ui.set_detail_open(false);
                }
            });
        });

        let weak = base.clone();
        ui.on_acknowledge_episode(move || {
            let weak = weak.clone();
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak.upgrade() {
                    ui.set_episode_active(false);
                    ui.set_episode_banner("".into());
                }
            });
        });

        let weak = base.clone();
        let inner = self.inner.clone();
        ui.on_test_notification(move || {
            let weak = weak.clone();
            let guard = inner.lock().unwrap();
            let title = i18n::notify_title(60, guard.lang);
            let body = i18n::notify_body(62.0, "Проверка уведомлений", guard.lang);
            guard.platform.notify(&title, &body, 1001);
            drop(guard);
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak.upgrade() {
                    ui.set_toast("Уведомление отправлено".into());
                }
            });
        });

        let weak = base.clone();
        let inner = self.inner.clone();
        ui.on_export_data(move || {
            let weak = weak.clone();
            let guard = inner.lock().unwrap();
            let json =
                sota_data::export::export_json(&guard.db, 24 * 30, guard.lang).unwrap_or_default();
            let path = guard
                .platform
                .data_dir()
                .join(format!("sota-export-{}.json", sota_data::db::now_ms()));
            let message = match std::fs::write(&path, json) {
                Ok(()) => format!("Экспорт: {}", path.display()),
                Err(err) => format!("Экспорт не удался: {err}"),
            };
            drop(guard);
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak.upgrade() {
                    ui.set_toast(message.into());
                }
            });
        });

        let weak = base.clone();
        let inner = self.inner.clone();
        ui.on_share_report(move || {
            let weak = weak.clone();
            let guard = inner.lock().unwrap();
            let text = match guard.last_evaluation.clone() {
                Some(ev) => {
                    let reason = ev
                        .top_reasons
                        .first()
                        .map(|e| i18n::feature_reason(e, guard.lang))
                        .unwrap_or_default();
                    format!(
                        "Sota Shield: CAI {:.0}, зона {}, уверенность {:.0}%. {reason} {}",
                        ev.cai,
                        i18n::zone_label(ev.zone, guard.lang),
                        ev.confidence * 100.0,
                        i18n::disclaimer(guard.lang)
                    )
                }
                None => "Sota Shield: данных пока нет".to_string(),
            };
            let _ = guard.platform.share_text(&text);
            drop(guard);
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak.upgrade() {
                    ui.set_toast("Отчёт подготовлен".into());
                }
            });
        });
    }

    fn push_static_state(&self, ui: &AppWindow) {
        let (lang, episodes, external_enabled, onboarding_done) = {
            let mut guard = self.inner.lock().unwrap();
            let lang = guard.lang;
            let episodes = guard
                .db
                .episodes(20)
                .unwrap_or_default()
                .iter()
                .map(|e| episode_item(e, lang))
                .collect::<Vec<EpisodeItem>>();
            guard.episodes = episodes.clone();
            let external_enabled = guard.settings.external_sources_enabled;
            let onboarding_done = guard
                .db
                .kv_get::<bool>("onboarding_done")
                .unwrap_or(None)
                .unwrap_or(false);
            (lang, episodes, external_enabled, onboarding_done)
        };
        ui.set_lang(lang.code().into());
        ui.set_monitoring(self.monitoring.load(Ordering::Relaxed));
        ui.set_disclaimer(i18n::disclaimer(lang).into());
        ui.set_external_enabled(external_enabled);
        ui.set_offline_mode(!external_enabled);
        ui.set_episodes(ModelRc::new(VecModel::from(episodes)));
        ui.set_onboarding(!onboarding_done);
    }

    fn spawn_worker(&self, ui: &AppWindow) {
        let inner = self.inner.clone();
        let monitoring = self.monitoring.clone();
        let weak = ui.as_weak();
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(500));
                if !monitoring.load(Ordering::Relaxed) {
                    continue;
                }
                let (observation, evaluation, episode, lang, notification) = {
                    let mut guard = inner.lock().unwrap();
                    let Ok(Some(obs)) = guard.platform.snapshot() else {
                        continue;
                    };
                    let evaluation = guard.engine.evaluate(&obs);
                    let _ = guard.db.record_evaluation(&obs, &evaluation);
                    let _ = guard.db.observe_cells(&obs);
                    guard.history.push_back((evaluation.cai / 100.0) as f32);
                    while guard.history.len() > MAX_HISTORY {
                        guard.history.pop_front();
                    }
                    let episode = match &evaluation.episode_event {
                        EpisodeEvent::Ended(finished) => {
                            let _ = guard.db.record_episode(finished);
                            Some((**finished).clone())
                        }
                        _ => None,
                    };
                    let notification = if evaluation.should_notify {
                        let reason = evaluation
                            .top_reasons
                            .first()
                            .map(|e| i18n::feature_reason(e, guard.lang))
                            .unwrap_or_default();
                        Some((
                            i18n::notify_title(evaluation.notify_level.unwrap_or(60), guard.lang),
                            i18n::notify_body(evaluation.cai, &reason, guard.lang),
                            evaluation.notify_level.unwrap_or(60),
                        ))
                    } else {
                        None
                    };
                    guard.last_observation = Some(obs.clone());
                    guard.last_evaluation = Some(evaluation.clone());
                    (obs, evaluation, episode, guard.lang, notification)
                };

                let cells = observation
                    .cells
                    .iter()
                    .map(|c| cell_item(c, lang))
                    .collect::<Vec<CellItem>>();
                let reasons = evaluation
                    .top_reasons
                    .iter()
                    .map(|e| reason_item(e, lang))
                    .collect::<Vec<ReasonItem>>();
                let (history, episodes) = {
                    let mut guard = inner.lock().unwrap();
                    if let Some(finished) = &episode {
                        guard.episodes.insert(0, episode_item(finished, lang));
                        guard.episodes.truncate(20);
                    }
                    (
                        guard.history.iter().copied().collect::<Vec<f32>>(),
                        guard.episodes.clone(),
                    )
                };

                if let Some((title, body, level)) = notification {
                    let guard = inner.lock().unwrap();
                    guard.platform.notify(&title, &body, level as u32);
                }

                let zone = evaluation.zone;
                let banner = match &evaluation.episode_event {
                    EpisodeEvent::Started => {
                        format!("Начало эпизода аномалии: CAI {:.0}", evaluation.cai)
                    }
                    EpisodeEvent::Ended(finished) => format!(
                        "Эпизод завершён: пик CAI {:.0}, длительность {}",
                        finished.peak_cai,
                        i18n::format_duration(finished.duration_ms, lang)
                    ),
                    _ => String::new(),
                };
                let episode_active = matches!(
                    evaluation.episode_event,
                    EpisodeEvent::Started | EpisodeEvent::Updated
                );
                let cai = evaluation.cai;
                let confidence = evaluation.confidence;
                let confidence_parts = evaluation.confidence_parts.clone();
                let ts_ms = evaluation.ts_ms;

                let _ = slint::invoke_from_event_loop({
                    let weak = weak.clone();
                    move || {
                        let Some(ui) = weak.upgrade() else { return };
                        ui.set_cai_label(format!("{cai:.0}").into());
                        ui.set_confidence_label(format!("{:.0}%", confidence * 100.0).into());
                        ui.set_lit_segments(((cai / 100.0) * 48.0).round().clamp(0.0, 48.0) as i32);
                        ui.set_zone_label(i18n::zone_label(zone, lang).into());
                        ui.set_zone_color(zone_color(zone));
                        ui.set_zone_hint(i18n::zone_description(zone, lang).into());
                        ui.set_serving_label(serving_label(&observation).into());
                        ui.set_serving_meta(serving_meta(&observation).into());
                        ui.set_signal_meta(signal_meta(&observation).into());
                        ui.set_service_meta(service_meta(&observation, lang).into());
                        ui.set_confidence_detail(
                            i18n::confidence_explanation(&confidence_parts, confidence, lang)
                                .into(),
                        );
                        ui.set_reasons(ModelRc::new(VecModel::from(reasons)));
                        ui.set_cells(ModelRc::new(VecModel::from(cells)));
                        ui.set_history(ModelRc::new(VecModel::from(history)));
                        ui.set_episodes(ModelRc::new(VecModel::from(episodes)));
                        ui.set_updated_label(
                            i18n::format_relative(ts_ms, sota_data::db::now_ms(), lang).into(),
                        );
                        if !banner.is_empty() {
                            ui.set_episode_banner(banner.into());
                            ui.set_episode_active(episode_active);
                        }
                    }
                });
            }
        });
    }
}

fn zone_color(zone: Zone) -> slint::Color {
    match zone {
        Zone::Baseline => slint::Color::from_rgb_u8(0x6F, 0xD1, 0xC8),
        Zone::Watch => slint::Color::from_rgb_u8(0x9F, 0xD8, 0xFF),
        Zone::Anomaly => slint::Color::from_rgb_u8(0xF2, 0xC1, 0x4E),
        Zone::High => slint::Color::from_rgb_u8(0xF0, 0x91, 0x7E),
        Zone::Critical => slint::Color::from_rgb_u8(0xFF, 0x6B, 0x6B),
    }
}

fn cell_identity(cell: &CellSample) -> String {
    let area = cell
        .key
        .area
        .map(|a| a.to_string())
        .unwrap_or_else(|| "—".into());
    let ci = if cell.key.rat == Rat::Nr {
        format!("{:X}", cell.key.ci)
    } else {
        cell.key.ci.to_string()
    };
    format!(
        "{} {} {}/{}",
        cell.key.plmn.display(),
        cell.key.rat.as_str(),
        area,
        ci
    )
}

fn cell_item(cell: &CellSample, lang: Lang) -> CellItem {
    let signal = cell
        .signal
        .best_dbm()
        .map(|v| format!("{v} dBm"))
        .unwrap_or_else(|| i18n::pick(lang, "нет данных", "no data").to_string());
    let mut tags: Vec<String> = Vec::new();
    if cell.registered {
        tags.push(i18n::pick(lang, "обслуживающая", "serving").to_string());
    }
    if cell.key.rat == Rat::Nr {
        tags.push("5G".into());
    }
    CellItem {
        identity: cell_identity(cell).into(),
        rat: cell.key.rat.as_str().into(),
        operator: cell.key.plmn.display().into(),
        signal: signal.into(),
        tags: tags.join(" · ").into(),
        cai: "—".into(),
    }
}

fn cell_detail(cell: &CellSample, lang: Lang) -> String {
    let pci = cell
        .pci
        .map(|p| p.to_string())
        .unwrap_or_else(|| "—".into());
    let arfcn = cell
        .arfcn
        .map(|a| a.to_string())
        .unwrap_or_else(|| "—".into());
    let rsrp = cell
        .signal
        .rsrp
        .map(|v| format!("{v} dBm"))
        .unwrap_or_else(|| "—".into());
    let rsrq = cell
        .signal
        .rsrq
        .map(|v| format!("{v} dB"))
        .unwrap_or_else(|| "—".into());
    let sinr = cell
        .signal
        .sinr
        .map(|v| format!("{v:.1} dB"))
        .unwrap_or_else(|| "—".into());
    format!(
        "{}\nPCI/PSC {}\nARFCN {}\nRSRP {} · RSRQ {} · SINR {}\n{}",
        cell_identity(cell),
        pci,
        arfcn,
        rsrp,
        rsrq,
        sinr,
        i18n::pick(
            lang,
            "Позиция соты определяется только из внешних баз и помечается как неизвестна, если источник недоступен.",
            "Cell position comes from external databases only and is marked unknown when no source is available.",
        )
    )
}

fn reason_item(evidence: &sota_core::feature::Evidence, lang: Lang) -> ReasonItem {
    let contribution = evidence.contribution.max(0.0);
    let level = if contribution >= 0.18 {
        2
    } else if contribution >= 0.08 {
        1
    } else {
        0
    };
    ReasonItem {
        title: i18n::feature_title(evidence.code, lang).into(),
        detail: i18n::feature_reason(evidence, lang).into(),
        impact: format!("+{contribution:.2}").into(),
        level,
    }
}

fn episode_item(episode: &FinishedEpisode, lang: Lang) -> EpisodeItem {
    let zone = Zone::from_cai(episode.peak_cai, &CaiConfig::default());
    let summary = episode
        .top
        .first()
        .map(|e| i18n::feature_title(e.code, lang).to_string())
        .unwrap_or_else(|| i18n::zone_description(zone, lang).to_string());
    EpisodeItem {
        time: i18n::format_datetime(episode.started_ms, lang).into(),
        zone: i18n::zone_label(zone, lang).into(),
        summary: summary.into(),
        length: i18n::format_duration(episode.duration_ms, lang).into(),
    }
}

fn serving_label(observation: &Observation) -> String {
    observation
        .serving()
        .map(cell_identity)
        .unwrap_or_else(|| "—".into())
}

fn serving_meta(observation: &Observation) -> String {
    let Some(cell) = observation.serving() else {
        return "нет данных".into();
    };
    format!(
        "PCI {} · ARFCN {} · оператор {}",
        cell.pci
            .map(|p| p.to_string())
            .unwrap_or_else(|| "—".into()),
        cell.arfcn
            .map(|a| a.to_string())
            .unwrap_or_else(|| "—".into()),
        cell.key.plmn.display()
    )
}

fn signal_meta(observation: &Observation) -> String {
    observation
        .serving()
        .and_then(|c| c.signal.best_dbm())
        .map(|v| format!("{v}"))
        .unwrap_or_else(|| "—".into())
}

fn service_meta(observation: &Observation, lang: Lang) -> String {
    let (service, data) = i18n::state_labels(
        observation.network.service_state,
        observation.network.data_state,
        lang,
    );
    format!("{service} · {data}")
}

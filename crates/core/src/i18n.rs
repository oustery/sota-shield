use crate::cai::Zone;
use crate::confidence::ConfidenceParts;
use crate::feature::{Category, Evidence, FeatureCode};
use crate::model::{DataState, ServiceState};
use chrono::{DateTime, Local, TimeZone, Utc};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    #[default]
    Ru,
    En,
}

impl Lang {
    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "en" | "en-us" | "en-gb" | "english" => Lang::En,
            _ => Lang::Ru,
        }
    }

    pub fn from_locale(locale: &str) -> Self {
        Self::parse(locale.split(['_', '-']).next().unwrap_or("ru"))
    }

    pub fn code(self) -> &'static str {
        match self {
            Lang::Ru => "ru",
            Lang::En => "en",
        }
    }
}

pub fn pick<'a>(lang: Lang, ru: &'a str, en: &'a str) -> &'a str {
    match lang {
        Lang::Ru => ru,
        Lang::En => en,
    }
}

fn p<'a>(evidence: &'a Evidence, key: &str) -> &'a str {
    evidence.params.get(key).map(String::as_str).unwrap_or("—")
}

pub fn zone_label(zone: Zone, lang: Lang) -> &'static str {
    match zone {
        Zone::Baseline => pick(lang, "Фон", "Baseline"),
        Zone::Watch => pick(lang, "Внимание", "Watch"),
        Zone::Anomaly => pick(lang, "Аномалия", "Anomaly"),
        Zone::High => pick(lang, "Высокая аномалия", "High anomaly"),
        Zone::Critical => pick(lang, "Критическая аномалия", "Critical anomaly"),
    }
}

pub fn zone_description(zone: Zone, lang: Lang) -> &'static str {
    match zone {
        Zone::Baseline => pick(
            lang,
            "Признаков аномалии нет или они одиночные и слабые.",
            "No anomaly signs, or only single weak ones.",
        ),
        Zone::Watch => pick(
            lang,
            "Есть отклонения, стоит наблюдать.",
            "Some deviations — worth watching.",
        ),
        Zone::Anomaly => pick(
            lang,
            "Несколько заметных признаков.",
            "Several noticeable signs.",
        ),
        Zone::High => pick(
            lang,
            "Устойчивая аномальная картина; возможны подавление или подмена. Это не доказательство.",
            "Sustained anomalous picture; suppression or spoofing is possible. Not proof.",
        ),
        Zone::Critical => pick(
            lang,
            "Много независимых сильных признаков; всё равно не доказательство.",
            "Many independent strong signs; still not proof.",
        ),
    }
}

pub fn category_title(category: Category, lang: Lang) -> &'static str {
    match category {
        Category::Idn => pick(
            lang,
            "Идентичность и конфигурация",
            "Identity and configuration",
        ),
        Category::Sig => pick(lang, "Радиофизическое правдоподобие", "Radio plausibility"),
        Category::Top => pick(lang, "Топология и соседство", "Topology and neighbours"),
        Category::Mob => pick(lang, "Мобильность и сервис", "Mobility and service"),
        Category::Ext => pick(
            lang,
            "Внешний и исторический контекст",
            "External and historical context",
        ),
    }
}

pub fn feature_title(code: FeatureCode, lang: Lang) -> &'static str {
    use FeatureCode::*;
    match code {
        A1 => pick(lang, "PLMN не совпадает с домашним", "PLMN mismatch"),
        A2 => pick(
            lang,
            "Недопустимый или тестовый PLMN",
            "Invalid or test PLMN",
        ),
        A3 => pick(lang, "Коллизия идентичности сот", "Cell identity collision"),
        A4 => pick(lang, "Подозрительные поля соты", "Suspicious cell fields"),
        A5 => pick(lang, "Скачок TAC/LAC", "TAC/LAC jump"),
        B1 => pick(lang, "Конфликт метрик сигнала", "Signal metric conflict"),
        B2 => pick(
            lang,
            "Провал качества при стабильном уровне",
            "Quality drop at stable level",
        ),
        B3 => pick(
            lang,
            "Сила сигнала не по расстоянию",
            "Implausible strength for distance",
        ),
        B4 => pick(
            lang,
            "Несогласованный Timing Advance",
            "Inconsistent Timing Advance",
        ),
        B5 => pick(lang, "Резкий выброс метрик", "Sharp metric step"),
        C1 => pick(
            lang,
            "Пропали ожидаемые соседи",
            "Expected neighbours disappeared",
        ),
        C2 => pick(lang, "Изолированная сильная сота", "Isolated strong cell"),
        C3 => pick(lang, "Коллизия PCI/ARFCN", "PCI/ARFCN collision"),
        C4 => pick(lang, "Исчезли все соседи", "All neighbours disappeared"),
        C5 => pick(
            lang,
            "Аномальная текучесть соседей",
            "Abnormal neighbour churn",
        ),
        D1 => pick(lang, "Ping-pong хендоверы", "Ping-pong handovers"),
        D2 => pick(
            lang,
            "Хендовер невозможен по геометрии",
            "Geometrically impossible handover",
        ),
        D3 => pick(lang, "Частые смены TAC/LAC", "Frequent TAC/LAC changes"),
        D4 => pick(lang, "Мигание сервиса", "Service flapping"),
        D5 => pick(lang, "Частые reselection", "Frequent reselections"),
        E1 => pick(
            lang,
            "Сота отсутствует в локальной базе",
            "Cell absent from local database",
        ),
        E2 => pick(
            lang,
            "Оператор не встречался в районе",
            "Operator not seen in the area",
        ),
        E3 => pick(lang, "Новая сильная сота", "New strong cell"),
        E4 => pick(
            lang,
            "Слабый сосед стал обслуживающей",
            "Weak neighbour became serving",
        ),
    }
}

/// Human-readable explanation with concrete numbers.
pub fn feature_reason(evidence: &Evidence, lang: Lang) -> String {
    use FeatureCode::*;
    let ru = lang == Lang::Ru;
    match evidence.code {
        A1 => {
            let detail = p(evidence, "detail");
            if detail == "multi" {
                if ru {
                    format!(
                        "Среди сильных сот обнаружено {} разных PLMN ({}); домашний {}.",
                        p(evidence, "count"),
                        p(evidence, "serving"),
                        p(evidence, "home")
                    )
                } else {
                    format!(
                        "{} different PLMNs among strong cells ({}); home is {}.",
                        p(evidence, "count"),
                        p(evidence, "serving"),
                        p(evidence, "home")
                    )
                }
            } else if ru {
                format!(
                    "PLMN обслуживающей соты {} не совпадает с домашним {} при отсутствии роуминга.",
                    p(evidence, "serving"),
                    p(evidence, "home")
                )
            } else {
                format!(
                    "Serving PLMN {} does not match home {} and the device is not roaming.",
                    p(evidence, "serving"),
                    p(evidence, "home")
                )
            }
        }
        A2 => {
            if ru {
                format!(
                    "Недопустимый или тестовый PLMN {} (MCC {}, MNC {}).",
                    p(evidence, "plmn"),
                    p(evidence, "mcc"),
                    p(evidence, "mnc")
                )
            } else {
                format!(
                    "Invalid or test PLMN {} (MCC {}, MNC {}).",
                    p(evidence, "plmn"),
                    p(evidence, "mcc"),
                    p(evidence, "mnc")
                )
            }
        }
        A3 => {
            if ru {
                format!("Коллизия идентичности сот: {}.", p(evidence, "detail"))
            } else {
                format!("Cell identity collision: {}", p(evidence, "detail"))
            }
        }
        A4 => {
            if ru {
                format!("Подозрительные поля соты: {}.", p(evidence, "value"))
            } else {
                format!("Suspicious cell fields: {}.", p(evidence, "value"))
            }
        }
        A5 => {
            if ru {
                format!(
                    "TAC/LAC изменился {} → {} без заметного перемещения (смен: {}).",
                    p(evidence, "from"),
                    p(evidence, "to"),
                    p(evidence, "changes")
                )
            } else {
                format!(
                    "TAC/LAC changed {} → {} without significant movement ({} changes).",
                    p(evidence, "from"),
                    p(evidence, "to"),
                    p(evidence, "changes")
                )
            }
        }
        B1 => {
            if ru {
                format!(
                    "Конфликт метрик: RSRP {} дБм при RSRQ {} дБ и SINR {} дБ.",
                    p(evidence, "rsrp"),
                    p(evidence, "rsrq"),
                    p(evidence, "sinr")
                )
            } else {
                format!(
                    "Metric conflict: RSRP {} dBm with RSRQ {} dB and SINR {} dB.",
                    p(evidence, "rsrp"),
                    p(evidence, "rsrq"),
                    p(evidence, "sinr")
                )
            }
        }
        B2 => {
            if ru {
                format!(
                    "RSRQ упал на {} дБ (SINR Δ {} дБ), а RSRP почти не изменился ({} → {} дБм): похоже на рост шума.",
                    p(evidence, "rsrq_delta"),
                    p(evidence, "sinr_delta"),
                    p(evidence, "rsrp_from"),
                    p(evidence, "rsrp_to")
                )
            } else {
                format!(
                    "RSRQ dropped by {} dB (SINR Δ {} dB) while RSRP stayed stable ({} → {} dBm): looks like rising noise.",
                    p(evidence, "rsrq_delta"),
                    p(evidence, "sinr_delta"),
                    p(evidence, "rsrp_from"),
                    p(evidence, "rsrp_to")
                )
            }
        }
        B3 => {
            if ru {
                format!(
                    "Сигнал {} дБм слишком силён для расстояния {} км до известной соты (ожидается около {} дБм).",
                    p(evidence, "rsrp"),
                    p(evidence, "distance_km"),
                    p(evidence, "expected")
                )
            } else {
                format!(
                    "Signal {} dBm is too strong for {} km to the known cell (expected about {} dBm).",
                    p(evidence, "rsrp"),
                    p(evidence, "distance_km"),
                    p(evidence, "expected")
                )
            }
        }
        B4 => {
            if ru {
                format!(
                    "Timing Advance даёт около {} м, а до известной соты {} м.",
                    p(evidence, "d_ta"),
                    p(evidence, "d_geo")
                )
            } else {
                format!(
                    "Timing Advance implies about {} m, while the known cell is {} m away.",
                    p(evidence, "d_ta"),
                    p(evidence, "d_geo")
                )
            }
        }
        B5 => {
            if ru {
                format!(
                    "Резкий скачок {}: {} → {} без перемещения (подтверждён: {}).",
                    p(evidence, "metric"),
                    p(evidence, "from"),
                    p(evidence, "to"),
                    p(evidence, "confirmed")
                )
            } else {
                format!(
                    "Sharp {} step: {} → {} without movement (confirmed: {}).",
                    p(evidence, "metric"),
                    p(evidence, "from"),
                    p(evidence, "to"),
                    p(evidence, "confirmed")
                )
            }
        }
        C1 => {
            if ru {
                format!(
                    "Пропали ожидаемые соседи: в базисе было {}, сейчас видно {} (потеряно {}).",
                    p(evidence, "expected"),
                    p(evidence, "current"),
                    p(evidence, "lost")
                )
            } else {
                format!(
                    "Expected neighbours missing: baseline had {}, now {} visible ({} lost).",
                    p(evidence, "expected"),
                    p(evidence, "current"),
                    p(evidence, "lost")
                )
            }
        }
        C2 => {
            if ru {
                format!(
                    "Изолированная сильная сота {} без соседей уже {} с; вклад снижен, это может быть ограничением телефона.",
                    p(evidence, "cell"),
                    p(evidence, "seconds")
                )
            } else {
                format!(
                    "Isolated strong cell {} with no neighbours for {} s; reduced weight because the phone may not report neighbours.",
                    p(evidence, "cell"),
                    p(evidence, "seconds")
                )
            }
        }
        C3 => {
            if ru {
                format!("Коллизия PCI/ARFCN: {}.", p(evidence, "detail"))
            } else {
                format!("PCI/ARFCN collision: {}.", p(evidence, "detail"))
            }
        }
        C4 => {
            if ru {
                format!(
                    "Все соседи исчезли ({} → 0) при сильном сигнале за {} с.",
                    p(evidence, "previous"),
                    p(evidence, "seconds")
                )
            } else {
                format!(
                    "All neighbours vanished ({} → 0) with a strong signal over {} s.",
                    p(evidence, "previous"),
                    p(evidence, "seconds")
                )
            }
        }
        C5 => {
            if ru {
                format!(
                    "Текучка соседей: {} новых из {} за {} с при отсутствии перемещения.",
                    p(evidence, "new"),
                    p(evidence, "current"),
                    p(evidence, "seconds")
                )
            } else {
                format!(
                    "Neighbour churn: {} new of {} over {} s without movement.",
                    p(evidence, "new"),
                    p(evidence, "current"),
                    p(evidence, "seconds")
                )
            }
        }
        D1 => {
            if ru {
                format!(
                    "Ping-pong: {} переключений между двумя сотами за {} с без перемещения.",
                    p(evidence, "switches"),
                    p(evidence, "seconds")
                )
            } else {
                format!(
                    "Ping-pong: {} switches between two cells over {} s without movement.",
                    p(evidence, "switches"),
                    p(evidence, "seconds")
                )
            }
        }
        D2 => {
            if ru {
                format!(
                    "Хендовер на соту в {} км при скорости {} м/с: геометрия неправдоподобна.",
                    p(evidence, "distance_km"),
                    p(evidence, "speed")
                )
            } else {
                format!(
                    "Handover to a cell {} km away at {} m/s: geometry is implausible.",
                    p(evidence, "distance_km"),
                    p(evidence, "speed")
                )
            }
        }
        D3 => {
            if ru {
                format!(
                    "Частые смены TAC: {} за {} с.",
                    p(evidence, "changes"),
                    p(evidence, "seconds")
                )
            } else {
                format!(
                    "Frequent TAC changes: {} over {} s.",
                    p(evidence, "changes"),
                    p(evidence, "seconds")
                )
            }
        }
        D4 => {
            if ru {
                format!(
                    "Мигание сервиса: {} переключений за {} с при сильном сигнале.",
                    p(evidence, "flips"),
                    p(evidence, "seconds")
                )
            } else {
                format!(
                    "Service flapping: {} transitions over {} s with a strong signal.",
                    p(evidence, "flips"),
                    p(evidence, "seconds")
                )
            }
        }
        D5 => {
            if ru {
                format!(
                    "Слишком частые reselection: {} за {} с (ожидалось около {}).",
                    p(evidence, "switches"),
                    p(evidence, "seconds"),
                    p(evidence, "expected")
                )
            } else {
                format!(
                    "Too many reselections: {} over {} s (about {} expected).",
                    p(evidence, "switches"),
                    p(evidence, "seconds"),
                    p(evidence, "expected")
                )
            }
        }
        E1 => {
            if ru {
                format!(
                    "Сота {} отсутствует в локальной базе, хотя в районе известно {} сот; это слабый признак.",
                    p(evidence, "cell"),
                    p(evidence, "count")
                )
            } else {
                format!(
                    "Cell {} is absent from the local database although {} cells are known nearby; this is a weak sign.",
                    p(evidence, "cell"),
                    p(evidence, "count")
                )
            }
        }
        E2 => {
            if ru {
                format!(
                    "Оператор {} не встречался среди известных сот района.",
                    p(evidence, "plmn")
                )
            } else {
                format!(
                    "Operator {} has not been seen among known cells in the area.",
                    p(evidence, "plmn")
                )
            }
        }
        E3 => {
            if ru {
                format!(
                    "Сота {} впервые появилась {} с назад и сразу стала сильной; новизна сама по себе — слабый признак.",
                    p(evidence, "cell"),
                    p(evidence, "age")
                )
            } else {
                format!(
                    "Cell {} first appeared {} s ago and is already strong; novelty alone is a weak sign.",
                    p(evidence, "cell"),
                    p(evidence, "age")
                )
            }
        }
        E4 => {
            if ru {
                format!(
                    "Сота {} раньше была слабым соседом ({} дБм), а теперь обслуживает с {} дБм.",
                    p(evidence, "cell"),
                    p(evidence, "from"),
                    p(evidence, "to")
                )
            } else {
                format!(
                    "Cell {} used to be a weak neighbour ({} dBm) and now serves at {} dBm.",
                    p(evidence, "cell"),
                    p(evidence, "from"),
                    p(evidence, "to")
                )
            }
        }
    }
}

pub fn top_reason_strings(evidences: &[Evidence], lang: Lang) -> Vec<String> {
    evidences.iter().map(|e| feature_reason(e, lang)).collect()
}

pub fn confidence_explanation(parts: &ConfidenceParts, total: f64, lang: Lang) -> String {
    let pct = |v: f64| (v * 100.0).round() as i32;
    let mut hints: Vec<&'static str> = Vec::new();
    if parts.time < 0.5 {
        hints.push(pick(lang, "мало данных", "little data yet"));
    }
    if parts.fields < 0.6 {
        hints.push(pick(lang, "не хватает полей сот", "missing cell fields"));
    }
    if parts.location < 0.5 {
        hints.push(pick(
            lang,
            "геолокация отсутствует, mock или неточна",
            "location missing, mock or inaccurate",
        ));
    }
    if parts.continuity < 0.6 {
        hints.push(pick(lang, "были разрывы данных", "data gaps"));
    }
    if (parts.external - 0.5).abs() < 1e-9 {
        hints.push(pick(
            lang,
            "внешняя база выключена",
            "external database off",
        ));
    }
    let base = if lang == Lang::Ru {
        format!(
            "Уверенность {}%: время {}%, поля {}%, геолокация {}%, внешняя база {}%, непрерывность {}%.",
            pct(total),
            pct(parts.time),
            pct(parts.fields),
            pct(parts.location),
            pct(parts.external),
            pct(parts.continuity)
        )
    } else {
        format!(
            "Confidence {}%: time {}%, fields {}%, location {}%, external database {}%, continuity {}%.",
            pct(total),
            pct(parts.time),
            pct(parts.fields),
            pct(parts.location),
            pct(parts.external),
            pct(parts.continuity)
        )
    };
    if hints.is_empty() {
        base
    } else if lang == Lang::Ru {
        format!("{base} Причины: {}.", hints.join(", "))
    } else {
        format!("{base} Reasons: {}.", hints.join(", "))
    }
}

pub fn notify_title(level: u8, lang: Lang) -> String {
    match (level >= 80, lang) {
        (true, Lang::Ru) => "Критическая аномалия эфира".into(),
        (true, Lang::En) => "Critical anomaly in the air".into(),
        (false, Lang::Ru) => "Высокая аномалия эфира".into(),
        (false, Lang::En) => "High anomaly in the air".into(),
    }
}

pub fn notify_body(cai: f64, reason: &str, lang: Lang) -> String {
    if lang == Lang::Ru {
        format!(
            "CAI {:.0} · {} Оценка вероятностная, не доказательство.",
            cai, reason
        )
    } else {
        format!(
            "CAI {:.0} · {} A probabilistic estimate, not proof.",
            cai, reason
        )
    }
}

pub fn disclaimer(lang: Lang) -> &'static str {
    pick(
        lang,
        "Приложение пассивно принимает телеметрию сотового эфира и показывает вероятностную оценку аномальности. Оно не доказывает использование средств подавления или подмены, не перехватывает трафик и не собирает IMSI/IMEI. Соблюдайте местные законы.",
        "The app passively reads cellular telemetry and shows a probabilistic anomaly score. It does not prove jamming or spoofing, does not intercept traffic and never collects IMSI/IMEI. Follow your local laws.",
    )
}

pub fn state_labels(service: ServiceState, data: DataState, lang: Lang) -> (String, String) {
    let service = match service {
        ServiceState::InService => pick(lang, "В сети", "In service").to_string(),
        ServiceState::OutOfService => pick(lang, "Нет сети", "Out of service").to_string(),
        ServiceState::Emergency => pick(lang, "Только экстренные", "Emergency only").to_string(),
        ServiceState::Unknown => "—".to_string(),
    };
    let data = match data {
        DataState::Connected => pick(lang, "Данные подключены", "Data connected").to_string(),
        DataState::Disconnected => pick(lang, "Данные отключены", "Data disconnected").to_string(),
        DataState::Suspended => pick(lang, "Данные приостановлены", "Data suspended").to_string(),
        DataState::Unknown => "—".to_string(),
    };
    (service, data)
}

pub fn format_duration(ms: i64, lang: Lang) -> String {
    let secs = (ms.max(0) + 500) / 1000;
    if secs < 60 {
        if lang == Lang::Ru {
            format!("{secs} с")
        } else {
            format!("{secs} s")
        }
    } else if secs < 3600 {
        let m = secs / 60;
        let s = secs % 60;
        if lang == Lang::Ru {
            format!("{m} мин {s} с")
        } else {
            format!("{m} min {s} s")
        }
    } else {
        let h = secs / 3600;
        let m = (secs % 3600) / 60;
        if lang == Lang::Ru {
            format!("{h} ч {m} мин")
        } else {
            format!("{h} h {m} min")
        }
    }
}

pub fn format_datetime(ts_ms: i64, lang: Lang) -> String {
    match Utc.timestamp_millis_opt(ts_ms).single() {
        Some(utc) => {
            let local: DateTime<Local> = utc.with_timezone(&Local);
            if lang == Lang::Ru {
                local.format("%d.%m.%Y %H:%M").to_string()
            } else {
                local.format("%Y-%m-%d %H:%M").to_string()
            }
        }
        None => "—".to_string(),
    }
}

pub fn format_relative(ts_ms: i64, now_ms: i64, lang: Lang) -> String {
    let delta = (now_ms - ts_ms).max(0) / 1000;
    if delta < 5 {
        return pick(lang, "только что", "just now").to_string();
    }
    if delta < 60 {
        return if lang == Lang::Ru {
            format!("{delta} с назад")
        } else {
            format!("{delta} s ago")
        };
    }
    if delta < 3600 {
        let m = delta / 60;
        return if lang == Lang::Ru {
            format!("{m} мин назад")
        } else {
            format!("{m} min ago")
        };
    }
    if delta < 86_400 {
        let h = delta / 3600;
        return if lang == Lang::Ru {
            format!("{h} ч назад")
        } else {
            format!("{h} h ago")
        };
    }
    format_datetime(ts_ms, lang)
}

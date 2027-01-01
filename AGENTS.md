# AGENTS.md — заметки для агента по репозиторию Sota Shield

## О проекте

Sota Shield — пассивный монитор сотового эфира для Android. Приложение читает только
штатную телеметрию телефона (`TelephonyManager`, `LocationManager`, `ConnectivityManager`)
и вычисляет **вероятностную оценку аномальности эфира CAI (0–100)** с объяснением по
признакам, уверенностью, историей и эпизодами.

Жёсткие ограничения, которые нельзя нарушать при любых изменениях:

- Только пассивное наблюдение: никаких активных измерений, глушения, подмены, перехвата
  трафика или обхода аутентификации.
- IMSI/IMEI не читаются, `READ_PHONE_STATE` не запрашивается.
- Формулировки в UI/уведомлениях/экспорте — вероятностные, без «РЭБ/РЭР» и обвинений.
- Внешние источники отключены по умолчанию (офлайн-режим), ограничены по частоте и
  дневной квоте, кэшируются в SQLite; у каждого ответа есть `source`, `fetched_at`,
  `license`, `attribution`, `stale`.
- Секреты (ключ OpenCelliD и т. п.) хранятся только в Android Keystore (`SecureStore`),
  в репозиторий и в экспорт не попадают.
- Экспорт JSON обязан содержать `algorithm_version` и `disclaimer`.

## Структура и границы слоёв

Workspace Cargo (`resolver = "3"`, `edition = "2024"`, `rust-version = "1.85"`),
пять крейтов в `crates/`:

| Крейт | Роль | Зависимости |
|---|---|---|
| `sota-core` | Домен: `model`, `raw`, `feature`, `features` (24 признака A1–E4), `cai`, `confidence`, `baseline`, `episode`, `config`, `geo`, `i18n` | только `serde`, `serde_json`, `chrono` |
| `sota-data` | SQLite (`rusqlite` bundled): история, эпизоды, базис, настройки, кэш; `export` JSON/CSV | `sota-core` |
| `sota-net` | Внешние источники: OpenCelliD, Nominatim, Open-Meteo (elevation/status), тайлы OSM; троттлинг, квота, кэш | `sota-core`, `sota-data`, `reqwest`, `tokio` |
| `sota-platform` | Трейт `Platform`, `MockPlatform` для десктопа, `AndroidPlatform` (JNI → `PlatformBridge`) | `sota-core` (+ `jni` на Android) |
| `sota-app` | `slint::include_modules!()`, `Controller`, `run()`, точки входа `lib.rs` (`android_main`) и `bin/desktop.rs`, `build.rs` | все выше + `slint`, `slint-build` |

Правило: **вся логика на Rust**, Kotlin (`android/app/src/main/java/dev/sotashield/app/`)
только отдаёт платформенные данные и сервисы (`PlatformBridge`, `MonitorService`,
`SecureStore`). Модель обмена с Android — единый JSON-контракт `RawSnapshot`
(`crates/core/src/raw.rs`), `RawSnapshot::into_observation` → `Observation`.
На границе с Android pull-модель: Rust сам вызывает статические методы
`dev.sotashield.app.PlatformBridge` через JNI; Kotlin не держит нативных колбэков.

## Ключевые доменные понятия

- **CAI**: logistic `100 / (1 + exp(-(beta0 + lambda * E)))`, затем EWMA; `CaiConfig`
  задаёт веса 5 категорий (`idn`, `sig`, `top`, `mob`, `ext`) и 24 признаков, пороги
  зон `0–19 Фон`, `20–39 Внимание`, `40–59 Аномалия`, `60–79 Высокая`, `80–100 Критическая`,
  guards/ограничения, гистерезис входа/выхода и эпизоды.
- **Уверенность** (`confidence.rs`, 0–100): объём выборки, заполненность полей,
  геолокация, непрерывность, состояние внешних источников.
- **Эпизоды** (`episode.rs`): старт/обновление/завершение с гистерезисом и слиянием
  по разрыву `episode_gap_merge_ms`.
- **i18n**: `Lang::{Ru, En}` в `core::i18n`; строки Slint помечаются `@tr("sota" => "…")`,
  переводы лежат в `crates/app/translations/ui/{ru,en}/LC_MESSAGES/sota-app.po`,
  домен совпадает с `CARGO_PKG_NAME` (`sota-app`). При добавлении пользовательской строки
  обновляйте **оба** `.po`-файла и `core::i18n`, если строка формируется в Rust.
- **UI**: один файл `ui/app.slint`; `crates/app/build.rs` компилирует его через
  `slint_build::compile_with_config` с `with_bundled_translations("translations/ui")`,
  `crates/app/src/lib.rs` подключает код через `slint::include_modules!()`.
- Контроллер (`crates/app/src/controller.rs`) считает наблюдения в отдельном потоке
  каждые 500 мс и обновляет UI через `slint::invoke_from_event_loop`; не блокируйте
  поток event loop и не держите `Mutex` на время вызовов UI.

## Команды проверки

Перед отправкой изменений всегда:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked
cargo check --workspace --all-targets
```

Форматирование обязательно (`cargo fmt --all` чинит); CI проверяет его отдельным шагом.
`Cargo.lock` должен оставаться согласованным с `Cargo.toml` (`--locked` в тестах и
Android/Release-сборках).

## CI и особенность Linux-сборки

`.github/workflows/ci.yml`:

- `rust` — fmt, clippy, tests (`apt-get install -y pkg-config libssl-dev libfontconfig1-dev`).
- `android` — `cargo ndk` + `./gradlew assembleDebug` (NDK `30.0.16248370`, JDK 17).
- `slint` — `cargo check --workspace --all-targets`.
- `.github/workflows/release.yml` — APK по тегу `v*`, `SHA256SUMS`, GitHub Release.

**Важно про fontconfig:** Slint 1.19 (`i-slint-core` → `parley` → `fontique`) на Linux
подтягивает `yeslogic-fontconfig-sys`, чей `build.rs` ищет `fontconfig.pc` через
`pkg-config` и падает при отсутствии `libfontconfig1-dev`. Чтобы `cargo check` работал
и без системных dev-заголовков, в `crates/app/Cargo.toml` для не-Android-целей включён
`fontique` с признаком `fontconfig-dlopen` (он включает `yeslogic-fontconfig-sys/dlopen`
и загружает libfontconfig динамически во время выполнения). Не отключайте этот признак
и не удаляйте `libfontconfig1-dev` из CI. Аналогично `slint-build` уже включает
`fontconfig-dlopen` на Linux для host-зависимостей.

## Работа с Git

Ветка сессии фиксирована и не переименовывается. Работа ведётся только в ней:
коммит → `git push origin <текущая ветка>` → PR в `main` → merge. Не пушьте в другие
ветки и не меняйте `main` напрямую без PR. Документация для пользователя лежит в
`README.md`, `RELEASE_NOTES.md` и `docs/{architecture,cai,android,privacy,testing}.md`.

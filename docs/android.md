# Android: мост, разрешения, сборка

## Что делает Kotlin

Kotlin в проекте тонкий: он только отдаёт то, что умеет Android.

| Класс | Назначение |
|---|---|
| `PlatformBridge` | статические методы, которые вызывает Rust через JNI: снимок телеметрии, разрешения, уведомление, секреты, отправка текста, локаль, заряд батареи, каталог данных |
| `MonitorService` | foreground-сервис типа `location`, удерживает пассивный мониторинг в фоне |
| `SecureStore` | шифрование секретов AES-GCM через Android Keystore, шифротекст в `SharedPreferences` |

## Вызовы из Rust

`crates/platform/src/android.rs`:

```rust
let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
let activity = vm.attach_current_thread(|env| {
    let obj = unsafe { JObject::from_raw(env, app.activity_as_ptr().cast()) };
    env.new_global_ref(obj)
})?;
```

Дальше — статические вызовы `dev/sotashield/app/PlatformBridge` с сигнатурами из `jni::jni_sig!`.
Rust читает ответ `snapshot()` как JSON и превращает его в `Observation`
(`sota_core::raw::RawSnapshot::into_observation`).

## Разрешения

| Разрешение | Зачем | Когда запрашивается |
|---|---|---|
| `ACCESS_COARSE_LOCATION`, `ACCESS_FINE_LOCATION` | позиция для геометрии и геокодирования | в контексте, когда включён мониторинг |
| `ACCESS_BACKGROUND_LOCATION` | мониторинг в фоне | только после явного включения фонового режима |
| `POST_NOTIFICATIONS` | уведомления о высокой оценке | вместе с первым включением мониторинга |
| `FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_LOCATION` | foreground-сервис | при старте мониторинга |
| `INTERNET`, `ACCESS_NETWORK_STATE` | внешние источники | только если они включены |

`READ_PHONE_STATE` **не запрашивается**: IMSI/IMEI не нужны и не собираются.

## Сборка

```bash
cargo install cargo-ndk --locked
ANDROID_NDK_HOME=$ANDROID_SDK_ROOT/ndk/30.0.16248370 \
ANDROID_HOME=$ANDROID_SDK_ROOT \
scripts/build-android.sh arm64-v8a x86_64
```

Скрипт собирает `libsota_shield.so` через `cargo ndk` в `android/app/src/main/jniLibs/<abi>/`,
затем запускает `./gradlew assembleRelease` и складывает APK в `dist/`.

Параметры проекта: `minSdk 26`, `compileSdk 36`, `targetSdk 36`, NDK `30.0.16248370`
(Slint 1.19 требует NDK r30+), Gradle 8.14.3, AGP 8.10.1, Kotlin 2.1.21.

APK собираются с `splits { abi { … } }`, поэтому на выходе есть отдельные сборки под
`arm64-v8a` и `x86_64` и универсальный APK.

## Подпись

Релиз подписывается ключом из секретов CI:

```
ANDROID_KEYSTORE_BASE64, ANDROID_KEYSTORE_PASSWORD, ANDROID_KEY_ALIAS, ANDROID_KEY_PASSWORD
```

Без них Gradle подписывает debug-ключом (удобно для тестовых сборок, не для публикации).

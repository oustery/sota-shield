pub mod controller;

slint::include_modules!();

use sota_data::{Database, Settings};
use sota_net::ExternalClient;
use sota_platform::Platform;
use std::sync::Arc;

pub use controller::Controller;

/// Build the UI, wire the controller and run the event loop.
pub fn run(platform: Arc<dyn Platform>, db: Arc<Database>, net: Arc<ExternalClient>) {
    let ui = AppWindow::new().expect("не удалось создать окно Sota Shield");
    #[cfg(not(target_os = "android"))]
    ui.window()
        .set_size(slint::LogicalSize::new(400.0, 820.0));
    let _ = slint::select_bundled_translation("ru");
    let settings = db.load_settings().unwrap_or_else(|_| Settings::default());
    let controller = Controller::new(platform, db, net, settings);
    controller.attach(&ui);
    ui.run().expect("ошибка цикла событий");
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: slint::android::AndroidApp) {
    let (vm, activity) = (app.vm_as_ptr(), app.activity_as_ptr());
    slint::android::init(app).expect("не удалось инициализировать Slint на Android");
    let platform: Arc<dyn Platform> =
        match unsafe { sota_platform::android::AndroidPlatform::attach(vm, activity) } {
            Ok(platform) => Arc::new(platform),
            Err(err) => {
                tracing::error!("Android bridge: {err}");
                return;
            }
        };
    let data_dir = platform.data_dir();
    let _ = std::fs::create_dir_all(&data_dir);
    let db = match Database::open(&data_dir.join("sota-shield.db")) {
        Ok(db) => Arc::new(db),
        Err(err) => {
            tracing::error!("SQLite: {err}");
            return;
        }
    };
    let net = match ExternalClient::new(db.clone()) {
        Ok(net) => Arc::new(net),
        Err(err) => {
            tracing::error!("HTTP client: {err}");
            return;
        }
    };
    run(platform, db, net);
}

use sota_data::Database;
use sota_net::ExternalClient;
use sota_platform::{MockPlatform, Platform};
use sota_shield::run;
use std::sync::Arc;

fn main() {
    let platform: Arc<dyn Platform> = Arc::new(MockPlatform::new());
    let data_dir = std::env::temp_dir().join("sota-shield-desktop");
    let _ = std::fs::create_dir_all(&data_dir);
    let db = Arc::new(
        Database::open(&data_dir.join("sota-shield.db")).expect("не удалось открыть базу"),
    );
    let net = Arc::new(ExternalClient::new(db.clone()).expect("не удалось создать HTTP-клиент"));
    run(platform, db, net);
}

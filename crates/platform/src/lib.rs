pub mod mock;
pub mod traits;

#[cfg(target_os = "android")]
pub mod android;

pub use mock::MockPlatform;
pub use traits::{PermissionState, Platform, PlatformError, PlatformResult};

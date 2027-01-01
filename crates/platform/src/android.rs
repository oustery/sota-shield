use crate::traits::{PermissionState, Platform, PlatformError, PlatformResult};
use jni::objects::{JObject, JString};
use jni::signature::MethodSignature;
use jni::strings::JNIString;
use jni::{JValue, JavaVM};
use sota_core::i18n::Lang;
use sota_core::model::Observation;
use sota_core::raw::RawSnapshot;
use std::ffi::c_void;

const BRIDGE: &jni::strings::JNIStr = jni::jni_str!("dev/sotashield/app/PlatformBridge");
static SIG_SNAPSHOT: MethodSignature =
    jni::jni_sig!("(Landroid/content/Context;)Ljava/lang/String;");
static SIG_NOTIFY: MethodSignature =
    jni::jni_sig!("(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;I)V");
static SIG_SECRET_GET: MethodSignature =
    jni::jni_sig!("(Landroid/content/Context;Ljava/lang/String;)Ljava/lang/String;");
static SIG_SECRET_SET: MethodSignature =
    jni::jni_sig!("(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;)V");
static SIG_SHARE: MethodSignature = jni::jni_sig!("(Landroid/content/Context;Ljava/lang/String;)V");
static SIG_BOOL_CTX: MethodSignature = jni::jni_sig!("(Landroid/content/Context;)Z");

pub struct AndroidPlatform {
    vm: JavaVM,
    activity: jni::refs::Global<JObject<'static>>,
}

impl AndroidPlatform {
    /// # Safety
    /// `vm_ptr` must come from `AndroidApp::vm_as_ptr()` and `activity_ptr` from
    /// `AndroidApp::activity_as_ptr()`, called on the main native-activity thread.
    pub unsafe fn attach(vm_ptr: *mut c_void, activity_ptr: *mut c_void) -> PlatformResult<Self> {
        if vm_ptr.is_null() || activity_ptr.is_null() {
            return Err(PlatformError::Bridge("null JavaVM or Activity".into()));
        }
        let vm = unsafe { JavaVM::from_raw(vm_ptr.cast()) };
        let activity = vm
            .attach_current_thread::<_, _, jni::errors::Error>(|env| {
                let obj = unsafe { JObject::from_raw(env, activity_ptr.cast()) };
                Ok(env.new_global_ref(obj)?)
            })
            .map_err(|e| PlatformError::Jni(e.to_string()))?;
        Ok(Self { vm, activity })
    }

    fn with_env<R>(&self, f: impl FnOnce(&mut jni::Env) -> PlatformResult<R>) -> PlatformResult<R> {
        self.vm
            .attach_current_thread::<_, _, PlatformError>(|env| f(env))
    }

    fn call_string(
        env: &mut jni::Env,
        name: &str,
        sig: &MethodSignature<'_, '_>,
        args: &[JValue],
    ) -> PlatformResult<Option<String>> {
        let result = env
            .call_static_method(BRIDGE, JNIString::new(name), sig, args)
            .map_err(|e| PlatformError::Jni(e.to_string()))?;
        let obj = result.l().map_err(|e| PlatformError::Jni(e.to_string()))?;
        if obj.is_null() {
            return Ok(None);
        }
        let jstr: JString = env
            .cast_local::<JString>(obj)
            .map_err(|e| PlatformError::Jni(e.to_string()))?;
        #[allow(deprecated)]
        let chars = env
            .get_string(jstr)
            .map_err(|e| PlatformError::Jni(e.to_string()))?;
        Ok(Some(chars.to_str().into_owned()))
    }

    fn call_void(
        env: &mut jni::Env,
        name: &str,
        sig: &MethodSignature<'_, '_>,
        args: &[JValue],
    ) -> PlatformResult<()> {
        let result = env
            .call_static_method(BRIDGE, JNIString::new(name), sig, args)
            .map_err(|e| PlatformError::Jni(e.to_string()))?;
        result.v().map_err(|e| PlatformError::Jni(e.to_string()))
    }

    fn call_bool(
        env: &mut jni::Env,
        name: &str,
        sig: &MethodSignature<'_, '_>,
        args: &[JValue],
    ) -> PlatformResult<bool> {
        let result = env
            .call_static_method(BRIDGE, JNIString::new(name), sig, args)
            .map_err(|e| PlatformError::Jni(e.to_string()))?;
        result.z().map_err(|e| PlatformError::Jni(e.to_string()))
    }

    fn jstr<'a>(env: &mut jni::Env<'a>, value: &str) -> PlatformResult<JString<'a>> {
        JString::from_str(env, value).map_err(|e| PlatformError::Jni(e.to_string()))
    }
}

impl Platform for AndroidPlatform {
    fn snapshot(&self) -> PlatformResult<Option<Observation>> {
        let json = self.with_env(|env| {
            let activity = self.activity.as_obj();
            Self::call_string(env, "snapshot", &SIG_SNAPSHOT, &[JValue::Object(activity)])
        })?;
        match json {
            None => Ok(None),
            Some(text) => {
                let raw: RawSnapshot = serde_json::from_str(&text)?;
                Ok(Some(raw.into_observation(now_ms())))
            }
        }
    }

    fn permissions(&self) -> PermissionState {
        self.with_env(|env| {
            let activity = self.activity.as_obj();
            let json = Self::call_string(
                env,
                "permissions",
                &SIG_SNAPSHOT,
                &[JValue::Object(activity)],
            )?
            .unwrap_or_default();
            Ok(serde_json::from_str(&json).unwrap_or_default())
        })
        .unwrap_or_default()
    }

    fn notify(&self, title: &str, body: &str, id: u32) {
        let _ = self.with_env(|env| {
            let activity = self.activity.as_obj();
            let jtitle = Self::jstr(env, title)?;
            let jbody = Self::jstr(env, body)?;
            Self::call_void(
                env,
                "notify",
                &SIG_NOTIFY,
                &[
                    JValue::Object(activity),
                    JValue::Object(&jtitle),
                    JValue::Object(&jbody),
                    JValue::Int(id as i32),
                ],
            )
        });
    }

    fn get_secret(&self, key: &str) -> Option<String> {
        self.with_env(|env| {
            let activity = self.activity.as_obj();
            let jkey = Self::jstr(env, key)?;
            Self::call_string(
                env,
                "getSecret",
                &SIG_SECRET_GET,
                &[JValue::Object(activity), JValue::Object(&jkey)],
            )
        })
        .ok()
        .flatten()
    }

    fn set_secret(&self, key: &str, value: &str) -> PlatformResult<()> {
        self.with_env(|env| {
            let activity = self.activity.as_obj();
            let jkey = Self::jstr(env, key)?;
            let jvalue = Self::jstr(env, value)?;
            Self::call_void(
                env,
                "setSecret",
                &SIG_SECRET_SET,
                &[
                    JValue::Object(activity),
                    JValue::Object(&jkey),
                    JValue::Object(&jvalue),
                ],
            )
        })
    }

    fn delete_secret(&self, key: &str) {
        let _ = self.with_env(|env| {
            let activity = self.activity.as_obj();
            let jkey = Self::jstr(env, key)?;
            let null = JObject::null();
            Self::call_void(
                env,
                "deleteSecret",
                &SIG_SECRET_SET,
                &[
                    JValue::Object(activity),
                    JValue::Object(&jkey),
                    JValue::Object(&null),
                ],
            )
        });
    }

    fn share_text(&self, text: &str) -> PlatformResult<()> {
        self.with_env(|env| {
            let activity = self.activity.as_obj();
            let jtext = Self::jstr(env, text)?;
            Self::call_void(
                env,
                "shareText",
                &SIG_SHARE,
                &[JValue::Object(activity), JValue::Object(&jtext)],
            )
        })
    }

    fn locale(&self) -> Lang {
        self.with_env(|env| {
            let activity = self.activity.as_obj();
            let code =
                Self::call_string(env, "locale", &SIG_SNAPSHOT, &[JValue::Object(activity)])?
                    .unwrap_or_default();
            Ok(Lang::parse(&code))
        })
        .unwrap_or(Lang::Ru)
    }

    fn battery_low(&self) -> bool {
        self.with_env(|env| {
            let activity = self.activity.as_obj();
            Self::call_bool(
                env,
                "batteryLow",
                &SIG_BOOL_CTX,
                &[JValue::Object(activity)],
            )
        })
        .unwrap_or(false)
    }

    fn data_dir(&self) -> std::path::PathBuf {
        self.with_env(|env| {
            let activity = self.activity.as_obj();
            let path =
                Self::call_string(env, "dataDir", &SIG_SNAPSHOT, &[JValue::Object(activity)])?;
            Ok(path
                .filter(|p| !p.is_empty())
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| std::env::temp_dir().join("sota-shield")))
        })
        .unwrap_or_else(|_| std::env::temp_dir().join("sota-shield"))
    }
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

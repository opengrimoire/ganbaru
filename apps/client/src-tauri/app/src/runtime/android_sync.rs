//! The JNI entries of Android background sync: one runs a headless pass for the WorkManager worker
//! and one registers the Android Keystore bridge. The pass itself, its input bounds, and its JSON
//! result live in [`ganbaru_peers::sync::headless`].

#![allow(
    unsafe_code,
    reason = "Retained unsafe boundary; see docs/data/security/unsafe-rust.md."
)]

use ganbaru_notifications::phone::PhoneNotices;
use ganbaru_peers::sync::headless::{
    JavaText, MAX_CONFIG_DIR_BYTES, MAX_RECORDS_BYTES, on_pass_thread, pinned_discovery_names,
    run_pass_json,
};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use tauri::wry::prelude::jni;

/// The phone notifications after a pass, collected on a pass thread. A failure is logged and
/// leaves the result without them.
fn collect_phone_notices(config_dir: &Path) -> Option<PhoneNotices> {
    let config_dir = config_dir.to_path_buf();
    on_pass_thread(move || {
        tauri::async_runtime::block_on(ganbaru_host::phone_notices::collect(&config_dir))
    })
    .map_err(|error| eprintln!("phone notifications: {error}"))
    .ok()
}

/// Reads a Java string argument, refusing one longer than `max_bytes` UTF-8 bytes. The length
/// is checked in UTF-16 units before copying, and again in bytes after.
fn read_java_text(
    env: &mut jni::JNIEnv<'_>,
    value: &jni::objects::JString<'_>,
    max_bytes: usize,
) -> JavaText {
    if value.is_null() {
        return JavaText::Null;
    }
    let units = env
        .call_method(value, "length", "()I", &[])
        .and_then(|length| length.i());
    match units {
        Ok(units) if usize::try_from(units).is_ok_and(|units| units <= max_bytes) => {}
        _ => return JavaText::TooLong,
    }
    match env.get_string(value) {
        Ok(text) => {
            let text = String::from(text);
            if text.len() > max_bytes {
                JavaText::TooLong
            } else {
                JavaText::Text(text)
            }
        }
        Err(_) => JavaText::TooLong,
    }
}

/// JNI entry of Kotlin's static `SyncNative.runPass(String, String?): String?`. It runs one
/// headless pass for the app config directory and returns the JSON [`PassResult`](ganbaru_peers::sync::headless::PassResult), or `null`
/// when the result string cannot be created.
// SAFETY: The unique symbol matches Kotlin's static runPass(String, String): String in
// org.opengrimoire.ganbaru.mobile.sync.SyncNative per the JNI naming rules. The parameters and
// result use the jni crate's transparent wrappers for JNIEnv*, jclass, jstring, and jstring, so
// the ABI matches the JNI signature. Local references are used only during this call. Every
// panic, including a panic-on-drop payload, is contained before returning to Java.
#[unsafe(export_name = "Java_org_opengrimoire_ganbaru_mobile_sync_SyncNative_runPass")]
pub extern "system" fn native_sync_run_pass<'local>(
    mut env: jni::JNIEnv<'local>,
    _class: jni::objects::JClass<'local>,
    config_dir: jni::objects::JString<'local>,
    records: jni::objects::JString<'local>,
) -> jni::sys::jstring {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let pools = ganbaru_host::vault_pools();
        let config_dir = read_java_text(&mut env, &config_dir, MAX_CONFIG_DIR_BYTES);
        let records = read_java_text(&mut env, &records, MAX_RECORDS_BYTES);
        let json = run_pass_json(
            config_dir,
            records,
            |config_dir| {
                let config_dir = config_dir.to_path_buf();
                on_pass_thread(move || {
                    tauri::async_runtime::block_on(ganbaru_peers::sync::headless_pass(
                        config_dir,
                        pools,
                        &ganbaru_host::SYNC_DOMAINS,
                        env!("GANBARU_APP_VERSION"),
                    ))
                })
            },
            pinned_discovery_names,
            collect_phone_notices,
        );
        env.new_string(json)
            .map(jni::objects::JString::into_raw)
            .unwrap_or(std::ptr::null_mut())
    }));
    match result {
        Ok(json) => json,
        Err(payload) => {
            // A panic payload can itself panic on drop. Keep unwinding out of JNI.
            std::mem::forget(payload);
            std::ptr::null_mut()
        }
    }
}

/// JNI entry of Kotlin's static `SyncNative.registerKeystore(SyncKeystore)`. It keeps the
/// Kotlin object that seals device-local key files with the Android Keystore, so the app and a
/// background pass reach the same platform key.
// SAFETY: The unique symbol matches Kotlin's static registerKeystore(SyncKeystore): Unit in
// org.opengrimoire.ganbaru.mobile.sync.SyncNative per the JNI naming rules. The parameters use
// the jni crate's transparent wrappers for JNIEnv*, jclass, and jobject, and the function
// returns nothing, so the ABI matches the JNI signature. The object is kept only through a
// global reference the jni crate creates. Every panic, including a panic-on-drop payload, is
// contained before returning to Java.
#[unsafe(export_name = "Java_org_opengrimoire_ganbaru_mobile_sync_SyncNative_registerKeystore")]
pub extern "system" fn native_sync_register_keystore<'local>(
    mut env: jni::JNIEnv<'local>,
    _class: jni::objects::JClass<'local>,
    keystore: jni::objects::JObject<'local>,
) {
    let result = catch_unwind(AssertUnwindSafe(|| {
        if let Err(error) = super::android_keystore::register(&mut env, &keystore) {
            eprintln!("background sync: register the key store: {error}");
        }
    }));
    if let Err(payload) = result {
        // A panic payload can itself panic on drop. Keep unwinding out of JNI.
        std::mem::forget(payload);
    }
}

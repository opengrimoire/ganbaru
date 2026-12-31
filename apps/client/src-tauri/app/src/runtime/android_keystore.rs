//! The Android Keystore reached through the `SyncKeystore` Kotlin object the background sync
//! plugin registers. Registration happens once per process, from the plugin or the worker,
//! before Rust needs a key.

use ganbaru_sync_network::key_wrap::{self, KeyWrapper, WrapError};
use ganbaru_vault::key_protection::supply_platform_key;
use std::sync::Arc;
use tauri::wry::prelude::jni;

/// Status byte the Kotlin bridge prefixes to each result.
const STATUS_OK: u8 = 0;
const STATUS_UNAVAILABLE: u8 = 1;
const STATUS_INVALIDATED: u8 = 2;
/// Longest diagnostic text the bridge returns with a failure status.
const MAX_DETAIL_BYTES: usize = 256;
/// Local references one call creates: the alias, two byte arrays, and the result.
const LOCAL_FRAME_CAPACITY: i32 = 8;
const WRAP_SIGNATURE: &str = "(Ljava/lang/String;[B[B)[B";
const FORGET_SIGNATURE: &str = "(Ljava/lang/String;)[B";

/// Supplies the Kotlin `SyncKeystore` object as the platform key of this process. A second
/// registration keeps the first, since the object is a process singleton.
pub(super) fn register(
    env: &mut jni::JNIEnv<'_>,
    keystore: &jni::objects::JObject<'_>,
) -> Result<(), String> {
    if keystore.is_null() {
        return Err("the key store object is null".to_string());
    }
    let vm = env
        .get_java_vm()
        .map_err(|error| format!("read the Java VM: {error}"))?;
    let keystore = env
        .new_global_ref(keystore)
        .map_err(|error| format!("keep the key store object: {error}"))?;
    supply_platform_key(Arc::new(AndroidKeystore { vm, keystore }));
    Ok(())
}

/// A JNI failure or a status the bridge reported.
enum Failure {
    Jni(jni::errors::Error),
    Wrap(WrapError),
}

impl From<jni::errors::Error> for Failure {
    fn from(error: jni::errors::Error) -> Self {
        Self::Jni(error)
    }
}

/// The Java VM and a global reference to the Kotlin `SyncKeystore` object.
struct AndroidKeystore {
    vm: jni::JavaVM,
    keystore: jni::objects::GlobalRef,
}

impl AndroidKeystore {
    /// Calls `method` on the Kotlin object with the alias and `arguments` as byte arrays,
    /// and returns the payload after the status byte, at most `max_payload` bytes. Byte
    /// arrays this call created or received are zeroed before it returns when `secret`.
    fn call(
        &self,
        method: &str,
        signature: &str,
        alias: &str,
        arguments: &[&[u8]],
        max_payload: usize,
        secret: bool,
    ) -> Result<Vec<u8>, WrapError> {
        let mut env = self
            .vm
            .attach_current_thread()
            .map_err(|error| WrapError::Unavailable(format!("attach to the Java VM: {error}")))?;
        let result = env.with_local_frame(LOCAL_FRAME_CAPACITY, |env| {
            call_in_frame(
                env,
                &self.keystore,
                method,
                signature,
                alias,
                arguments,
                max_payload,
                secret,
            )
        });
        match result {
            Ok(payload) => Ok(payload),
            Err(Failure::Wrap(error)) => Err(error),
            Err(Failure::Jni(error)) => {
                if env.exception_check().unwrap_or(false) {
                    let _ = env.exception_clear();
                }
                Err(WrapError::Unavailable(format!(
                    "the Android key store call failed: {error}"
                )))
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn call_in_frame(
    env: &mut jni::JNIEnv<'_>,
    keystore: &jni::objects::GlobalRef,
    method: &str,
    signature: &str,
    alias: &str,
    arguments: &[&[u8]],
    max_payload: usize,
    secret: bool,
) -> Result<Vec<u8>, Failure> {
    use jni::objects::{JByteArray, JObject, JValue};
    let alias = JObject::from(env.new_string(alias)?);
    let mut arrays = Vec::with_capacity(arguments.len());
    for argument in arguments {
        arrays.push(env.byte_array_from_slice(argument)?);
    }
    let mut values = vec![JValue::Object(&alias)];
    values.extend(arrays.iter().map(|array| JValue::Object(array)));
    let returned = env.call_method(keystore, method, signature, &values);
    // JNI allows no other call while an exception is pending, so a thrown exception is
    // cleared before the arguments are zeroed; `returned` still reports the failure.
    if env.exception_check().unwrap_or(true) {
        let _ = env.exception_clear();
    }
    if secret {
        for (array, argument) in arrays.iter().zip(arguments) {
            let _ = env.set_byte_array_region(array, 0, &vec![0; argument.len()]);
        }
    }
    let result = JByteArray::from(returned?.l()?);
    if result.is_null() {
        return Err(Failure::Wrap(WrapError::Unavailable(
            "the Android key store returned nothing".to_string(),
        )));
    }
    let length = usize::try_from(env.get_array_length(&result)?).unwrap_or(0);
    if length == 0 || length > 1 + max_payload.max(MAX_DETAIL_BYTES) {
        return Err(Failure::Wrap(WrapError::Unavailable(
            "the Android key store returned a result of an invalid length".to_string(),
        )));
    }
    let mut bytes = env.convert_byte_array(&result)?;
    if secret {
        let _ = env.set_byte_array_region(&result, 0, &vec![0; length]);
    }
    let status = bytes.remove(0);
    match status {
        STATUS_OK if bytes.len() <= max_payload => Ok(bytes),
        STATUS_OK => {
            key_wrap::wipe(&mut bytes);
            Err(Failure::Wrap(WrapError::Unavailable(
                "the Android key store returned too many bytes".to_string(),
            )))
        }
        STATUS_INVALIDATED => Err(Failure::Wrap(WrapError::Invalidated(detail(&bytes)))),
        STATUS_UNAVAILABLE => Err(Failure::Wrap(WrapError::Unavailable(detail(&bytes)))),
        _ => Err(Failure::Wrap(WrapError::Unavailable(
            "the Android key store returned an unknown status".to_string(),
        ))),
    }
}

/// The diagnostic text of a failure result, which names an exception class and never key
/// material.
fn detail(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(&bytes[..bytes.len().min(MAX_DETAIL_BYTES)]);
    format!("Android key store: {text}")
}

impl KeyWrapper for AndroidKeystore {
    fn wrap(&self, alias: &str, aad: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, WrapError> {
        self.call(
            "wrap",
            WRAP_SIGNATURE,
            alias,
            &[aad, plaintext],
            key_wrap::NONCE_BYTES + key_wrap::MAX_KEY_BYTES + key_wrap::TAG_BYTES,
            true,
        )
    }

    fn unwrap(&self, alias: &str, aad: &[u8], sealed: &[u8]) -> Result<Vec<u8>, WrapError> {
        self.call(
            "unwrap",
            WRAP_SIGNATURE,
            alias,
            &[aad, sealed],
            key_wrap::MAX_KEY_BYTES,
            true,
        )
    }

    fn forget(&self, alias: &str) -> Result<(), WrapError> {
        self.call("forget", FORGET_SIGNATURE, alias, &[], 0, false)
            .map(|_| ())
    }
}

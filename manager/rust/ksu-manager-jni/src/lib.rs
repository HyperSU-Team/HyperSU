//! JNI bridge: the Kotlin `RustKsuCli` object calls into this crate.
//!
//! Design notes:
//!
//! * The core is a process-wide singleton (like Kotlin's `object KsuCli`), initialised once by
//!   `nativeInit(daemon)` from `Application.onCreate`.
//! * Every Rust [`Error`] is thrown as an `IllegalStateException` carrying
//!   [`ksu_manager_core::Error::user_message`], so Kotlin's `try/catch` sees a readable cause
//!   instead of a silent `false`.
//! * Complex values cross the boundary as JSON. That keeps the JNI surface small (no `jobject`
//!   construction, no local-reference leaks) and lets Kotlin parse with the `org.json` /
//!   `kotlinx.serialization` it already uses.
//!
//! The functions are one per `KsuCli.kt` function so the Compose code can switch over with a
//! single import change.

#![allow(non_snake_case)]

use std::path::Path;
use std::sync::OnceLock;

use jni::JNIEnv;
use jni::objects::{JClass, JFloatArray, JObject, JString, JValue};
use jni::sys::{jboolean, jfloat, jlong, jstring};
use ksu_manager_core::{
    BootPatchOptions, Channel, FileSource, FlashResult, HttpSource, Ksud, LocalRunner, ProbeResult,
    Result, Shell, boot_version, extract, module_repo, wallpaper,
};

/// The process-wide client. Set by `nativeInit`.
static CLIENT: OnceLock<Ksud<LocalRunner>> = OnceLock::new();

const THROWABLE: &str = "java/lang/IllegalStateException";

/// Read a Java string into a Rust `String`, or throw and return `None`.
fn read_str(env: &mut JNIEnv, value: &JString) -> Option<String> {
    match env.get_string(value) {
        Ok(text) => Some(text.into()),
        Err(err) => {
            let _ = env.throw_new(THROWABLE, format!("invalid Java string: {err}"));
            None
        }
    }
}

/// Run `f` against the singleton client, throwing on any error.
fn with_client<T>(env: &mut JNIEnv, f: impl FnOnce(&Ksud<LocalRunner>) -> Result<T>) -> Option<T> {
    let Some(client) = CLIENT.get() else {
        let _ = env.throw_new(THROWABLE, "RustKsuCli.nativeInit() has not run");
        return None;
    };
    match f(client) {
        Ok(value) => Some(value),
        Err(err) => {
            let _ = env.throw_new(THROWABLE, err.user_message());
            None
        }
    }
}

/// Serialise any `Serialize` value, throwing if that somehow fails.
fn to_json<T: serde::Serialize>(env: &mut JNIEnv, value: &T) -> Option<String> {
    match serde_json::to_string(value) {
        Ok(text) => Some(text),
        Err(err) => {
            let _ = env.throw_new(THROWABLE, format!("could not serialise result: {err}"));
            None
        }
    }
}

/// Turn a Rust `String` into a Java string handle.
fn new_string(env: &mut JNIEnv, value: &str) -> jstring {
    match env.new_string(value) {
        Ok(string) => string.into_raw(),
        Err(err) => {
            let _ = env.throw_new(THROWABLE, format!("could not allocate a Java string: {err}"));
            std::ptr::null_mut()
        }
    }
}

/// Build the client. `daemon` is `nativeLibraryDir + "/libksud.so"`.
///
/// Mirrors `createRootShell()`: the bundled daemon is preferred, `su` is the fallback, and `sh`
/// is the last resort so the UI still loads on a device without root.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeInit(
    mut env: JNIEnv,
    _class: JClass,
    daemon: JString,
) -> jboolean {
    let Some(daemon) = read_str(&mut env, &daemon) else {
        return 0;
    };
    let candidates = [
        Shell::ksud_daemon(daemon.clone(), false),
        Shell::su(),
        Shell::sh(),
    ];
    let shell = match Shell::detect(&candidates) {
        Ok(shell) => shell,
        Err(err) => {
            let _ = env.throw_new(THROWABLE, err.user_message());
            return 0;
        }
    };
    // The global-mount variant only differs for `su`; the daemon takes `-g` instead.
    let global_shell = if shell.program() == "su" {
        Shell::su_global_mount()
    } else if shell.program() == "sh" {
        Shell::sh()
    } else {
        Shell::ksud_daemon(daemon.clone(), true)
    };
    // `set` fails only if another thread already initialised; the first one wins, which is the
    // same idempotence Kotlin's `object` had.
    let _ = CLIENT.set(Ksud::new(LocalRunner, daemon, shell, global_shell));
    1
}

/// True when a root shell was found at init time.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeIsRoot(
    mut env: JNIEnv,
    _class: JClass,
) -> jboolean {
    match CLIENT.get() {
        Some(client) => u8::from(client.shell().is_root()) as jboolean,
        None => {
            let _ = env.throw_new(THROWABLE, "RustKsuCli.nativeInit() has not run");
            0
        }
    }
}

// ---- modules -------------------------------------------------------------------------------

/// `ksud module list` as a JSON array of [`Module`].
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeModulesJson(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    let Some(modules) = with_client(&mut env, |client| client.modules()) else {
        return std::ptr::null_mut();
    };
    match to_json(&mut env, &modules) {
        Some(json) => new_string(&mut env, &json),
        None => std::ptr::null_mut(),
    }
}

/// `ksud module enable|disable <id>`; returns whether the command succeeded.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeSetModuleEnabled(
    mut env: JNIEnv,
    _class: JClass,
    id: JString,
    enabled: jboolean,
) -> jboolean {
    let Some(id) = read_str(&mut env, &id) else {
        return 0;
    };
    match with_client(&mut env, |client| {
        client.set_module_enabled(&id, enabled != 0)
    }) {
        Some(ok) => u8::from(ok) as jboolean,
        None => 0,
    }
}

/// `ksud module uninstall <id>`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeUninstallModule(
    mut env: JNIEnv,
    _class: JClass,
    id: JString,
) -> jboolean {
    let Some(id) = read_str(&mut env, &id) else {
        return 0;
    };
    match with_client(&mut env, |client| client.uninstall_module(&id)) {
        Some(ok) => u8::from(ok) as jboolean,
        None => 0,
    }
}

/// `ksud module undo-uninstall <id>`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeUndoUninstallModule(
    mut env: JNIEnv,
    _class: JClass,
    id: JString,
) -> jboolean {
    let Some(id) = read_str(&mut env, &id) else {
        return 0;
    };
    match with_client(&mut env, |client| client.undo_uninstall_module(&id)) {
        Some(ok) => u8::from(ok) as jboolean,
        None => 0,
    }
}

// ---- features ------------------------------------------------------------------------------

/// `ksud feature check <feature>`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeFeatureCheck(
    mut env: JNIEnv,
    _class: JClass,
    feature: JString,
) -> jstring {
    let Some(feature) = read_str(&mut env, &feature) else {
        return std::ptr::null_mut();
    };
    match with_client(&mut env, |client| client.feature_check(&feature)) {
        Some(value) => new_string(&mut env, &value),
        None => std::ptr::null_mut(),
    }
}

/// `ksud feature get --config <feature>`; `i64::MIN` means "not set".
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeFeatureConfig(
    mut env: JNIEnv,
    _class: JClass,
    feature: JString,
) -> jlong {
    let Some(feature) = read_str(&mut env, &feature) else {
        return i64::MIN;
    };
    match with_client(&mut env, |client| client.feature_config(&feature)) {
        Some(Some(value)) => value,
        Some(None) => i64::MIN,
        None => i64::MIN,
    }
}

// ---- install / boot ------------------------------------------------------------------------

/// `ksud install --libadbroot <lib> --data-path <dir>`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeInstall(
    mut env: JNIEnv,
    _class: JClass,
    libadbroot: JString,
    data_path: JString,
) -> jboolean {
    let Some(lib) = read_str(&mut env, &libadbroot) else {
        return 0;
    };
    let Some(data) = read_str(&mut env, &data_path) else {
        return 0;
    };
    match with_client(&mut env, |client| client.install(&lib, &data)) {
        Some(ok) => u8::from(ok) as jboolean,
        None => 0,
    }
}

/// `boot-info read-config` as a JSON object.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeBootConfigJson(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    let Some(config) = with_client(&mut env, |client| client.boot_config()) else {
        return std::ptr::null_mut();
    };
    match to_json(&mut env, &config) {
        Some(json) => new_string(&mut env, &json),
        None => std::ptr::null_mut(),
    }
}

/// `boot-info current-kmi`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeCurrentKmi(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    match with_client(&mut env, |client| client.current_kmi()) {
        Some(value) => new_string(&mut env, &value),
        None => std::ptr::null_mut(),
    }
}

/// `boot-info supported-kmis` as a JSON array.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeSupportedKmisJson(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    let Some(list) = with_client(&mut env, |client| client.supported_kmis()) else {
        return std::ptr::null_mut();
    };
    match to_json(&mut env, &list) {
        Some(json) => new_string(&mut env, &json),
        None => std::ptr::null_mut(),
    }
}

/// `boot-info available-partitions` as a JSON array.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeAvailablePartitionsJson(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    let Some(list) = with_client(&mut env, |client| client.available_partitions()) else {
        return std::ptr::null_mut();
    };
    match to_json(&mut env, &list) {
        Some(json) => new_string(&mut env, &json),
        None => std::ptr::null_mut(),
    }
}

/// `boot-info is-ab-device`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeIsAbDevice(
    mut env: JNIEnv,
    _class: JClass,
) -> jboolean {
    match with_client(&mut env, |client| client.is_ab_device()) {
        Some(value) => u8::from(value) as jboolean,
        None => 0,
    }
}

/// `boot-info default-partition`, including the Android-12-and-older fallback.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeDefaultPartition(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    match with_client(&mut env, |client| client.default_partition()) {
        Some(value) => new_string(&mut env, &value),
        None => std::ptr::null_mut(),
    }
}

/// `boot-info slot-suffix [--ota]`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeSlotSuffix(
    mut env: JNIEnv,
    _class: JClass,
    ota: jboolean,
) -> jstring {
    match with_client(&mut env, |client| client.slot_suffix(ota != 0)) {
        Some(value) => new_string(&mut env, &value),
        None => std::ptr::null_mut(),
    }
}

/// Build the `boot-patch` command from a JSON [`BootPatchOptions`].
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeInstallBootCommand(
    mut env: JNIEnv,
    _class: JClass,
    options_json: JString,
    downloaded: jboolean,
) -> jstring {
    let Some(json) = read_str(&mut env, &options_json) else {
        return std::ptr::null_mut();
    };
    let options: BootPatchOptions = match serde_json::from_str(&json) {
        Ok(options) => options,
        Err(err) => {
            let _ = env.throw_new(THROWABLE, format!("invalid boot options: {err}"));
            return std::ptr::null_mut();
        }
    };
    let command = with_client(&mut env, |client| {
        if downloaded != 0 {
            client.download_boot_command(&options)
        } else {
            client.install_boot_command(&options)
        }
    });
    match command {
        Some(command) => new_string(&mut env, &command),
        None => std::ptr::null_mut(),
    }
}

/// Run a built command with streaming output and summarise it as a JSON [`FlashResult`].
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeFlash(
    mut env: JNIEnv,
    _class: JClass,
    command: JString,
    show_reboot: jboolean,
) -> jstring {
    let Some(command) = read_str(&mut env, &command) else {
        return std::ptr::null_mut();
    };
    let result: FlashResult = match with_client(&mut env, |client| {
        Ok(client.flash_result(&command, show_reboot != 0))
    }) {
        Some(result) => result,
        None => return std::ptr::null_mut(),
    };
    match to_json(&mut env, &result) {
        Some(json) => new_string(&mut env, &json),
        None => std::ptr::null_mut(),
    }
}

// ---- sepolicy / profiles -------------------------------------------------------------------

/// `ksud sepolicy check <rules>`; a null rule set is valid.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeIsSepolicyValid(
    mut env: JNIEnv,
    _class: JClass,
    rules: JString,
) -> jboolean {
    let rules = if rules.as_raw().is_null() {
        None
    } else {
        match read_str(&mut env, &rules) {
            Some(rules) => Some(rules),
            None => return 0,
        }
    };
    match with_client(&mut env, |client| {
        client.is_sepolicy_valid(rules.as_deref())
    }) {
        Some(ok) => u8::from(ok) as jboolean,
        None => 0,
    }
}

/// `ksud profile get-sepolicy <pkg>`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeGetSepolicy(
    mut env: JNIEnv,
    _class: JClass,
    package: JString,
) -> jstring {
    let Some(package) = read_str(&mut env, &package) else {
        return std::ptr::null_mut();
    };
    match with_client(&mut env, |client| client.get_sepolicy(&package)) {
        Some(value) => new_string(&mut env, &value),
        None => std::ptr::null_mut(),
    }
}

/// `ksud profile set-sepolicy <pkg> <rules>`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeSetSepolicy(
    mut env: JNIEnv,
    _class: JClass,
    package: JString,
    rules: JString,
) -> jboolean {
    let Some(package) = read_str(&mut env, &package) else {
        return 0;
    };
    let Some(rules) = read_str(&mut env, &rules) else {
        return 0;
    };
    match with_client(&mut env, |client| client.set_sepolicy(&package, &rules)) {
        Some(ok) => u8::from(ok) as jboolean,
        None => 0,
    }
}

/// `ksud profile list-templates` as a JSON array.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeListProfileTemplatesJson(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    let Some(list) = with_client(&mut env, |client| client.list_profile_templates()) else {
        return std::ptr::null_mut();
    };
    match to_json(&mut env, &list) {
        Some(json) => new_string(&mut env, &json),
        None => std::ptr::null_mut(),
    }
}

/// `ksud profile get-template <id>`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeGetProfileTemplate(
    mut env: JNIEnv,
    _class: JClass,
    id: JString,
) -> jstring {
    let Some(id) = read_str(&mut env, &id) else {
        return std::ptr::null_mut();
    };
    match with_client(&mut env, |client| client.get_profile_template(&id)) {
        Some(value) => new_string(&mut env, &value),
        None => std::ptr::null_mut(),
    }
}

/// `ksud profile set-template <id> <template>`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeSetProfileTemplate(
    mut env: JNIEnv,
    _class: JClass,
    id: JString,
    template: JString,
) -> jboolean {
    let Some(id) = read_str(&mut env, &id) else {
        return 0;
    };
    let Some(template) = read_str(&mut env, &template) else {
        return 0;
    };
    match with_client(&mut env, |client| client.set_profile_template(&id, &template)) {
        Some(ok) => u8::from(ok) as jboolean,
        None => 0,
    }
}

/// `ksud profile delete-template <id>`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeDeleteProfileTemplate(
    mut env: JNIEnv,
    _class: JClass,
    id: JString,
) -> jboolean {
    let Some(id) = read_str(&mut env, &id) else {
        return 0;
    };
    match with_client(&mut env, |client| client.delete_profile_template(&id)) {
        Some(ok) => u8::from(ok) as jboolean,
        None => 0,
    }
}

// ---- SuSFS ---------------------------------------------------------------------------------

/// `ksud susfs status`, trimmed.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeSusfsStatus(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    match with_client(&mut env, |client| client.susfs_status()) {
        Some(value) => new_string(&mut env, &value),
        None => std::ptr::null_mut(),
    }
}

/// `ksud susfs version`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeSusfsVersion(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    match with_client(&mut env, |client| client.susfs_version()) {
        Some(value) => new_string(&mut env, &value),
        None => std::ptr::null_mut(),
    }
}

/// `ksud susfs features`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeSusfsFeatures(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    match with_client(&mut env, |client| client.susfs_features()) {
        Some(value) => new_string(&mut env, &value),
        None => std::ptr::null_mut(),
    }
}

/// `ksud kernel spoof-uname --release <r> --version <v>`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeSpoofKernelUname(
    mut env: JNIEnv,
    _class: JClass,
    release: JString,
    version: JString,
) -> jboolean {
    let Some(release) = read_str(&mut env, &release) else {
        return 0;
    };
    let Some(version) = read_str(&mut env, &version) else {
        return 0;
    };
    match with_client(&mut env, |client| client.spoof_kernel_uname(&release, &version)) {
        Some(ok) => u8::from(ok) as jboolean,
        None => 0,
    }
}

// ---- umount --------------------------------------------------------------------------------

/// `ksud umount add <path> [--flags N]`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeAddUmountPath(
    mut env: JNIEnv,
    _class: JClass,
    path: JString,
    flags: jlong,
) -> jboolean {
    let Some(path) = read_str(&mut env, &path) else {
        return 0;
    };
    let flags = if flags > i64::from(i32::MAX) || flags < i64::from(i32::MIN) {
        -1
    } else {
        flags as i32
    };
    match with_client(&mut env, |client| client.add_umount_path(&path, flags)) {
        Some(ok) => u8::from(ok) as jboolean,
        None => 0,
    }
}

/// `ksud umount remove <path>`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeRemoveUmountPath(
    mut env: JNIEnv,
    _class: JClass,
    path: JString,
) -> jboolean {
    let Some(path) = read_str(&mut env, &path) else {
        return 0;
    };
    match with_client(&mut env, |client| client.remove_umount_path(&path)) {
        Some(ok) => u8::from(ok) as jboolean,
        None => 0,
    }
}

/// `ksud umount list`, trimmed.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeListUmountPaths(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    match with_client(&mut env, |client| client.list_umount_paths()) {
        Some(value) => new_string(&mut env, &value),
        None => std::ptr::null_mut(),
    }
}

/// `ksud umount clear-custom`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeClearCustomUmountPaths(
    mut env: JNIEnv,
    _class: JClass,
) -> jboolean {
    match with_client(&mut env, |client| client.clear_custom_umount_paths()) {
        Some(ok) => u8::from(ok) as jboolean,
        None => 0,
    }
}

/// `ksud umount save`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeSaveUmountConfig(
    mut env: JNIEnv,
    _class: JClass,
) -> jboolean {
    match with_client(&mut env, |client| client.save_umount_config()) {
        Some(ok) => u8::from(ok) as jboolean,
        None => 0,
    }
}

/// `ksud umount apply`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeApplyUmountConfig(
    mut env: JNIEnv,
    _class: JClass,
) -> jboolean {
    match with_client(&mut env, |client| client.apply_umount_config()) {
        Some(ok) => u8::from(ok) as jboolean,
        None => 0,
    }
}

// ---- dynamic manager -----------------------------------------------------------------------

/// `ksud kernel dynamic-manager get --internal true`; a JSON object or `null`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeDynamicManagerJson(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    let Some(config) = with_client(&mut env, |client| client.dynamic_manager_config()) else {
        return std::ptr::null_mut();
    };
    match config {
        Some(config) => match to_json(&mut env, &config) {
            Some(json) => new_string(&mut env, &json),
            None => std::ptr::null_mut(),
        },
        None => new_string(&mut env, "null"),
    }
}

/// `ksud kernel dynamic-manager set-apk <apk>`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeSetDynamicManagerApk(
    mut env: JNIEnv,
    _class: JClass,
    apk: JString,
) -> jboolean {
    let Some(apk) = read_str(&mut env, &apk) else {
        return 0;
    };
    match with_client(&mut env, |client| client.set_dynamic_manager_apk(&apk)) {
        Some(ok) => u8::from(ok) as jboolean,
        None => 0,
    }
}

/// `ksud kernel dynamic-manager clear`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeClearDynamicManager(
    mut env: JNIEnv,
    _class: JClass,
) -> jboolean {
    match with_client(&mut env, |client| client.clear_dynamic_manager()) {
        Some(ok) => u8::from(ok) as jboolean,
        None => 0,
    }
}

// ---- system --------------------------------------------------------------------------------

/// `reboot(reason)` with the soft-reboot and recovery special cases.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeReboot(
    mut env: JNIEnv,
    _class: JClass,
    reason: JString,
) -> jboolean {
    let Some(reason) = read_str(&mut env, &reason) else {
        return 0;
    };
    match with_client(&mut env, |client| client.reboot(&reason)) {
        Some(ok) => u8::from(ok) as jboolean,
        None => 0,
    }
}

/// `which magisk`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeHasMagisk(
    mut env: JNIEnv,
    _class: JClass,
) -> jboolean {
    match with_client(&mut env, |client| client.has_magisk()) {
        Some(ok) => u8::from(ok) as jboolean,
        None => 0,
    }
}

/// `cat <path> || true` as a JSON array of lines.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeReadTextFileJson(
    mut env: JNIEnv,
    _class: JClass,
    path: JString,
) -> jstring {
    let Some(path) = read_str(&mut env, &path) else {
        return std::ptr::null_mut();
    };
    let Some(lines) = with_client(&mut env, |client| client.read_text_file(&path)) else {
        return std::ptr::null_mut();
    };
    match to_json(&mut env, &lines) {
        Some(json) => new_string(&mut env, &json),
        None => std::ptr::null_mut(),
    }
}

/// `am force-stop [--user N] <pkg>`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeForceStopApp(
    mut env: JNIEnv,
    _class: JClass,
    package: JString,
    user_id: jlong,
) -> jboolean {
    let Some(package) = read_str(&mut env, &package) else {
        return 0;
    };
    let user = if (0..=i64::from(i32::MAX)).contains(&user_id) {
        Some(user_id as i32)
    } else {
        None
    };
    match with_client(&mut env, |client| client.force_stop_app(&package, user)) {
        Some(ok) => u8::from(ok) as jboolean,
        None => 0,
    }
}

/// `cmd package resolve-activity … | xargs cmd activity start-activity …`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeLaunchApp(
    mut env: JNIEnv,
    _class: JClass,
    package: JString,
    user_id: jlong,
) -> jboolean {
    let Some(package) = read_str(&mut env, &package) else {
        return 0;
    };
    let user = if (0..=i64::from(i32::MAX)).contains(&user_id) {
        Some(user_id as i32)
    } else {
        None
    };
    match with_client(&mut env, |client| client.launch_app(&package, user)) {
        Some(ok) => u8::from(ok) as jboolean,
        None => 0,
    }
}

/// Force-stop then launch.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustKsuCli_nativeRestartApp(
    mut env: JNIEnv,
    _class: JClass,
    package: JString,
    user_id: jlong,
) -> jboolean {
    let Some(package) = read_str(&mut env, &package) else {
        return 0;
    };
    let user = if (0..=i64::from(i32::MAX)).contains(&user_id) {
        Some(user_id as i32)
    } else {
        None
    };
    match with_client(&mut env, |client| client.restart_app(&package, user)) {
        Some(ok) => u8::from(ok) as jboolean,
        None => 0,
    }
}


// ---- image pipeline ------------------------------------------------------------------------

/// Deliver one console line to a `java.util.function.Consumer<String>`.
///
/// A callback that throws must not abort the extraction: the pending exception is cleared, so the
/// next JNI call (and the caller's `try/catch`) sees the real outcome instead of a stale one.
fn send_line(env: &mut JNIEnv, consumer: &JObject, line: &str) {
    if consumer.as_raw().is_null() {
        return;
    }
    let Ok(text) = env.new_string(line) else {
        return;
    };
    let value = JObject::from(text);
    let _ = env.call_method(
        consumer,
        "accept",
        "(Ljava/lang/Object;)V",
        &[JValue::Object(&value)],
    );
    // One line, one local ref: release it here so a long flash does not fill the local frame.
    let _ = env.delete_local_ref(value);
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
    }
}

/// Open a local file or a remote range source, the same choice `DataSourceChannel` made.
fn open_channel(source: &str, is_url: bool) -> Result<Channel> {
    if is_url {
        Ok(Channel::new(HttpSource::open(source)?))
    } else {
        Ok(Channel::new(FileSource::open(source)?))
    }
}

/// Probe without extracting: the payload magic decides between OTA payload and factory image.
fn probe_source(
    source: &str,
    is_url: bool,
    with_kmi: bool,
    on_progress: &mut dyn FnMut(&str),
) -> Result<ProbeResult> {
    let channel = open_channel(source, is_url)?;
    if extract::read_magic(&channel) == "CrAU" {
        extract::probe_payload(&channel, with_kmi, on_progress)
    } else {
        extract::probe(&channel, with_kmi, on_progress)
    }
}

/// True once the native library is linked; unlike `nativeIsRoot` this does not need a shell.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustImagePipeline_nativePipelineReady(
    _env: JNIEnv,
    _class: JClass,
) -> jboolean {
    1
}

/// Probe a package (OTA or factory image) and return `{"partitions": [...], "kmi": ...}`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustImagePipeline_nativeProbe(
    mut env: JNIEnv,
    _class: JClass,
    source: JString,
    is_url: jboolean,
    with_kmi: jboolean,
    on_progress: JObject,
) -> jstring {
    let Some(source) = read_str(&mut env, &source) else {
        return std::ptr::null_mut();
    };
    let result: Result<ProbeResult> = {
        let mut progress = |line: &str| send_line(&mut env, &on_progress, line);
        probe_source(&source, is_url != 0, with_kmi != 0, &mut progress)
    };
    match result {
        Ok(value) => match to_json(&mut env, &value) {
            Some(json) => new_string(&mut env, &json),
            None => std::ptr::null_mut(),
        },
        Err(err) => {
            let _ = env.throw_new(THROWABLE, err.user_message());
            std::ptr::null_mut()
        }
    }
}

/// Extract one partition to `out_path`, streaming the console lines to the callback.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustImagePipeline_nativeExtract(
    mut env: JNIEnv,
    _class: JClass,
    source: JString,
    is_url: jboolean,
    target: JString,
    out_path: JString,
    as_payload: jboolean,
    on_console: JObject,
) {
    let Some(source) = read_str(&mut env, &source) else {
        return;
    };
    let Some(target) = read_str(&mut env, &target) else {
        return;
    };
    let Some(out_path) = read_str(&mut env, &out_path) else {
        return;
    };

    let outcome: Result<()> = {
        let mut console = |line: &str| send_line(&mut env, &on_console, line);
        let extract_one = |console: &mut dyn FnMut(&str)| -> Result<()> {
            let channel = open_channel(&source, is_url != 0)?;
            let mut image = extract::ExtractImage::new(Path::new(&out_path), &mut *console);
            if as_payload != 0 {
                image.consume_payload(&channel, &target)
            } else {
                image.consume(&channel, &target)
            }
        };
        extract_one(&mut console)
    };
    if let Err(err) = outcome {
        let _ = env.throw_new(THROWABLE, err.user_message());
    }
}

/// The first four bytes of the payload, as text (`CrAU` for an OTA payload).
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustImagePipeline_nativeReadMagic(
    mut env: JNIEnv,
    _class: JClass,
    source: JString,
    is_url: jboolean,
) -> jstring {
    let Some(source) = read_str(&mut env, &source) else {
        return std::ptr::null_mut();
    };
    let magic = open_channel(&source, is_url != 0)
        .map(|channel| extract::read_magic(&channel));
    match magic {
        Ok(magic) => new_string(&mut env, &magic),
        Err(err) => {
            let _ = env.throw_new(THROWABLE, err.user_message());
            std::ptr::null_mut()
        }
    }
}

/// The KMI of a local boot image, or `null` when it cannot be determined.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustImagePipeline_nativeBootKmi(
    mut env: JNIEnv,
    _class: JClass,
    path: JString,
) -> jstring {
    let Some(path) = read_str(&mut env, &path) else {
        return std::ptr::null_mut();
    };
    let channel = match open_channel(&path, false) {
        Ok(channel) => channel,
        Err(err) => {
            let _ = env.throw_new(THROWABLE, err.user_message());
            return std::ptr::null_mut();
        }
    };
    match boot_version::parse_kmi_from_boot_channel(&channel) {
        Some(kmi) => new_string(&mut env, &kmi),
        None => std::ptr::null_mut(),
    }
}

// ---- module registry ----------------------------------------------------------------------

/// A nullable string for Kotlin: `None` becomes a Java `null`.
fn optional_string(env: &mut JNIEnv, value: Option<String>) -> jstring {
    match value {
        Some(text) => new_string(env, &text),
        None => std::ptr::null_mut(),
    }
}

/// True once the native library is linked.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustModuleRepo_nativeReady(
    _env: JNIEnv,
    _class: JClass,
) -> jboolean {
    1
}

/// Parse the registry list document into a JSON array of modules.
///
/// Throws with the message the Kotlin parser used when the document has no `modules` array, so a
/// screen shows the same text it did before.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustModuleRepo_nativeParseModuleList(
    mut env: JNIEnv,
    _class: JClass,
    body: JString,
) -> jstring {
    let Some(body) = read_str(&mut env, &body) else {
        return std::ptr::null_mut();
    };
    let parsed: Result<String> = module_repo::parse_module_list(&body)
        .map_err(Into::into)
        .and_then(|modules| serde_json::to_string(&modules).map_err(Into::into));
    match parsed {
        Ok(json) => new_string(&mut env, &json),
        Err(err) => {
            let _ = env.throw_new(THROWABLE, err.user_message());
            std::ptr::null_mut()
        }
    }
}

/// The list path named by the index document, or `fallback`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustModuleRepo_nativeParseIndexPath(
    mut env: JNIEnv,
    _class: JClass,
    body: JString,
    fallback: JString,
) -> jstring {
    let Some(body) = read_str(&mut env, &body) else {
        return std::ptr::null_mut();
    };
    let Some(fallback) = read_str(&mut env, &fallback) else {
        return std::ptr::null_mut();
    };
    let path = module_repo::parse_index_path(&body, &fallback);
    new_string(&mut env, &path)
}

/// The detail document as JSON, or `null` when it cannot be read.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustModuleRepo_nativeParseModuleDetail(
    mut env: JNIEnv,
    _class: JClass,
    body: JString,
    url: JString,
) -> jstring {
    let Some(body) = read_str(&mut env, &body) else {
        return std::ptr::null_mut();
    };
    let Some(url) = read_str(&mut env, &url) else {
        return std::ptr::null_mut();
    };
    match module_repo::parse_module_detail(&body, &url) {
        Some(detail) => match to_json(&mut env, &detail) {
            Some(json) => new_string(&mut env, &json),
            None => std::ptr::null_mut(),
        },
        None => std::ptr::null_mut(),
    }
}

/// The changelog HTML of `latest_tag` (or the first one), or `null`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustModuleRepo_nativeParseReleaseDescriptionHtml(
    mut env: JNIEnv,
    _class: JClass,
    body: JString,
    latest_tag: JString,
) -> jstring {
    let Some(body) = read_str(&mut env, &body) else {
        return std::ptr::null_mut();
    };
    let Some(latest_tag) = read_str(&mut env, &latest_tag) else {
        return std::ptr::null_mut();
    };
    optional_string(
        &mut env,
        module_repo::parse_release_description_html(&body, &latest_tag),
    )
}

/// The readme path the detail document names, or `null`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustModuleRepo_nativeParseReadmePath(
    mut env: JNIEnv,
    _class: JClass,
    body: JString,
) -> jstring {
    let Some(body) = read_str(&mut env, &body) else {
        return std::ptr::null_mut();
    };
    optional_string(&mut env, module_repo::parse_readme_path(&body))
}

/// `sanitizeVersionString`: every character outside `[A-Za-z0-9._-]` becomes `_`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustModuleRepo_nativeSanitizeVersionString(
    mut env: JNIEnv,
    _class: JClass,
    version: JString,
) -> jstring {
    let Some(version) = read_str(&mut env, &version) else {
        return std::ptr::null_mut();
    };
    let sanitized = module_repo::sanitize_version_string(&version);
    new_string(&mut env, &sanitized)
}

// ---- wallpaper contrast -------------------------------------------------------------------

/// True once the native library is linked.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustWallpaper_nativeReady(
    _env: JNIEnv,
    _class: JClass,
) -> jboolean {
    1
}

/// `guardedDim`: the mask dim that reaches WCAG AA, or `NaN` when no dim can.
///
/// `channels` is the 17-float layout [`wallpaper::CHANNEL_COUNT`] documents: `(r, g, b, a)` of
/// `surface` and `surfaceContainer`, then `(r, g, b)` of `onBackground`, `onSurface` and
/// `onSurfaceVariant`, exactly as Compose stores them.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustWallpaper_nativeGuardedDim(
    env: JNIEnv,
    _class: JClass,
    requested: jfloat,
    channels: JFloatArray,
) -> jfloat {
    let length = match env.get_array_length(&channels) {
        Ok(length) => length,
        Err(_) => return f32::NAN,
    };
    if length as usize != wallpaper::CHANNEL_COUNT {
        return f32::NAN;
    }
    let mut buffer = [0f32; wallpaper::CHANNEL_COUNT];
    if env
        .get_float_array_region(&channels, 0, &mut buffer)
        .is_err()
    {
        return f32::NAN;
    }
    let Some(scheme) = wallpaper::scheme_from_channels(&buffer) else {
        return f32::NAN;
    };
    match wallpaper::guarded_dim(requested, &scheme) {
        Some(dim) => dim,
        None => f32::NAN,
    }
}

/// `useLightContent`: whether content uses the dark-theme neutral colours.
///
/// A `NaN` luminance is the Kotlin `null`, i.e. no wallpaper luminance is known.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_sukisu_ultra_core_rust_RustWallpaper_nativeChooseLightContent(
    _env: JNIEnv,
    _class: JClass,
    dark_theme: jboolean,
    effective_luminance: jfloat,
) -> jboolean {
    let luminance = if effective_luminance.is_nan() {
        None
    } else {
        Some(effective_luminance)
    };
    u8::from(wallpaper::choose_light_content(dark_theme != 0, luminance)) as jboolean
}

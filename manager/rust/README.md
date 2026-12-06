# Rust manager core

This directory holds the Rust port of the manager's shell/CLI layer. The Compose UI is **not**
touched: it keeps rendering exactly like before, and reaches this code through the JNI bridge in
`ksu-manager-jni`.

## Layout

| crate | contents |
| --- | --- |
| `ksu-manager-core` | `KsuCli.kt` 的 1:1 移植：命令构造、输出解析、进程管理；以及镜像流水线（`source`/`http`/`zip`/`payload`/`boot_version`/`extract`）。无 Android 依赖，可 `cargo test` |
| `ksu-manager-jni` | JNI 桥：每个 `KsuCli` 入口一个 `native*`；镜像流水线在 `RustImagePipeline` 下一个入口一个 `native*` |

Kotlin side: `manager/app/src/main/java/com/sukisu/ultra/core/rust/RustKsuCli.kt`, with the same
function names and return shapes as `com.sukisu.ultra.ui.util.KsuCli`, so a screen switches over by
changing one import. The image pipeline has its own wrapper,
`core/rust/RustImagePipeline.kt`; `KsuCli.downloadBoot` and `probeRemoteBootPartitions` call it when
`RustImagePipeline.isAvailable`, and keep the old Kotlin path otherwise.

## Mapping to the Kotlin original

| Kotlin (`KsuCli.kt`) | Rust |
| --- | --- |
| `String.shellArg()` | `shell::quote` (same `'\''` escaping, NUL rejected) |
| `createRootShell()` / `getRootShell()` | `Shell::detect` + `Shell::ksud_daemon` / `Shell::su` / `Shell::su_global_mount` |
| `ShellUtils.fastCmdResult` | `Shell::run_ok`, or `*::… -> Result<bool>` |
| `newJob().add(cmd).to(out, err).exec()` | `Shell::run` / `Shell::stream` (`Running`, RAII killed on drop) |
| `execKsud(args)` | `Ksud::exec` / `Ksud::exec_ok` |
| `listModules()` / `getModuleCount()` | `Ksud::modules` / `Ksud::modules_raw` |
| `toggleModule` / `uninstallModule` / `undoUninstallModule` | `Ksud::set_module_enabled` / `uninstall_module` / `undo_uninstall_module` |
| `flashModule` / `runModuleAction` | `Ksud::install_module` / `run_module_action` (streaming) |
| `getFeatureStatus` / `getFeaturePersistValue` | `Ksud::feature_check` / `feature_config` |
| `install()` / `restoreBoot()` / `uninstallPermanently()` | `Ksud::install` / `restore_boot` / `uninstall_self` |
| `installBoot` / `downloadBoot` 命令拼装 | `Ksud::install_boot_command` / `download_boot_command` |
| `getCurrentKmi` … `getAvailablePartitions` | `Ksud::current_kmi` … `available_partitions` |
| `getBootConfig` + `parseQuotedValue` | `Ksud::boot_config` + `parse::parse_boot_config` |
| `isSepolicyValid` / `getSepolicy` / `setSepolicy` | `Ksud::is_sepolicy_valid` / `get_sepolicy` / `set_sepolicy` |
| `*AppProfileTemplate` | `Ksud::*_profile_template` |
| `getSuSFS*` / `spoofKernelUname` | `Ksud::susfs_*` / `spoof_kernel_uname` |
| `addUmountPath` … `applyUmountConfigToKernel` | `Ksud::*_umount_*` |
| `getDynamicManagerConfig` / `setDynamicManagerApk` / `clearDynamicManager` | `Ksud::dynamic_manager_config` / `set_dynamic_manager_apk` / `clear_dynamic_manager` |
| `reboot` / `hasMagisk` / `streamFile` / `forceStopApp` / `launchApp` / `restartApp` | `Ksud::reboot` / `has_magisk` / `read_text_file` / `force_stop_app` / `launch_app` / `restart_app` |

Deliberately unchanged behaviour (so logs and user-visible text stay identical):

* `umount add` keeps the trailing space when `flags < 0`, exactly like the Kotlin string builder.
* `reboot("recovery")` sends `input keyevent 26` before the power command.
* `reboot("soft_reboot")` goes to `ksud soft-reboot` in the global-mount shell.
* `getDefaultPartition()` falls back to `uname -r` + `android1[3-9]-` when not root.
* `isSepolicyValid(null)` is `true` without running anything.
* `getFeaturePersistValue` returns `None` when no `Value:` line exists.

## Image pipeline

| Kotlin | Rust |
| --- | --- |
| `DataSourceChannel` (OkHttp + `FileChannel`) | `source::Channel` over a `Source`; `FileSource`, `MemorySource`, `http::HttpSource` (Range requests, `Content-Range` checked) |
| `ZipFile.builder()…` | `zip::ZipArchive` (central directory, ZIP64, stored/deflate) |
| `Payload.kt` | `payload::Payload` (CrAU header, protobuf decoded by hand, extents, SHA-256) |
| `BootKernelVersion.kt` | `boot_version` (boot header, banner scan, gzip/xz/bzip2/LZ4 prefix) |
| `ExtractImage.kt` | `extract::ExtractImage` / `extract::probe` / `probe_payload` / `read_magic` |

Bounds kept from the Kotlin code: manifest ≤ 64 MiB, metadata signature ≤ 1 MiB, operation blob
≤ 512 MiB, partition ≤ 1 GiB, image ≤ 512 MiB, factory-image nesting ≤ 2, KMI probe ≤ 24 MiB per
operation and ≤ 32 MiB decompressed.

Console output stays live: `nativeProbe` / `nativeExtract` take a
`java.util.function.Consumer<String>` and call `accept` per line, so the flashing log renders the
same text at the same moments. An exception thrown by that consumer is cleared, so a UI error
cannot abort an extraction half-way.

## Build

Host tests (no Android toolchain needed):

```sh
cd manager/rust
cargo test --workspace
cargo clippy --workspace --all-targets   # if clippy is installed
```

Android library (needs the NDK; `cargo-ndk` picks it up from `ANDROID_NDK_HOME`):

```sh
cargo install cargo-ndk
cd manager/rust
cargo ndk -t arm64-v8a -t armeabi-v7a -t x86_64 -o ../app/src/main/jniLibs build --release -p ksu-manager-jni
```

Then call `RustKsuCli.nativeInit(daemon)` from `Application.onCreate` (the daemon path is
`applicationInfo.nativeLibraryDir + "/libksud.so"`). `RustKsuCli.isAvailable` is false in builds
that ship without the library, so the Kotlin implementation stays usable as a fallback.

## Not moved yet

These remain Kotlin because they are Android I/O, not shell logic:

* `downloadBoot`'s shell half: temp files in `cacheDir`, `Environment.getExternalStoragePublicDirectory`,
  the `boot-patch` job. The download and extraction inside it are Rust now.
* `Natives.getSuperuserCount()`, `libsu`, `ContentResolver` file picking.
* ViewModels, theming, and every Compose screen.

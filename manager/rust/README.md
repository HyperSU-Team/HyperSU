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
`RustImagePipeline.isAvailable`, and keep the old Kotlin path otherwise. `core/rust/RustModuleRepo.kt`
and `core/rust/RustWallpaper.kt` follow the same rule: the module repository and the wallpaper
contrast policy call into Rust when their library loaded, and stay on their Kotlin implementation
when it did not.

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

## Module registry

| Kotlin | Rust |
| --- | --- |
| `ModuleRepoRepositoryImpl.parseRepoModule` / `fetchModulesPath` | `module_repo::parse_module_list` / `parse_index_path` |
| `ModuleRepoApi.fetchModuleDetail` | `module_repo::parse_module_detail` |
| `ModuleRepoApi.fetchReleaseDescriptionHtml` | `module_repo::parse_release_description_html` |
| `ModuleRepoApi.fetchModuleReadme`（只解析 path） | `module_repo::parse_readme_path` |
| `sanitizeVersionString` | `module_repo::sanitize_version_string` |

`org.json` 的强制转换被逐条复刻（数字转文本、`"true"`/`"false"` 与字符串互转、数字按目标宽度截断），
因为注册表文档把同一个字段混用字符串和数字，直接用 serde 反序列化会整份文档失败。文档缺 `modules`
数组时仍报原文 `Registry document has no modules`。HTTP 请求、`isNetworkAvailable` 和注册表路径
留在 Kotlin，只把 body 交过来。

## Wallpaper contrast

| Kotlin | Rust |
| --- | --- |
| `Color.compositeOver` / `Color.luminance()` | `color::composite_over` / `color::luminance` |
| `WallpaperContrastPolicy.passesContrast` / `guardedDim` | `wallpaper::passes_contrast` / `guarded_dim` |
| `WallpaperColorScheme` 的 `useLightContent` | `wallpaper::choose_light_content` |

这里的等价性是按 **位** 验证的：`cargo test` 里的期望值由真实的
`androidx.compose.ui.graphics.Color` 与真实的策略实现跑出来再固化，逐位比较。一个容易漏掉的点：
Compose 把 sRGB 颜色按 8 bit 存储，`copy(alpha = …)` 和 `compositeOver` 每次都会四舍五入，所以 Rust
在同样的位置做同样的 `pack` —— 少了这一步，最后一位的差异就可能翻转 4.5 的判定。`ColorScheme` 的
构造和绘制仍留在 Compose；非 sRGB 的颜色回退到 Kotlin 实现。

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
* The registry's HTTP calls and `isNetworkAvailable`; the JSON they return is parsed in Rust.
* `stripTicks`（当前没有调用点，等有调用再搬）。
* ViewModels, theming, and every Compose screen — including building the `ColorScheme` that the
  contrast policy measures, and drawing the wallpaper mask with the dim Rust returns.

package com.sukisu.ultra.core.rust

import android.util.Log
import org.json.JSONArray
import org.json.JSONObject

/**
 * Kotlin side of the Rust core.
 *
 * The Compose UI keeps rendering exactly as before; only the shell/CLI layer moves to Rust.
 * Every function here is a drop-in replacement for the same-named function in
 * `com.sukisu.ultra.ui.util.KsuCli`, so a screen switches over by changing its import.
 *
 * Rules kept from the Kotlin original:
 *
 *  * [init] is called once from `Application.onCreate`, before any other call.
 *  * Every failure surfaces as `IllegalStateException` with the message the daemon printed,
 *    so a `try/catch` shows the same text a user saw before.
 *  * `null`/`-1`/`i64.MIN` sentinels mean "not set", matching the nullable returns of the
 *    original (`getFeaturePersistValue`, `getDynamicManagerConfig`).
 *
 * The native library is built with cargo-ndk (see `manager/rust/README.md`) and placed in
 * `src/main/jniLibs/<abi>/libksu_manager_rust.so`.
 */
class RustKsuCli private constructor() {

    companion object {
        private const val TAG = "RustKsuCli"

        /** Sentinel returned by [featureConfig] when the value is not set. */
        const val NO_VALUE: Long = Long.MIN_VALUE

        init {
            try {
                System.loadLibrary("ksu_manager_rust")
            } catch (err: UnsatisfiedLinkError) {
                // A build without the Rust library must not crash the app: the caller checks
                // [isAvailable] and falls back to the Kotlin implementation.
                Log.e(TAG, "Rust core is not available in this build", err)
            }
        }

        /** True when the native library loaded. */
        val isAvailable: Boolean
            get() = runCatching { nativeIsRoot(); true }.getOrDefault(false)

        /** Point the core at the bundled daemon; call once from `Application.onCreate`. */
        @JvmStatic
        external fun nativeInit(daemon: String): Boolean

        @JvmStatic
        external fun nativeIsRoot(): Boolean

        // ---- modules -------------------------------------------------------------------

        @JvmStatic
        external fun nativeModulesJson(): String

        @JvmStatic
        external fun nativeSetModuleEnabled(id: String, enabled: Boolean): Boolean

        @JvmStatic
        external fun nativeUninstallModule(id: String): Boolean

        @JvmStatic
        external fun nativeUndoUninstallModule(id: String): Boolean

        /** `ksud module list` parsed into maps, one per module. */
        fun listModules(): List<Map<String, Any?>> {
            val array = JSONArray(nativeModulesJson())
            return buildList(array.length()) {
                for (index in 0 until array.length()) {
                    add(array.getJSONObject(index).toMap())
                }
            }
        }

        /** Raw JSON string, same shape `KsuCli.listModules()` returned. */
        fun listModulesRaw(): String = nativeModulesJson()

        fun getModuleCount(): Int = runCatching { JSONArray(nativeModulesJson()).length() }.getOrDefault(0)

        fun toggleModule(id: String, enable: Boolean): Boolean = nativeSetModuleEnabled(id, enable)

        fun uninstallModule(id: String): Boolean = nativeUninstallModule(id)

        fun undoUninstallModule(id: String): Boolean = nativeUndoUninstallModule(id)

        // ---- features ------------------------------------------------------------------

        fun getFeatureStatus(feature: String): String = nativeFeatureCheck(feature)

        /** `null` when the feature has no configured value, like the original nullable Long. */
        fun getFeaturePersistValue(feature: String): Long? =
            nativeFeatureConfig(feature).takeIf { it != NO_VALUE }

        @JvmStatic
        external fun nativeFeatureCheck(feature: String): String

        @JvmStatic
        external fun nativeFeatureConfig(feature: String): Long

        // ---- install / boot ------------------------------------------------------------

        fun install(libadbroot: String, dataPath: String): Boolean = nativeInstall(libadbroot, dataPath)

        @JvmStatic
        external fun nativeInstall(libadbroot: String, dataPath: String): Boolean

        @JvmStatic
        external fun nativeBootConfigJson(): String

        @JvmStatic
        external fun nativeCurrentKmi(): String

        @JvmStatic
        external fun nativeSupportedKmisJson(): String

        @JvmStatic
        external fun nativeAvailablePartitionsJson(): String

        @JvmStatic
        external fun nativeIsAbDevice(): Boolean

        @JvmStatic
        external fun nativeDefaultPartition(): String

        @JvmStatic
        external fun nativeSlotSuffix(ota: Boolean): String

        /**
         * Build the `boot-patch` command line from a JSON [BootPatchOptions]; `downloaded`
         * selects the variant used for a remote image (`downloadBoot` vs `installBoot`).
         */
        @JvmStatic
        external fun nativeInstallBootCommand(optionsJson: String, downloaded: Boolean): String

        /** Run a built command, streaming internally, and return `{code, err, showReboot}`. */
        @JvmStatic
        external fun nativeFlash(command: String, showReboot: Boolean): String

        data class BootConfig(
            val allowShell: Boolean = false,
            val spoofRelease: String = "",
            val spoofVersion: String = "",
        )

        fun getBootConfig(): BootConfig {
            val json = JSONObject(nativeBootConfigJson())
            return BootConfig(
                allowShell = json.optBoolean("allow_shell", false),
                spoofRelease = json.optString("spoof_release", ""),
                spoofVersion = json.optString("spoof_version", ""),
            )
        }

        fun getCurrentKmi(): String = nativeCurrentKmi()

        fun getSupportedKmis(): List<String> = nativeSupportedKmisJson().toStringList()

        fun getAvailablePartitions(): List<String> = nativeAvailablePartitionsJson().toStringList()

        fun isAbDevice(): Boolean = nativeIsAbDevice()

        fun getDefaultPartition(): String = nativeDefaultPartition()

        fun getSlotSuffix(ota: Boolean): String = nativeSlotSuffix(ota)

        /** Build the command for a local patch; feed the result to [flash]. */
        fun installBootCommand(options: BootPatchOptions): String =
            nativeInstallBootCommand(options.toJson(), false)

        /** Build the command for a downloaded image; feed the result to [flash]. */
        fun downloadBootCommand(options: BootPatchOptions): String =
            nativeInstallBootCommand(options.toJson(), true)

        /** Streamed flashing with the same result shape as `KsuCli.FlashResult`. */
        fun flash(command: String, showReboot: Boolean = false): FlashResult {
            val json = JSONObject(nativeFlash(command, showReboot))
            return FlashResult(
                code = json.optInt("code", -1),
                err = json.optString("err", ""),
                showReboot = json.optBoolean("show_reboot", false),
            )
        }

        /** Options for `boot-patch`, serialised field for field to Rust's `BootPatchOptions`. */
        data class BootPatchOptions(
            val boot: String? = null,
            val allowShell: Boolean = false,
            val enableAdb: Boolean = false,
            val forceBackup: Boolean = false,
            val ota: Boolean = false,
            val spoofRelease: String = "",
            val spoofVersion: String = "",
            val lkmPath: String? = null,
            val kmi: String? = null,
            val kmiOverride: String? = null,
            val partition: String? = null,
            val outputDir: String = "",
        ) {
            fun toJson(): String {
                val json = JSONObject()
                boot?.let { json.put("boot", it) }
                json.put("allow_shell", allowShell)
                json.put("enable_adb", enableAdb)
                json.put("force_backup", forceBackup)
                json.put("ota", ota)
                json.put("spoof_release", spoofRelease)
                json.put("spoof_version", spoofVersion)
                json.put(
                    "lkm",
                    when {
                        lkmPath != null -> JSONObject().put("path", lkmPath)
                        kmi != null -> JSONObject().put("kmi", kmi)
                        else -> "none"
                    },
                )
                kmiOverride?.let { json.put("kmi_override", it) }
                partition?.let { json.put("partition", it) }
                json.put("output_dir", outputDir)
                return json.toString()
            }
        }

        /** Same three fields as `KsuCli.FlashResult`. */
        data class FlashResult(val code: Int, val err: String, val showReboot: Boolean) {
            val isSuccess: Boolean get() = code == 0
        }

        // ---- sepolicy / profiles -------------------------------------------------------

        /**
         * A null rule set is valid without asking the daemon, exactly like
         * `KsuCli.isSepolicyValid`: no command runs and the answer is `true`.
         */
        fun isSepolicyValid(rules: String?): Boolean =
            if (rules == null) true else nativeIsSepolicyValid(rules)

        @JvmStatic
        external fun nativeIsSepolicyValid(rules: String): Boolean

        @JvmStatic
        external fun nativeGetSepolicy(packageName: String): String

        @JvmStatic
        external fun nativeSetSepolicy(packageName: String, rules: String): Boolean

        @JvmStatic
        external fun nativeListProfileTemplatesJson(): String

        @JvmStatic
        external fun nativeGetProfileTemplate(id: String): String

        @JvmStatic
        external fun nativeSetProfileTemplate(id: String, template: String): Boolean

        @JvmStatic
        external fun nativeDeleteProfileTemplate(id: String): Boolean

        fun getSepolicy(packageName: String): String = nativeGetSepolicy(packageName)

        fun setSepolicy(packageName: String, rules: String): Boolean =
            nativeSetSepolicy(packageName, rules)

        fun listAppProfileTemplates(): List<String> =
            nativeListProfileTemplatesJson().toStringList()

        fun getAppProfileTemplate(id: String): String = nativeGetProfileTemplate(id)

        fun setAppProfileTemplate(id: String, template: String): Boolean =
            nativeSetProfileTemplate(id, template)

        fun deleteAppProfileTemplate(id: String): Boolean = nativeDeleteProfileTemplate(id)

        // ---- SuSFS ---------------------------------------------------------------------

        @JvmStatic
        external fun nativeSusfsStatus(): String

        @JvmStatic
        external fun nativeSusfsVersion(): String

        @JvmStatic
        external fun nativeSusfsFeatures(): String

        @JvmStatic
        external fun nativeSpoofKernelUname(release: String, version: String): Boolean

        fun getSuSFSStatus(): String = nativeSusfsStatus()

        fun getSuSFSVersion(): String = nativeSusfsVersion()

        fun getSuSFSFeatures(): String = nativeSusfsFeatures()

        fun spoofKernelUname(release: String, version: String): Boolean =
            nativeSpoofKernelUname(release, version)

        /** Kernel supports SuSFS; retries like `rememberSuSFSStatus` did while root was coming up. */
        fun isSuSFSEnabled(): Boolean {
            repeat(4) { attempt ->
                val out = runCatching { nativeSusfsStatus().trim() }.getOrElse { "" }
                if (out.isNotEmpty()) return out.equals("true", ignoreCase = true)
                if (attempt < 3) Thread.sleep(300L)
            }
            return false
        }

        // ---- umount --------------------------------------------------------------------

        @JvmStatic
        external fun nativeAddUmountPath(path: String, flags: Long): Boolean

        @JvmStatic
        external fun nativeRemoveUmountPath(path: String): Boolean

        @JvmStatic
        external fun nativeListUmountPaths(): String

        @JvmStatic
        external fun nativeClearCustomUmountPaths(): Boolean

        @JvmStatic
        external fun nativeSaveUmountConfig(): Boolean

        @JvmStatic
        external fun nativeApplyUmountConfig(): Boolean

        fun addUmountPath(path: String, flags: Int): Boolean =
            nativeAddUmountPath(path, flags.toLong())

        fun removeUmountPath(path: String): Boolean = nativeRemoveUmountPath(path)

        fun listUmountPaths(): String = runCatching { nativeListUmountPaths() }.getOrDefault("")

        fun clearCustomUmountPaths(): Boolean = nativeClearCustomUmountPaths()

        fun saveUmountConfig(): Boolean = nativeSaveUmountConfig()

        fun applyUmountConfigToKernel(): Boolean = nativeApplyUmountConfig()

        // ---- dynamic manager -----------------------------------------------------------

        @JvmStatic
        external fun nativeDynamicManagerJson(): String

        @JvmStatic
        external fun nativeSetDynamicManagerApk(apkPath: String): Boolean

        @JvmStatic
        external fun nativeClearDynamicManager(): Boolean

        data class DynamicManagerConfig(val size: Int, val hash: String)

        fun getDynamicManagerConfig(): DynamicManagerConfig? {
            // The bridge answers the JSON literal `null` when nothing is configured.
            val raw = nativeDynamicManagerJson().trim()
            if (raw.isEmpty() || raw == "null") return null
            val json = runCatching { JSONObject(raw) }.getOrNull() ?: return null
            val size = json.optInt("size", 0)
            val hash = json.optString("hash", "")
            return if (size > 0 && hash.length == 64) DynamicManagerConfig(size, hash) else null
        }

        fun setDynamicManagerApk(apkPath: String): Boolean = nativeSetDynamicManagerApk(apkPath)

        fun clearDynamicManager(): Boolean = nativeClearDynamicManager()

        // ---- system --------------------------------------------------------------------

        @JvmStatic
        external fun nativeReboot(reason: String): Boolean

        @JvmStatic
        external fun nativeHasMagisk(): Boolean

        @JvmStatic
        external fun nativeReadTextFileJson(path: String): String

        @JvmStatic
        external fun nativeForceStopApp(packageName: String, userId: Long): Boolean

        @JvmStatic
        external fun nativeLaunchApp(packageName: String, userId: Long): Boolean

        @JvmStatic
        external fun nativeRestartApp(packageName: String, userId: Long): Boolean

        fun reboot(reason: String = ""): Boolean = nativeReboot(reason)

        fun hasMagisk(): Boolean = nativeHasMagisk()

        fun streamFile(path: String): List<String> = nativeReadTextFileJson(path).toStringList()

        fun forceStopApp(packageName: String, userId: Int? = null): Boolean =
            nativeForceStopApp(packageName, userId?.toLong() ?: -1L)

        fun launchApp(packageName: String, userId: Int? = null): Boolean =
            nativeLaunchApp(packageName, userId?.toLong() ?: -1L)

        fun restartApp(packageName: String, userId: Int? = null): Boolean =
            nativeRestartApp(packageName, userId?.toLong() ?: -1L)
    }
}

/** JSON array string → list of strings, empty for anything unexpected. */
private fun String.toStringList(): List<String> = runCatching {
    val array = JSONArray(this)
    buildList(array.length()) {
        for (index in 0 until array.length()) add(array.getString(index))
    }
}.getOrDefault(emptyList())

/** `JSONObject` → map, keeping numbers as `Number` so callers can cast like before. */
private fun JSONObject.toMap(): Map<String, Any?> {
    val map = LinkedHashMap<String, Any?>(length())
    for (key in keys()) {
        map[key] = when (val value = get(key)) {
            JSONObject.NULL -> null
            is JSONObject -> value.toMap()
            is JSONArray -> List(value.length()) { value.opt(it) }
            else -> value
        }
    }
    return map
}

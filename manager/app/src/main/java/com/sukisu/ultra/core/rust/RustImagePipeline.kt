package com.sukisu.ultra.core.rust

import android.util.Log
import com.sukisu.ultra.core.tasks.ProbeResult
import org.json.JSONObject
import java.io.File
import java.util.function.Consumer

/**
 * Kotlin side of the Rust image pipeline (`ksu-manager-core::extract`).
 *
 * It replaces `DataSourceChannel` + `ExtractImage` + `Payload` + `BootKernelVersion.parseKmi*`:
 * the range channel (file or HTTP), the ZIP reader, the OTA payload parser and the boot-image KMI
 * probe all live in Rust now. The console lines still arrive live through a
 * [java.util.function.Consumer], so the flashing log renders exactly as before.
 *
 * A build without `libksu_manager_rust.so` reports [isAvailable] `false`; every caller then keeps
 * using the Kotlin implementation, so nothing breaks when the library is not packaged.
 *
 * The native library is built with cargo-ndk (see `manager/rust/README.md`) and placed in
 * `src/main/jniLibs/<abi>/libksu_manager_rust.so`.
 */
object RustImagePipeline {

    private const val TAG = "RustImagePipeline"

    init {
        try {
            System.loadLibrary("ksu_manager_rust")
        } catch (err: UnsatisfiedLinkError) {
            Log.e(TAG, "Rust core is not available in this build", err)
        }
    }

    /**
     * True when the native library loaded.
     *
     * Unlike `RustKsuCli.isAvailable` this does not need a root shell: extracting a boot image
     * touches files and the network only, and works on a device without root.
     */
    val isAvailable: Boolean
        get() = runCatching { nativePipelineReady() }.getOrDefault(false)

    @JvmStatic
    external fun nativePipelineReady(): Boolean

    @JvmStatic
    external fun nativeProbe(
        source: String,
        isUrl: Boolean,
        withKmi: Boolean,
        onProgress: Consumer<String>,
    ): String

    @JvmStatic
    external fun nativeExtract(
        source: String,
        isUrl: Boolean,
        target: String,
        outPath: String,
        asPayload: Boolean,
        onConsole: Consumer<String>,
    )

    @JvmStatic
    external fun nativeReadMagic(source: String, isUrl: Boolean): String

    @JvmStatic
    external fun nativeBootKmi(path: String): String?

    /**
     * Probe an OTA package, a factory image or a raw `payload.bin`.
     *
     * [source] is a URL when [isUrl], otherwise a local path. [onProgress] receives the same
     * "- Analyzing boot partition n/m" lines the Kotlin probe produced.
     */
    fun probe(
        source: String,
        isUrl: Boolean,
        withKmi: Boolean,
        onProgress: Consumer<String>,
    ): ProbeResult {
        val json = JSONObject(nativeProbe(source, isUrl, withKmi, onProgress))
        val array = json.optJSONArray("partitions")
        val partitions = if (array == null) {
            emptyList()
        } else {
            List(array.length()) { index -> array.getString(index) }
        }
        val kmi = if (json.isNull("kmi")) null else json.optString("kmi").takeIf { it.isNotEmpty() }
        return ProbeResult(partitions = partitions, kmi = kmi)
    }

    /**
     * Extract [target] (`boot`, `init_boot`, `vendor_boot`) from [source] into [outFile].
     *
     * [asPayload] selects the raw `payload.bin` path; otherwise the archive is treated as an OTA
     * package or a factory image, which is what the magic byte decided.
     *
     * @throws IllegalStateException with the message the core produced, like every other
     *   `RustKsuCli` call, so the caller's `catch (e: Exception)` shows the same text.
     */
    fun extract(
        source: String,
        isUrl: Boolean,
        target: String,
        outFile: File,
        asPayload: Boolean,
        onConsole: Consumer<String>,
    ) {
        nativeExtract(
            source,
            isUrl,
            target,
            outFile.absolutePath,
            asPayload,
            onConsole,
        )
    }

    /** The first four bytes of the payload as text; `CrAU` marks an OTA payload. */
    fun readMagic(source: String, isUrl: Boolean): String = nativeReadMagic(source, isUrl)

    /** The KMI of a local boot image, or `null` when it cannot be determined. */
    fun bootKmi(file: File): String? = nativeBootKmi(file.absolutePath)?.takeIf { it.isNotEmpty() }
}

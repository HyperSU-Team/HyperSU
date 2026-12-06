package com.sukisu.ultra.core.rust

import android.util.Log

/**
 * Kotlin side of the Rust wallpaper contrast policy (`ksu-manager-core::wallpaper`).
 *
 * The policy's arithmetic - compositing the black mask over the worst-case white wallpaper, the
 * WCAG luminance of each background and foreground, and the 16-step search for the smallest usable
 * mask - runs in Rust. Compose stays here: the caller turns its `ColorScheme` into the channel
 * array [guardedDim] expects, and draws with the answer.
 *
 * A build without `libksu_manager_rust.so` reports [isAvailable] `false`; the caller then keeps
 * the Kotlin implementation, so the theme renders exactly as before.
 *
 * The native library is built with cargo-ndk (see `manager/rust/README.md`) and placed in
 * `src/main/jniLibs/<abi>/libksu_manager_rust.so`.
 */
object RustWallpaper {

    private const val TAG = "RustWallpaper"

    init {
        try {
            System.loadLibrary("ksu_manager_rust")
        } catch (err: UnsatisfiedLinkError) {
            Log.e(TAG, "Rust core is not available in this build", err)
        }
    }

    /** True when the native library loaded. */
    val isAvailable: Boolean
        get() = runCatching { nativeReady() }.getOrDefault(false)

    @JvmStatic
    external fun nativeReady(): Boolean

    /**
     * `guardedDim`: the mask dim that reaches WCAG AA, or `NaN` when no dim can.
     *
     * [channels] is 17 floats: `(r, g, b, a)` of `surface`, `(r, g, b, a)` of
     * `surfaceContainer`, then `(r, g, b)` of `onBackground`, `onSurface` and
     * `onSurfaceVariant`, exactly as Compose stores them.
     */
    @JvmStatic
    external fun nativeGuardedDim(requested: Float, channels: FloatArray): Float

    /** `useLightContent`; a `null` [effectiveLuminance] is passed as `NaN`, meaning "unknown". */
    @JvmStatic
    external fun nativeChooseLightContent(darkTheme: Boolean, effectiveLuminance: Float): Boolean

    /** [nativeGuardedDim], with the `NaN` sentinel mapped back to `null`. */
    fun guardedDim(requested: Float, channels: FloatArray): Float? =
        nativeGuardedDim(requested, channels).takeUnless { it.isNaN() }

    /** Whether content should use the dark-theme neutral colours. */
    fun chooseLightContent(darkTheme: Boolean, effectiveLuminance: Float?): Boolean =
        nativeChooseLightContent(darkTheme, effectiveLuminance ?: Float.NaN)
}

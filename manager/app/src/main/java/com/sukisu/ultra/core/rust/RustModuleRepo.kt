package com.sukisu.ultra.core.rust

import android.util.Log
import com.sukisu.ultra.data.model.Author
import com.sukisu.ultra.data.model.RepoModule
import com.sukisu.ultra.ui.util.module.ModuleDetail
import com.sukisu.ultra.ui.util.module.ReleaseAssetInfo
import com.sukisu.ultra.ui.util.module.ReleaseInfo
import org.json.JSONArray
import org.json.JSONObject

/**
 * Kotlin side of the Rust registry parsers (`ksu-manager-core::module_repo`).
 *
 * These replace the `org.json` walking in `ModuleRepoRepositoryImpl` and `ModuleRepoApi`: the
 * documents are handed over as text and come back as the same models those files built, so a
 * caller switches over by calling this object instead of parsing. The HTTP requests,
 * `isNetworkAvailable` and the registry paths stay on the Kotlin side.
 *
 * A build without `libksu_manager_rust.so` reports [isAvailable] `false`; the callers then keep
 * their own parsing, so nothing breaks when the library is not packaged.
 *
 * The native library is built with cargo-ndk (see `manager/rust/README.md`) and placed in
 * `src/main/jniLibs/<abi>/libksu_manager_rust.so`.
 */
object RustModuleRepo {

    private const val TAG = "RustModuleRepo"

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

    @JvmStatic
    external fun nativeParseModuleList(body: String): String

    @JvmStatic
    external fun nativeParseIndexPath(body: String, fallback: String): String

    @JvmStatic
    external fun nativeParseModuleDetail(body: String, url: String): String?

    @JvmStatic
    external fun nativeParseReleaseDescriptionHtml(body: String, latestTag: String): String?

    @JvmStatic
    external fun nativeParseReadmePath(body: String): String?

    @JvmStatic
    external fun nativeSanitizeVersionString(version: String): String

    /**
     * The module list document parsed into [RepoModule]s.
     *
     * @throws IllegalStateException with `Registry document has no modules` when the document has
     *   no `modules` array, the same text the Kotlin parser threw, so the repository's
     *   `runCatching` reports what it used to.
     */
    fun parseModuleList(body: String): List<RepoModule> {
        val array = JSONArray(nativeParseModuleList(body))
        return buildList(array.length()) {
            for (index in 0 until array.length()) {
                add(array.getJSONObject(index).toRepoModule())
            }
        }
    }

    /** The list document's path, as named by the index; [fallback] when it names none. */
    fun parseIndexPath(body: String, fallback: String): String =
        nativeParseIndexPath(body, fallback)

    /** The detail document, or `null` when it cannot be parsed. */
    fun parseModuleDetail(body: String, url: String): ModuleDetail? {
        val raw = nativeParseModuleDetail(body, url) ?: return null
        val json = JSONObject(raw)
        val releasesArray = json.optJSONArray("releases")
        val releases = if (releasesArray == null) {
            emptyList()
        } else {
            List(releasesArray.length()) { index ->
                releasesArray.getJSONObject(index).toReleaseInfo()
            }
        }
        return ModuleDetail(
            // The document carries a path to the readme, fetched separately by the screen.
            readme = "",
            readmeHtml = "",
            latestTag = json.getString("latestTag"),
            latestTime = json.getString("latestTime"),
            latestAssetName = json.optNullableString("latestAssetName"),
            latestAssetUrl = json.optNullableString("latestAssetUrl"),
            releases = releases,
            homepageUrl = json.getString("homepageUrl"),
            sourceUrl = json.getString("sourceUrl"),
            url = json.getString("url"),
        )
    }

    /** The changelog HTML of [latestTag], or the first non-blank one; `null` when there is none. */
    fun parseReleaseDescriptionHtml(body: String, latestTag: String): String? =
        nativeParseReleaseDescriptionHtml(body, latestTag)

    /** The readme path the detail document names, or `null` when it names none. */
    fun parseReadmePath(body: String): String? = nativeParseReadmePath(body)

    /** `sanitizeVersionString`: every character outside `[A-Za-z0-9._-]` becomes `_`. */
    fun sanitizeVersionString(version: String): String = nativeSanitizeVersionString(version)
}

private fun JSONObject.toRepoModule(): RepoModule {
    val authorArray = getJSONArray("authorList")
    val authorList = List(authorArray.length()) { index ->
        val author = authorArray.getJSONObject(index)
        Author(name = author.getString("name"), link = author.getString("link"))
    }
    return RepoModule(
        moduleId = getString("moduleId"),
        moduleName = getString("moduleName"),
        authors = getString("authors"),
        authorList = authorList,
        summary = getString("summary"),
        metamodule = getBoolean("metamodule"),
        zygisk = getBoolean("zygisk"),
        stargazerCount = getInt("stargazerCount"),
        updatedAt = getString("updatedAt"),
        createdAt = getString("createdAt"),
        latestRelease = getString("latestRelease"),
        latestReleaseTime = getString("latestReleaseTime"),
        latestVersionCode = getLong("latestVersionCode"),
        // The list document no longer carries a download URL; the detail document fills it in.
        latestAsset = null,
    )
}

private fun JSONObject.toReleaseInfo(): ReleaseInfo {
    val assetArray = getJSONArray("assets")
    val assets = List(assetArray.length()) { index ->
        val asset = assetArray.getJSONObject(index)
        ReleaseAssetInfo(
            name = asset.getString("name"),
            downloadUrl = asset.getString("downloadUrl"),
            size = asset.getLong("size"),
            downloadCount = asset.getInt("downloadCount"),
        )
    }
    return ReleaseInfo(
        name = getString("name"),
        tagName = getString("tagName"),
        publishedAt = getString("publishedAt"),
        descriptionHTML = getString("descriptionHTML"),
        assets = assets,
    )
}

private fun JSONObject.optNullableString(key: String): String? =
    if (isNull(key)) null else getString(key)

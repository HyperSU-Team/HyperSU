package com.sukisu.ultra.ui.viewmodel

import android.content.pm.ApplicationInfo
import android.content.pm.PackageInfo
import androidx.lifecycle.SavedStateHandle
import com.sukisu.ultra.data.model.AppInfo
import com.sukisu.ultra.data.repository.SuperUserRepository
import com.sukisu.ultra.ksuApp
import com.sukisu.ultra.ui.component.SearchStatus
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.setMain
import kotlinx.coroutines.withTimeout
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Test

private const val SEARCH_TEXT_KEY = "superuser_search_text"

private class FakeSuperUserRepository(private val apps: List<AppInfo>) : SuperUserRepository {
    override suspend fun getAppList(): Result<Pair<List<AppInfo>, List<Int>>> =
        Result.success(apps to emptyList())

    override suspend fun refreshProfiles(currentApps: List<AppInfo>): Result<List<AppInfo>> =
        Result.success(currentApps)
}

private fun app(label: String, packageName: String, uid: Int): AppInfo {
    val applicationInfo = ApplicationInfo().apply {
        this.uid = uid
        flags = 0
    }
    val packageInfo = PackageInfo().apply {
        this.packageName = packageName
        this.applicationInfo = applicationInfo
        firstInstallTime = 0L
    }
    return AppInfo(label = label, packageInfo = packageInfo, profile = null)
}

class SuperUserViewModelSearchStateTest {

    private val apps = listOf(
        app(label = "Alpha", packageName = "com.test.alpha", uid = 10_001),
        app(label = "Beta", packageName = "com.test.beta", uid = 10_002),
    )

    @Before
    fun setUp() {
        Dispatchers.setMain(Dispatchers.Unconfined)
        // The application is only asked for its own package name here; the stub answers null.
        ksuApp = com.sukisu.ultra.KernelSUApplication()
    }

    @After
    fun tearDown() {
        Dispatchers.resetMain()
    }

    private fun viewModel(handle: SavedStateHandle): SuperUserViewModel = SuperUserViewModel(
        savedStateHandle = handle,
        repo = FakeSuperUserRepository(apps),
        settingsRepo = fakeSettingsRepository(),
        // The kernel is not there on the JVM.
        uidShouldUmount = { false },
    )

    @Test
    fun restoresSearchTextIntoStateAndFiltering() = runBlocking {
        val viewModel = viewModel(SavedStateHandle(mapOf(SEARCH_TEXT_KEY to "alpha")))

        assertEquals("alpha", viewModel.uiState.value.searchStatus.searchText)

        viewModel.initializePreferences()
        viewModel.loadAppList(force = true)
        val state = withTimeout(5_000) {
            viewModel.uiState.first { it.groupedApps.isNotEmpty() && it.searchResults.isNotEmpty() }
        }

        assertEquals("alpha", state.searchStatus.searchText)
        assertEquals(
            listOf("Alpha"),
            state.searchResults.flatMap { group -> group.apps.map { it.label } },
        )
        assertEquals(SearchStatus.ResultStatus.SHOW, state.searchStatus.resultStatus)
    }

    @Test
    fun updateSearchStatusWritesBackIntoSavedStateHandle() {
        val handle = SavedStateHandle()
        val viewModel = viewModel(handle)
        viewModel.updateSearchStatus(viewModel.uiState.value.searchStatus.copy(searchText = "beta"))

        assertEquals("beta", handle.get<String>(SEARCH_TEXT_KEY))
        assertEquals("beta", rebuilt(handle).uiState.value.searchStatus.searchText)
    }

    @Test
    fun leavingThePageClearsTheSavedSearchText() {
        val handle = SavedStateHandle()
        val viewModel = viewModel(handle)
        viewModel.updateSearchText("beta")

        // The exact path SuperUserScreen takes when the page is no longer the current one.
        viewModel.updateSearchStatus(
            viewModel.uiState.value.searchStatus.copy(
                searchText = "",
                current = SearchStatus.Status.COLLAPSED,
            ),
        )

        assertEquals("", handle.get<String>(SEARCH_TEXT_KEY))
        assertEquals("", rebuilt(handle).uiState.value.searchStatus.searchText)
    }

    /** A new instance over the same handle: what the framework does after the process is killed. */
    private fun rebuilt(handle: SavedStateHandle) = viewModel(handle)
}

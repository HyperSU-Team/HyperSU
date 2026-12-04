package com.sukisu.ultra.ui.viewmodel

import androidx.lifecycle.SavedStateHandle
import com.sukisu.ultra.data.model.RepoModule
import com.sukisu.ultra.data.repository.ModuleRepoRepository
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

private const val SEARCH_TEXT_KEY = "module_repo_search_text"

private class FakeModuleRepoRepository(private val modules: List<RepoModule>) : ModuleRepoRepository {
    override suspend fun fetchModules(): Result<List<RepoModule>> = Result.success(modules)
}

private fun repoModule(moduleId: String, moduleName: String): RepoModule = RepoModule(
    moduleId = moduleId,
    moduleName = moduleName,
    authors = "author",
    authorList = emptyList(),
    summary = "summary",
    metamodule = false,
    stargazerCount = 0,
    updatedAt = "2026-01-01",
    createdAt = "2026-01-01",
    latestRelease = "v1",
    latestReleaseTime = "2026-01-01",
    latestVersionCode = 1L,
    latestAsset = null,
)

class ModuleRepoViewModelSearchStateTest {

    private val modules = listOf(repoModule("alpha_module", "Alpha"), repoModule("beta_module", "Beta"))

    @Before
    fun setUp() {
        Dispatchers.setMain(Dispatchers.Unconfined)
        // The view model asks the connectivity service in its constructor; the stubbed application
        // answers with no service at all, which is what an offline device looks like.
        ksuApp = com.sukisu.ultra.KernelSUApplication()
    }

    @After
    fun tearDown() {
        Dispatchers.resetMain()
    }

    private fun viewModel(handle: SavedStateHandle): ModuleRepoViewModel = ModuleRepoViewModel(
        savedStateHandle = handle,
        repo = FakeModuleRepoRepository(modules),
        settingsRepo = fakeSettingsRepository(),
    )

    @Test
    fun restoresSearchTextIntoStateAndFiltering() = runBlocking {
        val viewModel = viewModel(SavedStateHandle(mapOf(SEARCH_TEXT_KEY to "alpha")))

        assertEquals("alpha", viewModel.uiState.value.searchStatus.searchText)

        viewModel.refresh()
        val state = withTimeout(5_000) {
            viewModel.uiState.first { it.modules.isNotEmpty() && it.searchResults.isNotEmpty() }
        }

        assertEquals("alpha", state.searchStatus.searchText)
        assertEquals(listOf("alpha_module"), state.searchResults.map { it.moduleId })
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
    fun clearingTheSearchTextWritesEmptyBackSoARebuildDoesNotRestoreTheOldQuery() {
        val handle = SavedStateHandle()
        val viewModel = viewModel(handle)
        viewModel.updateSearchText("beta")
        // The clear button and BackHandler in SearchAppBar, and the route's own collapse path.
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

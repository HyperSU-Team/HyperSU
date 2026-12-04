package com.sukisu.ultra.ui.viewmodel

import androidx.lifecycle.SavedStateHandle
import com.sukisu.ultra.data.model.Module
import com.sukisu.ultra.data.model.ModuleUpdateInfo
import com.sukisu.ultra.data.repository.ModuleRepository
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

private const val SEARCH_TEXT_KEY = "module_search_text"

private class FakeModuleRepository(private val modules: List<Module>) : ModuleRepository {
    override suspend fun getModules(): Result<List<Module>> = Result.success(modules)
    override suspend fun checkUpdate(module: Module): Result<ModuleUpdateInfo> =
        Result.success(ModuleUpdateInfo.Empty)
}

private fun module(id: String, name: String): Module = Module(
    id = id,
    name = name,
    author = "author",
    version = "1.0",
    versionCode = 1L,
    description = "description",
    enabled = true,
    update = false,
    remove = false,
    updateJson = "",
    hasWebUi = false,
    hasActionScript = false,
    metamodule = false,
    actionIconPath = null,
    webUiIconPath = null,
)

class ModuleViewModelSearchStateTest {

    private val modules = listOf(module("alpha_module", "Alpha"), module("beta_module", "Beta"))

    @Before
    fun setUp() {
        Dispatchers.setMain(Dispatchers.Unconfined)
    }

    @After
    fun tearDown() {
        Dispatchers.resetMain()
    }

    private fun viewModel(handle: SavedStateHandle): ModuleViewModel = ModuleViewModel(
        savedStateHandle = handle,
        repo = FakeModuleRepository(modules),
        settingsRepo = fakeSettingsRepository(),
    )

    @Test
    fun restoresSearchTextIntoStateAndFiltering() = runBlocking {
        val viewModel = viewModel(SavedStateHandle(mapOf(SEARCH_TEXT_KEY to "alpha")))

        assertEquals("alpha", viewModel.uiState.value.searchStatus.searchText)

        viewModel.loadModuleList()
        val state = withTimeout(5_000) {
            viewModel.uiState.first { it.moduleList.isNotEmpty() && it.searchResults.isNotEmpty() }
        }

        assertEquals("alpha", state.searchStatus.searchText)
        assertEquals(listOf("alpha_module"), state.searchResults.map { it.id })
        assertEquals(SearchStatus.ResultStatus.SHOW, state.searchStatus.resultStatus)
    }

    @Test
    fun updateSearchStatusWritesBackIntoSavedStateHandle() {
        val handle = SavedStateHandle()
        val viewModel = viewModel(handle)
        // What SearchAppBar reports on every keystroke.
        viewModel.updateSearchStatus(viewModel.uiState.value.searchStatus.copy(searchText = "beta"))

        assertEquals("beta", handle.get<String>(SEARCH_TEXT_KEY))
        assertEquals("beta", rebuilt(handle).uiState.value.searchStatus.searchText)
    }

    @Test
    fun leavingThePageClearsTheSavedSearchText() {
        val handle = SavedStateHandle()
        val viewModel = viewModel(handle)
        viewModel.updateSearchText("beta")

        // The exact path ModuleScreen takes when the page is no longer the current one.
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

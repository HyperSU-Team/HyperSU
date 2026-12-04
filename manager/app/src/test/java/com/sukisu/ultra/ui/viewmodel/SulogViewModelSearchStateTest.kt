package com.sukisu.ultra.ui.viewmodel

import androidx.lifecycle.SavedStateHandle
import com.sukisu.ultra.ui.util.SulogFile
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

private const val SEARCH_TEXT_KEY = "sulog_search_text"

/**
 * The sulog screen restores its search field from the saved instance state; these cover the other
 * half of that contract - the view model has to come back with the same text, and write it back.
 */
class SulogViewModelSearchStateTest {

    private val logLines = listOf(
        "type=root_execve seq=1 comm=\"su_call\"",
        "type=sucompat seq=2 comm=\"shell\"",
    )

    @Before
    fun setUp() {
        Dispatchers.setMain(Dispatchers.Unconfined)
    }

    @After
    fun tearDown() {
        Dispatchers.resetMain()
    }

    private fun viewModel(handle: SavedStateHandle): SulogViewModel = SulogViewModel(
        savedStateHandle = handle,
        repo = fakeSettingsRepository(),
        listFiles = { listOf(SulogFile("sulog-2026-01-01.log", "/sulog-2026-01-01.log")) },
        readLines = { logLines },
    )

    @Test
    fun restoresSearchTextIntoStateAndFiltering() = runBlocking {
        val viewModel = viewModel(SavedStateHandle(mapOf(SEARCH_TEXT_KEY to "su_call")))

        assertEquals("su_call", viewModel.uiState.value.searchText)

        viewModel.refreshLatest()
        val state = withTimeout(5_000) {
            viewModel.uiState.first { it.visibleEntries.isNotEmpty() }
        }

        assertEquals("su_call", state.searchText)
        assertEquals(
            listOf("type=root_execve seq=1 comm=\"su_call\""),
            state.visibleEntries.map { it.rawLine },
        )
    }

    @Test
    fun setSearchTextWritesBackIntoSavedStateHandle() {
        val handle = SavedStateHandle()
        viewModel(handle).setSearchText("sucompat")

        assertEquals("sucompat", handle.get<String>(SEARCH_TEXT_KEY))
        assertEquals("sucompat", rebuilt(handle).uiState.value.searchText)
    }

    @Test
    fun clearingSearchTextWritesEmptyBackSoARebuildDoesNotRestoreTheOldQuery() {
        val handle = SavedStateHandle()
        val viewModel = viewModel(handle)
        viewModel.setSearchText("su_call")
        // What the clear button and BackHandler in SearchAppBar do.
        viewModel.setSearchText("")

        assertEquals("", handle.get<String>(SEARCH_TEXT_KEY))
        assertEquals("", rebuilt(handle).uiState.value.searchText)
    }

    /** A new instance over the same handle: what the framework does after the process is killed. */
    private fun rebuilt(handle: SavedStateHandle) = viewModel(handle)
}

package com.sukisu.ultra.ui.wear.screen.logs

import android.content.ClipData
import android.content.ClipboardManager
import android.widget.Toast.LENGTH_SHORT
import android.widget.Toast.makeText
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.Article
import androidx.compose.material.icons.rounded.Delete
import androidx.compose.material.icons.rounded.FilterAlt
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.SearchOff
import androidx.compose.material.icons.rounded.Warning
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.onLongClick
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.navigation3.runtime.EntryProviderScope
import androidx.navigation3.runtime.NavKey
import androidx.wear.compose.foundation.lazy.itemsIndexed
import androidx.wear.compose.foundation.lazy.rememberTransformingLazyColumnState
import androidx.wear.compose.material3.ButtonDefaults
import androidx.wear.compose.material3.CompactButton
import androidx.wear.compose.material3.CompactButtonDefaults
import androidx.wear.compose.material3.Icon
import androidx.wear.compose.material3.MaterialTheme
import androidx.wear.compose.material3.RadioButton
import androidx.wear.compose.material3.SurfaceTransformation
import androidx.wear.compose.material3.Text
import androidx.wear.compose.material3.TitleCard
import com.sukisu.ultra.R
import com.sukisu.ultra.domain.model.SulogEntry
import com.sukisu.ultra.domain.model.SulogEventFilter
import com.sukisu.ultra.domain.model.toSulogDisplayName
import com.sukisu.ultra.ui.screen.sulogEntryDescription
import com.sukisu.ultra.ui.screen.sulogEntryDetailText
import com.sukisu.ultra.ui.screen.sulogEntryStatus
import com.sukisu.ultra.ui.screen.sulogEntrySummaryTags
import com.sukisu.ultra.ui.screen.sulogEntryTitle
import com.sukisu.ultra.ui.screen.sulogFilterLabel
import com.sukisu.ultra.ui.util.ActivityResumeEffect
import com.sukisu.ultra.ui.viewmodel.SulogLoading
import com.sukisu.ultra.ui.viewmodel.SulogUiAction
import com.sukisu.ultra.ui.viewmodel.SulogUiEvent
import com.sukisu.ultra.ui.viewmodel.SulogUiState
import com.sukisu.ultra.ui.viewmodel.SulogViewModel
import com.sukisu.ultra.ui.wear.Navigator
import com.sukisu.ultra.ui.wear.OperationsPage
import com.sukisu.ultra.ui.wear.Route
import com.sukisu.ultra.ui.wear.component.ActionButton
import com.sukisu.ultra.ui.wear.component.AutoMarqueeText
import com.sukisu.ultra.ui.wear.component.Badge
import com.sukisu.ultra.ui.wear.component.EmptyState
import com.sukisu.ultra.ui.wear.component.ErrorDialog
import com.sukisu.ultra.ui.wear.component.IconAction
import com.sukisu.ultra.ui.wear.component.InfoCard
import com.sukisu.ultra.ui.wear.component.ModuleSwipeActions
import com.sukisu.ultra.ui.wear.component.PageHeader
import com.sukisu.ultra.ui.wear.component.RefreshItem
import com.sukisu.ultra.ui.wear.component.ScreenList
import com.sukisu.ultra.ui.wear.component.SearchPage
import com.sukisu.ultra.ui.wear.component.SectionHeader
import com.sukisu.ultra.ui.wear.component.isAtListStart
import com.sukisu.ultra.ui.wear.component.rememberConfirmDialog
import com.sukisu.ultra.ui.wear.component.settings.SettingsSwitchWidget
import com.sukisu.ultra.ui.wear.component.settings.lazySegmentedColumn
import com.sukisu.ultra.ui.wear.rememberSearchSubmission
import com.sukisu.ultra.wear.R as AppR
import org.koin.compose.viewmodel.koinActivityViewModel

/**
 * @author Hanhan_awa
 * @date 2026/10/1.
 */

private fun SulogUiState.isLogsBusy(loading: SulogLoading): Boolean = isEnabling || loading == SulogLoading.OPERATION

@Composable
fun LogEffects(navigator: Navigator, onError: (String?) -> Unit, onEnabled: () -> Unit) {
    val viewModel = koinActivityViewModel<SulogViewModel>()
    val context = LocalContext.current
    val operationFailed = stringResource(R.string.operation_failed)
    val visible = navigator.top == Route.Logs || navigator.top == Route.LogSearchResults || navigator.top == Route.LogOptions
    LaunchedEffect(viewModel) {
        onError(null)
        viewModel.events.collect { event ->
            when (event) {
                is SulogUiEvent.Error -> {
                    val message = event.message.ifBlank { operationFailed }
                    if (navigator.top == Route.LogOptions) {
                        makeText(context, message, LENGTH_SHORT).show()
                    } else {
                        onError(message)
                    }
                }

                SulogUiEvent.Enabled -> onEnabled()
            }
        }
    }
    var firstResume by remember(viewModel) { mutableStateOf(true) }
    ActivityResumeEffect(viewModel, visible) {
        if (firstResume) {
            firstResume = false
            viewModel.dispatch(if (visible) SulogUiAction.LoadPage else SulogUiAction.LoadInitialData)
        } else if (visible) {
            viewModel.dispatch(SulogUiAction.RefreshLatest)
        }
    }
}

@Composable
fun LogsPage(
    state: SulogUiState,
    onBack: () -> Unit,
    onEnable: () -> Unit,
    onOpenPanel: (() -> Unit)? = null,
    onEntry: (SulogEntry) -> Unit,
    error: String? = null,
    hasOperationsPanel: Boolean = false,
    onEditSearch: (() -> Unit)? = null,
    loading: SulogLoading = SulogLoading.NONE,
) {
    val pageLoading = state.isLoading || state.isEnabling || loading == SulogLoading.PAGE || loading == SulogLoading.OPERATION
    val refreshing = loading == SulogLoading.REFRESH && !pageLoading
    val statusMessage = when (state.sulogStatus) {
        "unsupported" -> R.string.sulog_unsupported_title
        "managed" -> R.string.feature_status_managed_summary
        "forced" -> R.string.feature_status_forced_summary
        else -> null
    }
    val failures = listOfNotNull(error, state.errorMessage).filter { it.isNotBlank() }.distinct()
    ErrorDialog(failures.takeIf { it.isNotEmpty() && !pageLoading && !refreshing }?.joinToString("\n"))
    val entryKeys = remember(state.visibleEntries, state.selectedFilePath) {
        val occurrences = mutableMapOf<String, Int>()
        state.visibleEntries.map { entry ->
            val occurrence = occurrences.getOrDefault(entry.rawLine, 0)
            occurrences[entry.rawLine] = occurrence + 1
            "${state.selectedFilePath}:${entry.rawLine}:$occurrence"
        }
    }
    val listState = rememberTransformingLazyColumnState()
    val previousEntries = remember(state.selectedFilePath, state.searchText, state.selectedFilters) { mutableStateOf(state.visibleEntries) }
    val followTop = previousEntries.value != state.visibleEntries && !pageLoading &&
        !listState.isScrollInProgress && listState.isAtListStart(with(LocalDensity.current) { 2.dp.roundToPx() })
    SideEffect {
        if (followTop) listState.requestScrollToItem(0)
        previousEntries.value = state.visibleEntries
    }
    ScreenList(
        pageTitle = stringResource(if (onEditSearch != null) R.string.sulog_search_placeholder else R.string.sulog),
        listState = listState,
        isLoading = pageLoading && onEditSearch == null,
        isBusy = state.isLogsBusy(loading),
        isRefreshing = refreshing || pageLoading && onEditSearch != null,
        onBack = onBack,
        onOpenPanel = onOpenPanel,
        panelLabel = stringResource(AppR.string.wear_operations),
        hasOperationsPanel = hasOperationsPanel,
    ) { spec ->
        if (onEditSearch != null) {
            item {
                ActionButton(
                    spec,
                    Icons.Rounded.Search,
                    state.searchText,
                    onEditSearch,
                    colors = ButtonDefaults.filledTonalButtonColors(),
                )
            }
        }
        if (pageLoading) return@ScreenList
        if (statusMessage != null) {
            item {
                InfoCard(spec, containerColor = MaterialTheme.colorScheme.errorContainer) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Icon(
                            Icons.Rounded.Warning,
                            null,
                            Modifier.size(ButtonDefaults.IconSize),
                            tint = MaterialTheme.colorScheme.onErrorContainer,
                        )
                        Text(
                            stringResource(statusMessage),
                            modifier = Modifier.weight(1f),
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onErrorContainer,
                        )
                    }
                }
            }
        }
        if (state.sulogStatus == "supported" && !state.isSulogEnabled) {
            item {
                InfoCard(
                    spec,
                    containerColor = MaterialTheme.colorScheme.errorContainer,
                    contentPadding = PaddingValues(horizontal = 10.dp, vertical = (ButtonDefaults.Height - CompactButtonDefaults.Height) / 2),
                ) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text(
                            stringResource(R.string.sulog_disabled_title),
                            modifier = Modifier.weight(1f),
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onErrorContainer,
                        )
                        CompactButton(
                            onClick = onEnable,
                            label = { AutoMarqueeText(stringResource(R.string.sulog_enable_action)) },
                            enabled = !state.isLoading && !state.isEnabling,
                            colors = ButtonDefaults.buttonColors(
                                containerColor = MaterialTheme.colorScheme.error,
                                contentColor = MaterialTheme.colorScheme.onError,
                            ),
                        )
                    }
                }
            }
        }
        if (state.visibleEntries.isNotEmpty() || failures.isEmpty()) {
            if (state.visibleEntries.isEmpty()) {
                item {
                    if (state.searchText.isNotBlank()) {
                        EmptyState(spec, Icons.Rounded.SearchOff, stringResource(R.string.search_no_any_match))
                    } else {
                        EmptyState(spec, Icons.AutoMirrored.Rounded.Article, stringResource(AppR.string.wear_no_logs))
                    }
                }
            }
            itemsIndexed(state.visibleEntries, key = { index, _ -> entryKeys[index] }) { _, entry ->
                val tags = sulogEntrySummaryTags(entry) + listOfNotNull(sulogEntryStatus(entry))
                val description = sulogEntryDescription(entry)?.takeIf { it.isNotBlank() }
                val timestamp = entry.timestampText?.takeIf { it.isNotBlank() }
                RefreshItem(spec) {
                    TitleCard(
                        onClick = { onEntry(entry) },
                        title = { Text(sulogEntryTitle(entry), style = MaterialTheme.typography.titleSmall, maxLines = 2, overflow = TextOverflow.Ellipsis) },
                        modifier = Modifier.fillMaxWidth().padding(vertical = 2.dp),
                        transformation = SurfaceTransformation(spec),
                        subtitle = tags.takeIf { it.isNotEmpty() }?.let { labels ->
                            {
                                FlowRow(horizontalArrangement = Arrangement.spacedBy(4.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                                    labels.forEach { label ->
                                        Badge(label, containerColor = MaterialTheme.colorScheme.primaryContainer, contentColor = MaterialTheme.colorScheme.onPrimaryContainer)
                                    }
                                }
                            }
                        },
                        content = if (description != null || timestamp != null) {
                            {
                                Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                                    description?.let {
                                        Text(it, style = MaterialTheme.typography.bodySmall, maxLines = 2, overflow = TextOverflow.Ellipsis)
                                    }
                                    timestamp?.let {
                                        Text(
                                            it,
                                            style = MaterialTheme.typography.bodyExtraSmall,
                                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                                        )
                                    }
                                }
                            }
                        } else {
                            null
                        },
                    )
                }
            }
        }
    }
}

@Composable
fun LogEntryPage(entry: SulogEntry?, onBack: () -> Unit) {
    val clipboard = LocalContext.current.getSystemService(ClipboardManager::class.java)
    ScreenList(onBack = onBack) { spec ->
        if (entry == null) {
            item { EmptyState(spec, Icons.AutoMirrored.Rounded.Article, stringResource(AppR.string.wear_no_logs)) }
            return@ScreenList
        }
        val details = sulogEntryDetailText(entry)
        item { PageHeader(spec, sulogEntryTitle(entry)) }
        item {
            val label = stringResource(android.R.string.copy)
            val copy: () -> Unit = { clipboard?.setPrimaryClip(ClipData.newPlainText(label, details.text)) }
            InfoCard(
                spec,
                modifier = Modifier.pointerInput(details) {
                    detectTapGestures(onLongPress = { copy() })
                }.semantics {
                    onLongClick(label) {
                        copy()
                        true
                    }
                },
            ) {
                Text(
                    details,
                    style = MaterialTheme.typography.bodySmall,
                    fontFamily = FontFamily.Monospace,
                )
            }
        }
    }
}

@Composable
fun LogOptionsPage(
    state: SulogUiState,
    onBack: () -> Unit,
    onSelectFile: (String) -> Unit,
    onToggleFilter: (SulogEventFilter) -> Unit,
    onClean: (String) -> Unit,
    loading: SulogLoading = SulogLoading.NONE,
) {
    var pendingPath by remember { mutableStateOf<String?>(null) }
    val listState = rememberTransformingLazyColumnState()
    val deleteLabel = stringResource(R.string.delete)
    val cleanDialog = rememberConfirmDialog(
        stringResource(R.string.sulog_clean_title),
        stringResource(R.string.confirm_delete),
        destructive = true,
        subject = state.files.firstOrNull { it.path == pendingPath }?.name?.toSulogDisplayName(),
        onConfirm = { pendingPath?.let(onClean) },
    )
    val selectedPath = state.currentFile?.path
    ScreenList(isLoading = loading == SulogLoading.OPERATION || loading == SulogLoading.PAGE, onBack = onBack, listState = listState) { spec ->
        item { PageHeader(spec, stringResource(R.string.sulog_filter_title)) }
        lazySegmentedColumn(
            SulogEventFilter.entries,
            { it: SulogEventFilter -> "filter-$it" },
            { filter ->
                SettingsSwitchWidget(
                    spec,
                    sulogFilterLabel(filter),
                    filter in state.selectedFilters,
                    { onToggleFilter(filter) },
                    icon = Icons.Rounded.FilterAlt,
                )
            },
        )
        if (state.files.isNotEmpty()) {
            item { SectionHeader(spec, stringResource(R.string.sulog_log_files)) }
            lazySegmentedColumn(state.files, { it.path }) { file ->
                ModuleSwipeActions(
                    spec,
                    listState.isScrollInProgress,
                    primary = IconAction(
                        Icons.Rounded.Delete,
                        deleteLabel,
                        {
                            pendingPath = file.path
                            cleanDialog.show()
                        },
                        destructive = true,
                    ),
                    content = {
                        RadioButton(
                            selected = file.path == selectedPath,
                            onSelect = { onSelectFile(file.path) },
                            modifier = Modifier.fillMaxWidth(),
                            label = { AutoMarqueeText(file.name.toSulogDisplayName()) },
                        )
                    },
                )
            }
        }
    }
}

internal fun EntryProviderScope<NavKey>.logEntries(navigator: Navigator, logError: String?, clearError: () -> Unit) {
    entry<Route.Logs> {
        val sulogViewModel = koinActivityViewModel<SulogViewModel>()
        val logs by sulogViewModel.uiState.collectAsStateWithLifecycle()
        LogsPage(
            state = logs,
            loading = sulogViewModel.loading.collectAsStateWithLifecycle().value,
            onBack = navigator::back,
            onEnable = {
                clearError()
                sulogViewModel.dispatch(SulogUiAction.Enable)
            },
            onOpenPanel = { navigator.open(Route.Operations(OperationsPage.Logs)) },
            onEntry = { navigator.open(Route.LogEntry(it.key)) },
            error = logError,
            hasOperationsPanel = true,
        )
    }
    entry<Route.LogOptions> {
        val sulogViewModel = koinActivityViewModel<SulogViewModel>()
        val logs by sulogViewModel.uiState.collectAsStateWithLifecycle()
        LogOptionsPage(
            state = logs,
            loading = sulogViewModel.loading.collectAsStateWithLifecycle().value,
            onBack = navigator::back,
            onSelectFile = {
                clearError()
                sulogViewModel.dispatch(SulogUiAction.SelectFile(it))
            },
            onToggleFilter = { sulogViewModel.dispatch(SulogUiAction.ToggleFilter(it)) },
            onClean = {
                clearError()
                sulogViewModel.dispatch(SulogUiAction.CleanPath(it))
            },
        )
    }
    entry<Route.LogEntry> { route ->
        val sulogViewModel = koinActivityViewModel<SulogViewModel>()
        val logs by sulogViewModel.uiState.collectAsStateWithLifecycle()
        LogEntryPage(logs.entries.firstOrNull { it.key == route.key }, navigator::back)
    }
    entry<Route.LogSearch> {
        val sulogViewModel = koinActivityViewModel<SulogViewModel>()
        val logs by sulogViewModel.uiState.collectAsStateWithLifecycle()
        key(navigator.searchInputVisit) {
            val submission = rememberSearchSubmission(navigator, Route.LogSearch)
            SearchPage(stringResource(R.string.sulog_search_placeholder), "sulog", logs.searchText, navigator::back, onAdvanced = { navigator.open(Route.LogOptions) }) {
                submission.submit(Route.LogSearchResults, it) { query ->
                    sulogViewModel.dispatch(SulogUiAction.Search(query))
                }
            }
        }
    }
    entry<Route.LogSearchResults>(clazzContentKey = { it.toString() }) {
        val sulogViewModel = koinActivityViewModel<SulogViewModel>()
        val logs by sulogViewModel.uiState.collectAsStateWithLifecycle()
        navigator.ClearSearchOnPop(Route.LogSearchResults) { sulogViewModel.dispatch(SulogUiAction.Search("")) }
        LogsPage(
            state = logs,
            loading = sulogViewModel.loading.collectAsStateWithLifecycle().value,
            onBack = navigator::back,
            onEnable = {
                clearError()
                sulogViewModel.dispatch(SulogUiAction.Enable)
            },
            onEntry = { navigator.open(Route.LogEntry(it.key)) },
            onEditSearch = { navigator.open(Route.LogSearch) },
            error = logError,
        )
    }
}

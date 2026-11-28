package com.sukisu.ultra.ui.screen.settings

import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Translate
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import com.sukisu.ultra.R
import com.sukisu.ultra.ui.component.folk.FolkScaffold
import com.sukisu.ultra.ui.component.folk.FolkSelectableRow
import com.sukisu.ultra.ui.component.folk.FolkSettingsDimens
import com.sukisu.ultra.ui.component.folk.FolkTitleStyle
import com.sukisu.ultra.ui.component.splicedLazyColumnGroup
import com.sukisu.ultra.ui.util.LocaleHelper

/**
 * The language chooser, in the FolkPatch design.
 *
 * A page rather than a dialog: the list is long enough that a sheet would have to scroll
 * anyway, and a page can show the whole choice at once. The entries are one continuous card
 * group of [FolkSelectableRow]s - the same radio rows the rest of the app uses for a
 * single choice - and "follow system" leads it with a translate glyph, because that entry has
 * no language of its own to name.
 *
 * Choosing goes through [LocaleHelper.setLanguage]; the activity is recreated behind the
 * [com.sukisu.ultra.ui.component.folk.FolkLanguageSwitch] cover, so the row that was tapped is
 * marked straight away rather than waiting for the new configuration to arrive.
 */
@Composable
fun LanguagePickerScreen(
    currentTag: String,
    onBack: () -> Unit,
    onSelected: (String) -> Unit,
) {
    var lastSelectedIndex by remember { mutableIntStateOf(-1) }
    LaunchedEffect(currentTag) { lastSelectedIndex = -1 }

    val systemLabel = stringResource(R.string.settings_language_system)
    val tags = remember { listOf(LocaleHelper.SYSTEM) + LocaleHelper.SUPPORTED_TAGS }
    val names = remember(systemLabel) {
        tags.map { if (it.isEmpty()) systemLabel else LocaleHelper.displayName(it) }
    }

    FolkScaffold(
        title = stringResource(R.string.settings_language),
        titleStyle = FolkTitleStyle.Inline,
        onBack = onBack,
    ) { innerPadding ->
        LazyColumn(
            // The top inset is applied as padding so the title stays put, while the bottom
            // clearance goes through contentPadding - applying both, plus the spacers this
            // page used to carry, is what left the empty band under the last row.
            modifier = Modifier
                .fillMaxSize()
                .padding(top = innerPadding.calculateTopPadding()),
            contentPadding = PaddingValues(
                start = FolkSettingsDimens.ScreenPadding,
                end = FolkSettingsDimens.ScreenPadding,
                top = FolkSettingsDimens.SectionTitleSpacing,
                bottom = innerPadding.calculateBottomPadding() + 16.dp,
            ),
        ) {
            splicedLazyColumnGroup(
                items = names,
                key = { index, _ -> tags[index] },
            ) { index, item ->
                val isSelected = if (lastSelectedIndex != -1) {
                    lastSelectedIndex == index
                } else {
                    tags[index].equals(currentTag, ignoreCase = true)
                }

                FolkSelectableRow(
                    title = item,
                    selected = isSelected,
                    onClick = {
                        lastSelectedIndex = index
                        onSelected(tags[index])
                    },
                    // Only "follow system" needs a glyph: it has no language of its own.
                    icon = if (index == 0) Icons.Filled.Translate else null,
                )
            }
        }
    }
}

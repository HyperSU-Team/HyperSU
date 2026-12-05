package com.sukisu.ultra.ui.screen.settings

import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.VisibilityOff
import androidx.compose.material.icons.outlined.Contrast
import androidx.compose.material3.SnackbarHostState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import com.sukisu.ultra.R
import com.sukisu.ultra.data.repository.SettingsRepositoryImpl
import com.sukisu.ultra.ui.component.folk.FolkChoicePreference
import com.sukisu.ultra.ui.component.folk.FolkSettingsSectionGroup
import com.sukisu.ultra.ui.component.folk.FolkSwitchPreference
import com.sukisu.ultra.ui.component.folk.FolkValuePreference
import com.sukisu.ultra.ui.theme.BackgroundConfig
import com.sukisu.ultra.ui.theme.ColorContrast
import kotlinx.coroutines.launch

/**
 * The palette's contrast level.
 *
 * The Grid layout's card arrangement used to be a row here as well. It is not a choice any more:
 * the cards are always drawn side by side, which is the arrangement FolkPatch uses and the one the
 * Grid layout was composed around, so a row that could only ever move away from it was a way to
 * get a worse screen rather than a preference.
 */
@Composable
fun AppearanceLayoutOptionsSection(
    snackBarHost: SnackbarHostState,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val repo = remember { SettingsRepositoryImpl() }

    var colorContrast by remember { mutableStateOf(repo.colorContrast) }

    val contrastLabels = ColorContrast.entries.map { entry ->
        entry to stringResource(
            when (entry) {
                ColorContrast.STANDARD -> R.string.color_contrast_standard
                ColorContrast.MEDIUM -> R.string.color_contrast_medium
                ColorContrast.HIGH -> R.string.color_contrast_high
            }
        )
    }

    FolkSettingsSectionGroup(title = stringResource(R.string.layout_options_section_title)) {
        item(key = "color_contrast") {
            val index = contrastLabels.indexOfFirst { it.first.name == colorContrast }.coerceAtLeast(0)
            // A list rather than a row that steps to the next entry on tap: the
            // user is choosing one of three named levels, and tapping through them
            // one at a time was the exact pattern this page replaced elsewhere.
            FolkChoicePreference(
                title = stringResource(R.string.color_contrast),
                summary = stringResource(R.string.color_contrast_summary),
                icon = Icons.Outlined.Contrast,
                options = contrastLabels.map { it.second },
                selectedIndex = index,
                onSelect = { picked ->
                    val next = contrastLabels[picked].first
                    colorContrast = next.name
                    repo.colorContrast = next.name
                    scope.launch {
                        snackBarHost.showSnackbar(context.getString(R.string.color_contrast_changed))
                    }
                },
            )
        }

        // The mode tag on the home status card. The Grid layout has its own switch next to the
        // Grid card's wallpaper settings; this one covers the card the other layouts draw, and
        // is what a theme's `isListWorkingCardModeHidden` restores.
        item(key = "list_card_hide_mode") {
            FolkSwitchPreference(
                title = stringResource(R.string.home_card_hide_mode),
                summary = stringResource(R.string.home_card_hide_mode_summary),
                icon = Icons.Filled.VisibilityOff,
                checked = BackgroundConfig.isListWorkingCardModeHidden,
                onCheckedChange = { hidden ->
                    BackgroundConfig.setListWorkingCardModeHiddenState(hidden)
                    BackgroundConfig.save(context)
                },
            )
        }
    }
}

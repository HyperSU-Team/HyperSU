package com.sukisu.ultra.ui.wear.screen.module

import android.app.LocaleManager
import android.content.Context
import android.os.Build
import android.os.LocaleList
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.core.app.LocaleManagerCompat
import androidx.core.os.LocaleListCompat
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.wear.compose.material3.ButtonDefaults
import androidx.wear.compose.material3.Icon
import androidx.wear.compose.material3.RadioButton
import androidx.wear.compose.material3.SurfaceTransformation
import androidx.wear.compose.material3.lazy.transformedHeight
import com.materialkolor.dynamiccolor.ColorSpec
import java.util.Locale
import com.sukisu.ultra.R
import com.sukisu.ultra.domain.Preference
import com.sukisu.ultra.domain.Preferences
import com.sukisu.ultra.domain.model.PaletteStyle
import com.sukisu.ultra.domain.model.availablePaletteStyles
import com.sukisu.ultra.domain.model.supportedAppLocales
import com.sukisu.ultra.domain.model.supportedColorSpecs
import com.sukisu.ultra.ui.util.colorSpecLabel
import com.sukisu.ultra.ui.util.paletteLabel
import com.sukisu.ultra.ui.util.settingTag
import com.sukisu.ultra.ui.viewmodel.PreferencesViewModel
import com.sukisu.ultra.ui.viewmodel.SettingsUiAction
import com.sukisu.ultra.ui.viewmodel.SettingsUiState
import com.sukisu.ultra.ui.wear.SelectionType
import com.sukisu.ultra.ui.wear.component.AutoMarqueeText
import com.sukisu.ultra.ui.wear.component.PageHeader
import com.sukisu.ultra.ui.wear.component.ScreenList
import com.sukisu.ultra.ui.wear.component.SectionHeader
import com.sukisu.ultra.ui.wear.component.settings.ChoicePage
import com.sukisu.ultra.ui.wear.component.settings.SettingsSwitchWidget
import com.sukisu.ultra.ui.wear.component.settings.lazySegmentedColumn
import com.sukisu.ultra.wear.R as AppR
import org.koin.compose.viewmodel.koinActivityViewModel

/**
 * @author Hanhan_awa
 * @date 2026/10/1.
 */

@Composable
fun SelectionPage(
    selection: SelectionType,
    state: SettingsUiState,
    onBack: () -> Unit,
    onAction: (SettingsUiAction) -> Unit,
) {
    val title = stringResource(selection.title)
    when (selection) {
        SelectionType.TimeDisplay -> WithPreferences { preferences, preferenceViewModel ->
            ChoicePage(
                title,
                Preference.TimeDisplay.options.map { it to timeDisplayLabel(it) },
                preferences.timeDisplay,
                onBack,
                extraContent = { spec ->
                    item {
                        SettingsSwitchWidget(
                            spec,
                            stringResource(AppR.string.wear_time_immersive),
                            preferences.immersiveTime,
                            { preferenceViewModel.set(Preference.ImmersiveTime, it) },
                            enabled = preferences.timeDisplay != "hidden",
                            icon = selection.icon,
                            secondaryLabel = stringResource(AppR.string.wear_time_immersive_summary),
                        )
                    }
                },
            ) { preferenceViewModel.set(Preference.TimeDisplay, it) }
        }

        SelectionType.Palette -> ChoicePage(
            title,
            state.dynamicColorSpec.availablePaletteStyles().map { it.name to paletteLabel(it) },
            state.dynamicPaletteStyle.name,
            onBack,
        ) { onAction(SettingsUiAction.SetDynamicPaletteStyle(PaletteStyle.valueOf(it))) }

        SelectionType.ColorSpec -> ChoicePage(
            title,
            supportedColorSpecs.map { it.name to colorSpecLabel(it) },
            state.dynamicColorSpec.name,
            onBack,
        ) { onAction(SettingsUiAction.SetDynamicColorSpec(ColorSpec.SpecVersion.valueOf(it))) }

        SelectionType.PickerMode -> WithPreferences { preferences, preferenceViewModel ->
            ChoicePage(
                title,
                Preference.Picker.options.map { it to pickerModeLabel(it) },
                preferences.picker,
                onBack,
                icon = selection.optionIcon,
            ) { preferenceViewModel.set(Preference.Picker, it) }
        }

        SelectionType.ScreenShape -> WithPreferences { preferences, preferenceViewModel ->
            ChoicePage(
                title,
                Preference.Shape.options.map { it to screenShapeLabel(it) },
                preferences.shape,
                onBack,
                icon = selection.optionIcon,
            ) { preferenceViewModel.set(Preference.Shape, it) }
        }

        SelectionType.LinkMode -> WithPreferences { preferences, preferenceViewModel ->
            ChoicePage(
                title,
                Preference.Link.options.map { it to linkModeLabel(it) },
                preferences.link,
                onBack,
                icon = selection.optionIcon,
            ) { preferenceViewModel.set(Preference.Link, it) }
        }

        SelectionType.Language -> {
            val context = LocalContext.current
            LocalConfiguration.current
            val system = LocaleManagerCompat.getSystemLocales(context)
            LanguagePage(title, state.currentAppLocale, (0 until system.size()).mapNotNull { system[it] }, onBack) { tag ->
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                    val localeManager = context.getSystemService(Context.LOCALE_SERVICE) as? LocaleManager
                    if (localeManager != null) {
                        localeManager.applicationLocales =
                            if (tag == "system") {
                                LocaleList.getEmptyLocaleList()
                            } else {
                                LocaleList.forLanguageTags(tag.replace('_', '-'))
                            }
                        onAction(SettingsUiAction.SetLanguage(tag))
                        return@LanguagePage
                    }
                }
                onAction(SettingsUiAction.SetLanguage(tag))
                onAction(SettingsUiAction.RestartActivity)
            }
        }

        SelectionType.SuCompat -> ChoicePage(
            title,
            (0..2).map { it.toString() to suCompatModeLabel(it) },
            state.suCompatMode.toString(),
            onBack,
            enabled = state.suStatus == "supported",
            icon = selection.optionIcon,
        ) { onAction(SettingsUiAction.SetSuCompatMode(it.toInt())) }
    }
}

@Composable
private fun WithPreferences(content: @Composable (Preferences, PreferencesViewModel) -> Unit) {
    val viewModel = koinActivityViewModel<PreferencesViewModel>()
    val preferences by viewModel.state.collectAsStateWithLifecycle()
    content(preferences, viewModel)
}

private fun recommendedLanguages(system: List<Locale>): List<Locale> = system.mapNotNull { preferred ->
    supportedAppLocales.firstOrNull { it == preferred }
        ?: supportedAppLocales.firstOrNull { it.language == preferred.language && it.country == preferred.country && LocaleListCompat.matchesLanguageAndScript(it, preferred) }
        ?: supportedAppLocales.firstOrNull { it.country.isEmpty() && LocaleListCompat.matchesLanguageAndScript(it, preferred) }
        ?: supportedAppLocales.firstOrNull { LocaleListCompat.matchesLanguageAndScript(it, preferred) }
}.distinct()

@Composable
private fun LanguagePage(title: String, selected: Locale?, system: List<Locale>, onBack: () -> Unit, onChoose: (String) -> Unit) {
    val recommended = remember(system) { recommendedLanguages(system) }
    val recommendedTitle = stringResource(AppR.string.wear_recommended_languages)
    val otherTitle = stringResource(AppR.string.wear_other_languages)
    val systemDefault = stringResource(R.string.language_system_default)
    val groups = remember(recommended, recommendedTitle, otherTitle, systemDefault) {
        listOf(
            recommendedTitle to (listOf(Locale.ROOT.settingTag() to systemDefault) + recommended.map { it.settingTag() to it.getDisplayName(it) }),
            otherTitle to (supportedAppLocales - recommended.toSet()).map { it.settingTag() to it.getDisplayName(it) }.sortedBy { it.second },
        )
    }
    val selectedTag = selected?.let { recommendedLanguages(listOf(it)).firstOrNull() ?: it }?.settingTag() ?: Locale.ROOT.settingTag()
    ScreenList(onBack = onBack) { spec ->
        item { PageHeader(spec, title) }
        groups.forEach { (heading, choices) ->
            if (choices.isNotEmpty()) {
                item { SectionHeader(spec, heading) }
                lazySegmentedColumn(choices, { it.first }) { (value, label) ->
                    RadioButton(
                        selected = value == selectedTag,
                        onSelect = { onChoose(value) },
                        modifier = Modifier.fillMaxWidth().transformedHeight(this, spec)
                            .minimumVerticalContentPadding(ButtonDefaults.minimumVerticalListContentPadding),
                        transformation = SurfaceTransformation(spec),
                        icon = { Icon(SelectionType.Language.icon, contentDescription = null) },
                        label = { AutoMarqueeText(label) },
                    )
                }
            }
        }
    }
}

@Composable
fun timeDisplayLabel(mode: String) = stringResource(
    when (mode) {
        "title" -> AppR.string.wear_time_mode_title
        "hidden" -> AppR.string.wear_time_mode_hidden
        else -> AppR.string.wear_time_mode_time
    },
)

@Composable
fun pickerModeLabel(mode: String) = stringResource(
    when (mode) {
        "builtin" -> AppR.string.wear_builtin_picker
        "system" -> AppR.string.wear_system_picker
        else -> AppR.string.wear_auto
    },
)

@Composable
fun screenShapeLabel(shape: String) = stringResource(
    when (shape) {
        "round" -> AppR.string.wear_shape_round
        "square" -> AppR.string.wear_shape_square
        else -> AppR.string.wear_auto
    },
)

@Composable
fun linkModeLabel(mode: String) = stringResource(
    when (mode) {
        "webview" -> AppR.string.wear_watch_webui
        "phone" -> AppR.string.wear_phone
        else -> AppR.string.wear_auto
    },
)

@Composable
fun suCompatModeLabel(mode: Int) = stringResource(
    when (mode) {
        1 -> R.string.settings_mode_disable_until_reboot
        2 -> R.string.settings_mode_disable_always
        else -> R.string.settings_mode_default
    },
)

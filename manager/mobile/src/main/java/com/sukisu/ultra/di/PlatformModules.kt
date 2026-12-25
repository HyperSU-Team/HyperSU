package com.sukisu.ultra.di

import com.sukisu.ultra.data.companion.BridgeIntents
import com.sukisu.ultra.data.companion.MobileBridgeIntents
import com.sukisu.ultra.data.settings.CardAppearanceSettings
import com.sukisu.ultra.data.settings.MobileCardAppearanceSettings
import com.sukisu.ultra.data.theme.MonetCompatColorSource
import com.sukisu.ultra.data.theme.ThemeRepository
import com.sukisu.ultra.domain.model.ManagerDevice
import com.sukisu.ultra.ui.activity.util.ThemeUtils
import com.sukisu.ultra.ui.theme.BackgroundManager
import com.sukisu.ultra.ui.theme.CardConfig
import com.sukisu.ultra.ui.theme.SharedThemeConfig
import com.sukisu.ultra.ui.theme.ThemeConfig
import com.sukisu.ultra.ui.util.Shortcut
import com.sukisu.ultra.ui.viewmodel.CompanionBridgeViewModel
import com.sukisu.ultra.ui.viewmodel.ScriptRunViewModel
import org.koin.core.module.dsl.singleOf
import org.koin.core.module.dsl.viewModel
import org.koin.core.module.dsl.viewModelOf
import org.koin.dsl.bind
import org.koin.dsl.module

private val platformCoreModule = module {
    single { ManagerDevice.MOBILE }
    singleOf(::MobileBridgeIntents) bind BridgeIntents::class
}

private val platformRepositoryModule = module {
    singleOf(::MonetCompatColorSource)
    single { ThemeRepository(get(), get<MonetCompatColorSource>()::seedColor) }
    single { ThemeConfig(get<ThemeRepository>().defaultSeedColor) } bind SharedThemeConfig::class
    singleOf(::CardConfig)
    singleOf(::BackgroundManager)
    singleOf(::MobileCardAppearanceSettings) bind CardAppearanceSettings::class
    singleOf(::ThemeUtils)
    singleOf(::Shortcut)
}

private val platformViewModelModule = module {
    viewModelOf(::CompanionBridgeViewModel)
    viewModel { parameters -> ScriptRunViewModel(parameters[0], get(), get(), get(), get(), get()) }
}

val platformModules = listOf(platformCoreModule, platformRepositoryModule, platformViewModelModule)

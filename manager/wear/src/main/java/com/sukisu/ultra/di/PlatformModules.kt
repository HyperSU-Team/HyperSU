package com.sukisu.ultra.di

import android.content.Intent
import com.sukisu.ultra.data.companion.BridgeIntents
import com.sukisu.ultra.data.file.FileRepository
import com.sukisu.ultra.data.network.LinkRepository
import com.sukisu.ultra.data.settings.PreferencesRepository
import com.sukisu.ultra.data.shortcut.ModuleShortcutRepository
import com.sukisu.ultra.data.theme.ThemeRepository
import com.sukisu.ultra.data.theme.resolveThemePrimaryColor
import com.sukisu.ultra.domain.GetPreferencesUseCase
import com.sukisu.ultra.domain.GetSearchHistoryUseCase
import com.sukisu.ultra.domain.OpenExternalLinkUseCase
import com.sukisu.ultra.domain.SaveSearchHistoryUseCase
import com.sukisu.ultra.domain.UpdatePreferenceUseCase
import com.sukisu.ultra.domain.model.ManagerDevice
import com.sukisu.ultra.domain.usecase.FindModuleUpdateSourceUseCase
import com.sukisu.ultra.domain.usecase.ResolveInstalledModuleIconUseCase
import com.sukisu.ultra.ui.MainActivity
import com.sukisu.ultra.ui.theme.SharedThemeConfig
import com.sukisu.ultra.ui.viewmodel.DownloadsViewModel
import com.sukisu.ultra.ui.viewmodel.FileViewModel
import com.sukisu.ultra.ui.viewmodel.LinkViewModel
import com.sukisu.ultra.ui.viewmodel.ModuleChangelogViewModel
import com.sukisu.ultra.ui.viewmodel.ModuleDownloadViewModel
import com.sukisu.ultra.ui.viewmodel.PreferencesViewModel
import com.sukisu.ultra.ui.viewmodel.SearchViewModel
import org.koin.android.ext.koin.androidApplication
import org.koin.core.module.dsl.factoryOf
import org.koin.core.module.dsl.singleOf
import org.koin.core.module.dsl.viewModel
import org.koin.core.module.dsl.viewModelOf
import org.koin.dsl.module

private val platformCoreModule = module {
    single { ManagerDevice.WEAR }
    single { BridgeIntents { context -> Intent(context, MainActivity::class.java) } }
}

private val platformRepositoryModule = module {
    single {
        val seedColor = androidApplication().resolveThemePrimaryColor()
        ThemeRepository(get()) { seedColor }
    }
    single { SharedThemeConfig(get<ThemeRepository>().defaultSeedColor) }
    singleOf(::ModuleShortcutRepository)
    singleOf(::FileRepository)
    singleOf(::LinkRepository)
    singleOf(::PreferencesRepository)
}

private val platformUseCaseModule = module {
    factoryOf(::FindModuleUpdateSourceUseCase)
    factoryOf(::OpenExternalLinkUseCase)
    factoryOf(::GetPreferencesUseCase)
    factoryOf(::UpdatePreferenceUseCase)
    factoryOf(::GetSearchHistoryUseCase)
    factoryOf(::SaveSearchHistoryUseCase)
    factoryOf(::ResolveInstalledModuleIconUseCase)
}

private val platformViewModelModule = module {
    viewModelOf(::DownloadsViewModel)
    viewModelOf(::FileViewModel)
    viewModelOf(::LinkViewModel)
    viewModelOf(::PreferencesViewModel)
    viewModelOf(::ModuleDownloadViewModel)
    viewModel { parameters -> SearchViewModel(parameters[0], get(), get()) }
    viewModel { parameters -> ModuleChangelogViewModel(parameters[0], parameters[1], get()) }
}

val platformModules = listOf(platformCoreModule, platformRepositoryModule, platformUseCaseModule, platformViewModelModule)

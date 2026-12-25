package com.sukisu.ultra.di

import coil.ImageLoader
import java.io.File
import java.util.Locale
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import me.zhanghai.android.appiconloader.coil.AppIconFetcher
import me.zhanghai.android.appiconloader.coil.AppIconKeyer
import okhttp3.Cache
import okhttp3.OkHttpClient
import com.sukisu.ultra.BuildConfig
import com.sukisu.ultra.data.AppSettingsRepository
import com.sukisu.ultra.data.application.ApplicationControlRepository
import com.sukisu.ultra.data.application.DynamicManagerRepository
import com.sukisu.ultra.data.companion.CompanionBridgeRepository
import com.sukisu.ultra.data.count.CountRepository
import com.sukisu.ultra.data.download.DownloadRepository
import com.sukisu.ultra.data.file.ModuleFileRepository
import com.sukisu.ultra.data.flash.FlashRepository
import com.sukisu.ultra.data.kernel.KernelRepository
import com.sukisu.ultra.data.kernel.UmountRepository
import com.sukisu.ultra.data.logging.BugreportRepository
import com.sukisu.ultra.data.logging.SulogRepository
import com.sukisu.ultra.data.module.ModuleActionRepository
import com.sukisu.ultra.data.module.ModuleCatalogRepository
import com.sukisu.ultra.data.module.ModuleIconRepository
import com.sukisu.ultra.data.module.ModulePreferencesRepository
import com.sukisu.ultra.data.module.ModuleReleaseRepository
import com.sukisu.ultra.data.module.ModuleRepository
import com.sukisu.ultra.data.module.RepositorySourceStore
import com.sukisu.ultra.data.module.registry.RegistryRepository
import com.sukisu.ultra.data.network.HttpClientProvider
import com.sukisu.ultra.data.network.NetworkRequestRepository
import com.sukisu.ultra.data.network.NetworkStatusRepository
import com.sukisu.ultra.data.network.WebResourceRepository
import com.sukisu.ultra.data.packageinfo.AppIconDataSource
import com.sukisu.ultra.data.packageinfo.InstalledPackageCache
import com.sukisu.ultra.data.packageinfo.InstalledPackageRepository
import com.sukisu.ultra.data.packageinfo.RootServiceRepository
import com.sukisu.ultra.data.packageinfo.SuperUserRepository
import com.sukisu.ultra.data.profile.ProfileRepository
import com.sukisu.ultra.data.profile.ProfileTemplateRepository
import com.sukisu.ultra.data.script.ScriptRepository
import com.sukisu.ultra.data.settings.AnimationScaleRepository
import com.sukisu.ultra.data.settings.LocaleHelper
import com.sukisu.ultra.data.settings.LocaleRepository
import com.sukisu.ultra.data.settings.SettingsPlatformRepository
import com.sukisu.ultra.data.shell.KsuCliRepository
import com.sukisu.ultra.data.shell.ShortcutRepository
import com.sukisu.ultra.data.startup.ApplicationInitializationRepository
import com.sukisu.ultra.data.startup.StartupRepository
import com.sukisu.ultra.data.susfs.SuSFSConfigHelper
import com.sukisu.ultra.data.susfs.SuSFSRepository
import com.sukisu.ultra.data.system.HomeRuntimeRepository
import com.sukisu.ultra.data.system.HomeStateRepository
import com.sukisu.ultra.data.text.HanziToPinyin
import com.sukisu.ultra.data.update.ManagerUpdateRepository
import com.sukisu.ultra.data.webui.WebUiRepository
import com.sukisu.ultra.domain.text.TextTransliterator
import com.sukisu.ultra.domain.usecase.AddModuleRepositoryUseCase
import com.sukisu.ultra.domain.usecase.AddUmountPathUseCase
import com.sukisu.ultra.domain.usecase.ApplyLanguageUseCase
import com.sukisu.ultra.domain.usecase.BackupAllowlistUseCase
import com.sukisu.ultra.domain.usecase.CalculateInstalledModuleSizeUseCase
import com.sukisu.ultra.domain.usecase.CheckFlashModuleMountUseCase
import com.sukisu.ultra.domain.usecase.CheckManagerUpdateUseCase
import com.sukisu.ultra.domain.usecase.CleanSulogUseCase
import com.sukisu.ultra.domain.usecase.ClearDynamicManagerUseCase
import com.sukisu.ultra.domain.usecase.ConfigureCompanionBridgeUseCase
import com.sukisu.ultra.domain.usecase.ConfigureSuLogUseCase
import com.sukisu.ultra.domain.usecase.ControlAppUseCase
import com.sukisu.ultra.domain.usecase.DeleteProfileTemplateUseCase
import com.sukisu.ultra.domain.usecase.EnableSulogUseCase
import com.sukisu.ultra.domain.usecase.EnqueueDownloadUseCase
import com.sukisu.ultra.domain.usecase.EnqueueManagerUpdateUseCase
import com.sukisu.ultra.domain.usecase.EnsureManagerInstalledUseCase
import com.sukisu.ultra.domain.usecase.ExecuteFlashOperationUseCase
import com.sukisu.ultra.domain.usecase.ExecuteModuleActionUseCase
import com.sukisu.ultra.domain.usecase.ExportProfileTemplatesUseCase
import com.sukisu.ultra.domain.usecase.ExtractModuleIdUseCase
import com.sukisu.ultra.domain.usecase.ExtractModuleNameUseCase
import com.sukisu.ultra.domain.usecase.FetchRemoteTextUseCase
import com.sukisu.ultra.domain.usecase.GenerateBugreportUseCase
import com.sukisu.ultra.domain.usecase.GetAppPreferencesUseCase
import com.sukisu.ultra.domain.usecase.GetAppProfileUseCase
import com.sukisu.ultra.domain.usecase.GetAppSepolicyUseCase
import com.sukisu.ultra.domain.usecase.GetCatalogModuleUseCase
import com.sukisu.ultra.domain.usecase.GetDefaultUmountModulesUseCase
import com.sukisu.ultra.domain.usecase.GetHomeBasicInfoUseCase
import com.sukisu.ultra.domain.usecase.GetInstallEnvironmentUseCase
import com.sukisu.ultra.domain.usecase.GetKernelFeatureSettingsUseCase
import com.sukisu.ultra.domain.usecase.GetKernelStatusUseCase
import com.sukisu.ultra.domain.usecase.GetLastScriptRunUseCase
import com.sukisu.ultra.domain.usecase.GetManagerRuntimeInfoUseCase
import com.sukisu.ultra.domain.usecase.GetModuleReadmeUseCase
import com.sukisu.ultra.domain.usecase.GetModuleReleaseDetailsUseCase
import com.sukisu.ultra.domain.usecase.GetModuleUpdateChangelogUseCase
import com.sukisu.ultra.domain.usecase.GetPlatformFeatureStatusUseCase
import com.sukisu.ultra.domain.usecase.GetProfileTemplateUseCase
import com.sukisu.ultra.domain.usecase.GetSuSFSStatusUseCase
import com.sukisu.ultra.domain.usecase.GetSuperUserAppGroupUseCase
import com.sukisu.ultra.domain.usecase.ImportAllowlistUseCase
import com.sukisu.ultra.domain.usecase.ImportProfileTemplatesUseCase
import com.sukisu.ultra.domain.usecase.InitializeApplicationUseCase
import com.sukisu.ultra.domain.usecase.IsCatalogModuleCurrentUseCase
import com.sukisu.ultra.domain.usecase.IsLateLoadModeUseCase
import com.sukisu.ultra.domain.usecase.IsModuleUriAccessibleUseCase
import com.sukisu.ultra.domain.usecase.IsNetworkAvailableUseCase
import com.sukisu.ultra.domain.usecase.IsSoftRebootPreferredUseCase
import com.sukisu.ultra.domain.usecase.IsSystemLanguageSettingsUseCase
import com.sukisu.ultra.domain.usecase.LaunchSystemLanguageSettingsUseCase
import com.sukisu.ultra.domain.usecase.LoadModuleIconUseCase
import com.sukisu.ultra.domain.usecase.LoadSettingsPlatformUseCase
import com.sukisu.ultra.domain.usecase.ObserveAnimationScaleUseCase
import com.sukisu.ultra.domain.usecase.ObserveAssetDownloadUseCase
import com.sukisu.ultra.domain.usecase.ObserveCatalogModulesUseCase
import com.sukisu.ultra.domain.usecase.ObserveCompanionBridgeUseCase
import com.sukisu.ultra.domain.usecase.ObserveDownloadUseCase
import com.sukisu.ultra.domain.usecase.ObserveDownloadsUseCase
import com.sukisu.ultra.domain.usecase.ObserveDynamicManagerStateUseCase
import com.sukisu.ultra.domain.usecase.ObserveInstalledModulesUseCase
import com.sukisu.ultra.domain.usecase.ObserveKernelFlashUseCase
import com.sukisu.ultra.domain.usecase.ObserveModuleCatalogRefreshingUseCase
import com.sukisu.ultra.domain.usecase.ObserveProfileTemplateOfflineUseCase
import com.sukisu.ultra.domain.usecase.ObserveProfileTemplateRefreshingUseCase
import com.sukisu.ultra.domain.usecase.ObserveProfileTemplatesUseCase
import com.sukisu.ultra.domain.usecase.ObserveRepositorySourcesUseCase
import com.sukisu.ultra.domain.usecase.ObserveStartupStateUseCase
import com.sukisu.ultra.domain.usecase.ObserveSulogStateUseCase
import com.sukisu.ultra.domain.usecase.ObserveSuperUserStateUseCase
import com.sukisu.ultra.domain.usecase.ObserveUmountStateUseCase
import com.sukisu.ultra.domain.usecase.PeekOneshotScriptUseCase
import com.sukisu.ultra.domain.usecase.PrepareScriptUseCase
import com.sukisu.ultra.domain.usecase.RebootUseCase
import com.sukisu.ultra.domain.usecase.RefreshDynamicManagerUseCase
import com.sukisu.ultra.domain.usecase.RefreshInstalledModulesUseCase
import com.sukisu.ultra.domain.usecase.RefreshModuleCatalogUseCase
import com.sukisu.ultra.domain.usecase.RefreshProfileTemplatesUseCase
import com.sukisu.ultra.domain.usecase.RefreshSulogUseCase
import com.sukisu.ultra.domain.usecase.RefreshSuperUsersUseCase
import com.sukisu.ultra.domain.usecase.RefreshUmountPathsUseCase
import com.sukisu.ultra.domain.usecase.ReleaseScriptUseCase
import com.sukisu.ultra.domain.usecase.RemoveDownloadUseCase
import com.sukisu.ultra.domain.usecase.RemoveModuleRepositoryUseCase
import com.sukisu.ultra.domain.usecase.RemoveUmountPathUseCase
import com.sukisu.ultra.domain.usecase.RenameModuleRepositoryUseCase
import com.sukisu.ultra.domain.usecase.ResolveModuleUpdateUseCase
import com.sukisu.ultra.domain.usecase.RunScriptUseCase
import com.sukisu.ultra.domain.usecase.SaveModuleActionLogUseCase
import com.sukisu.ultra.domain.usecase.SaveProfileTemplateUseCase
import com.sukisu.ultra.domain.usecase.SelectDynamicManagerUseCase
import com.sukisu.ultra.domain.usecase.SetAppProfileUseCase
import com.sukisu.ultra.domain.usecase.SetAppSepolicyUseCase
import com.sukisu.ultra.domain.usecase.SetDefaultUmountModulesUseCase
import com.sukisu.ultra.domain.usecase.SetKernelUmountEnabledUseCase
import com.sukisu.ultra.domain.usecase.SetManualDynamicManagerUseCase
import com.sukisu.ultra.domain.usecase.SetModuleEnabledUseCase
import com.sukisu.ultra.domain.usecase.SetModuleRemovedUseCase
import com.sukisu.ultra.domain.usecase.SetSelinuxHideEnabledUseCase
import com.sukisu.ultra.domain.usecase.SetShellSuAdbOnlyEnabledUseCase
import com.sukisu.ultra.domain.usecase.SetSuEnabledUseCase
import com.sukisu.ultra.domain.usecase.StartKernelFlashUseCase
import com.sukisu.ultra.domain.usecase.SuSFSConfigUseCase
import com.sukisu.ultra.domain.usecase.TakeModuleUriPermissionUseCase
import com.sukisu.ultra.domain.usecase.TransliterateTextUseCase
import com.sukisu.ultra.domain.usecase.UpdateAppPreferencesUseCase
import com.sukisu.ultra.domain.usecase.UpdateAppearanceUseCase
import com.sukisu.ultra.domain.usecase.UpdateCachedModuleEnabledUseCase
import com.sukisu.ultra.domain.usecase.UpdatePlatformSettingUseCase
import com.sukisu.ultra.domain.usecase.ValidateSepolicyUseCase
import com.sukisu.ultra.ui.component.ZipFileDetector
import com.sukisu.ultra.ui.viewmodel.AppProfileViewModel
import com.sukisu.ultra.ui.viewmodel.DynamicManagerViewModel
import com.sukisu.ultra.ui.viewmodel.ExecuteModuleActionViewModel
import com.sukisu.ultra.ui.viewmodel.FlashViewModel
import com.sukisu.ultra.ui.viewmodel.HomeViewModel
import com.sukisu.ultra.ui.viewmodel.InstallViewModel
import com.sukisu.ultra.ui.viewmodel.KernelFlashViewModel
import com.sukisu.ultra.ui.viewmodel.MainIntentViewModel
import com.sukisu.ultra.ui.viewmodel.ModuleDetailViewModel
import com.sukisu.ultra.ui.viewmodel.ModuleRepoViewModel
import com.sukisu.ultra.ui.viewmodel.ModuleViewModel
import com.sukisu.ultra.ui.viewmodel.RepositorySourcesViewModel
import com.sukisu.ultra.ui.viewmodel.SettingsViewModel
import com.sukisu.ultra.ui.viewmodel.SuSFSViewModel
import com.sukisu.ultra.ui.viewmodel.SulogViewModel
import com.sukisu.ultra.ui.viewmodel.SuperUserViewModel
import com.sukisu.ultra.ui.viewmodel.TemplateEditorViewModel
import com.sukisu.ultra.ui.viewmodel.TemplateViewModel
import com.sukisu.ultra.ui.viewmodel.UmountManagerScreenViewModel
import com.sukisu.ultra.ui.webui.MonetColorsProvider
import org.koin.android.ext.koin.androidApplication
import org.koin.core.module.dsl.factoryOf
import org.koin.core.module.dsl.singleOf
import org.koin.core.module.dsl.viewModel
import org.koin.core.module.dsl.viewModelOf
import org.koin.core.qualifier.named
import org.koin.dsl.bind
import org.koin.dsl.module

val applicationScopeQualifier = named("applicationScope")

val coreModule = module {
    single<CoroutineScope>(applicationScopeQualifier) {
        CoroutineScope(SupervisorJob() + Dispatchers.IO)
    }
    single {
        val base = OkHttpClient.Builder()
            .cache(Cache(File(androidApplication().cacheDir, "okhttp"), 10L * 1024L * 1024L))
            .addInterceptor { chain ->
                chain.proceed(
                    chain.request().newBuilder()
                        .header("User-Agent", "HyperSU/${BuildConfig.VERSION_CODE}")
                        .header("Accept-Language", Locale.getDefault().toLanguageTag())
                        .build(),
                )
            }
            .connectTimeout(5, TimeUnit.SECONDS)
            .readTimeout(5, TimeUnit.SECONDS)
            .writeTimeout(5, TimeUnit.SECONDS)
            .build()
        HttpClientProvider(base, get())
    }
    single {
        val application = androidApplication()
        val iconSize = application.resources.getDimensionPixelSize(android.R.dimen.app_icon_size)
        ImageLoader.Builder(application)
            .components {
                add(AppIconKeyer())
                add(AppIconFetcher.Factory(iconSize, false, application))
            }
            .build()
    }
}

val repositoryModule = module {
    single { KsuCliRepository(androidApplication()) }
    singleOf(::CountRepository)
    singleOf(::InstalledPackageCache)
    singleOf(::AppIconDataSource)
    singleOf(::RootServiceRepository)
    singleOf(::InstalledPackageRepository)
    single {
        SuperUserRepository(
            application = get(),
            cache = get(),
            installedPackageRepository = get(),
            profileRepository = get(),
            applicationScope = get(applicationScopeQualifier),
        )
    }
    single {
        AppSettingsRepository(
            context = androidApplication(),
            applicationScope = get(applicationScopeQualifier),
        )
    }
    singleOf(::StartupRepository)
    single {
        ApplicationInitializationRepository(
            application = get(),
            imageLoader = get(),
            applicationScope = get(applicationScopeQualifier),
            flashRepository = get(),
            ksuCliRepository = get(),
        )
    }
    singleOf(::ManagerUpdateRepository)
    singleOf(::ApplicationControlRepository)
    singleOf(::DownloadRepository)
    single { FlashRepository(get(), get(applicationScopeQualifier), get(), get()) }
    singleOf(::KernelRepository)
    singleOf(::HomeRuntimeRepository)
    singleOf(::HomeStateRepository)
    singleOf(::NetworkStatusRepository)
    singleOf(::NetworkRequestRepository)
    singleOf(::DynamicManagerRepository)
    singleOf(::SulogRepository)
    singleOf(::BugreportRepository)
    singleOf(::UmountRepository)
    singleOf(::ModuleCatalogRepository)
    single { ModuleReleaseRepository(get(), get(applicationScopeQualifier)) }
    singleOf(::ModuleIconRepository)
    single { RegistryRepository(get(), get(), get(), get()) }
    singleOf(::RepositorySourceStore)
    singleOf(::ModuleRepository)
    singleOf(::ModulePreferencesRepository)
    singleOf(::ModuleActionRepository)
    single { ScriptRepository(androidApplication(), get(), get(applicationScopeQualifier)) }
    singleOf(::WebResourceRepository)
    singleOf(::WebUiRepository)
    singleOf(::ModuleFileRepository)
    singleOf(::ProfileRepository)
    singleOf(::ProfileTemplateRepository)
    singleOf(::SuSFSConfigHelper)
    singleOf(::SuSFSRepository)
    single { CompanionBridgeRepository(androidApplication(), get(), get(applicationScopeQualifier), get()) }
    singleOf(::LocaleHelper)
    singleOf(::LocaleRepository)
    singleOf(::AnimationScaleRepository)
    single { SettingsPlatformRepository(androidApplication(), get(), get(), get(), getOrNull(), get(), get(), get()) }
    singleOf(::ShortcutRepository)
    singleOf(::MonetColorsProvider)
    singleOf(::ZipFileDetector)
    single { HanziToPinyin.create() } bind TextTransliterator::class
}

val useCaseModule = module {
    factoryOf(::GetAppPreferencesUseCase)
    factoryOf(::UpdateAppPreferencesUseCase)
    factoryOf(::InitializeApplicationUseCase)
    factoryOf(::GetHomeBasicInfoUseCase)
    factoryOf(::IsNetworkAvailableUseCase)
    factoryOf(::ObserveAnimationScaleUseCase)
    factoryOf(::LoadSettingsPlatformUseCase)
    factoryOf(::UpdateAppearanceUseCase)
    factoryOf(::UpdatePlatformSettingUseCase)
    factoryOf(::GetPlatformFeatureStatusUseCase)
    factoryOf(::IsSoftRebootPreferredUseCase)
    factoryOf(::CheckManagerUpdateUseCase)
    factoryOf(::EnsureManagerInstalledUseCase)
    factoryOf(::RebootUseCase)
    factoryOf(::EnqueueDownloadUseCase)
    factoryOf(::RemoveDownloadUseCase)
    factoryOf(::EnqueueManagerUpdateUseCase)
    factoryOf(::ObserveDownloadUseCase)
    factoryOf(::ObserveCompanionBridgeUseCase)
    factoryOf(::ConfigureCompanionBridgeUseCase)
    factoryOf(::ObserveDownloadsUseCase)
    factoryOf(::ObserveAssetDownloadUseCase)
    factoryOf(::GetKernelStatusUseCase)
    factoryOf(::GetInstallEnvironmentUseCase)
    factoryOf(::ExecuteFlashOperationUseCase)
    factoryOf(::CheckFlashModuleMountUseCase)
    factoryOf(::GetManagerRuntimeInfoUseCase)
    factoryOf(::GetKernelFeatureSettingsUseCase)
    factoryOf(::SetSuEnabledUseCase)
    factoryOf(::SetKernelUmountEnabledUseCase)
    factoryOf(::SetShellSuAdbOnlyEnabledUseCase)
    factoryOf(::ConfigureSuLogUseCase)
    factoryOf(::SetSelinuxHideEnabledUseCase)
    factoryOf(::SetDefaultUmountModulesUseCase)
    factoryOf(::IsLateLoadModeUseCase)
    factoryOf(::GetAppProfileUseCase)
    factoryOf(::SetAppProfileUseCase)
    factoryOf(::GetAppSepolicyUseCase)
    factoryOf(::SetAppSepolicyUseCase)
    factoryOf(::ControlAppUseCase)
    factoryOf(::ValidateSepolicyUseCase)
    factoryOf(::GetDefaultUmountModulesUseCase)
    factoryOf(::GetSuSFSStatusUseCase)
    factoryOf(::SuSFSConfigUseCase)
    factoryOf(::ApplyLanguageUseCase)
    factoryOf(::IsSystemLanguageSettingsUseCase)
    factoryOf(::LaunchSystemLanguageSettingsUseCase)
    factoryOf(::GenerateBugreportUseCase)
    factoryOf(::ObserveStartupStateUseCase)
    factoryOf(::GetSuperUserAppGroupUseCase)
    factoryOf(::ObserveCatalogModulesUseCase)
    factoryOf(::ObserveModuleCatalogRefreshingUseCase)
    factoryOf(::RefreshModuleCatalogUseCase)
    factoryOf(::GetCatalogModuleUseCase)
    factoryOf(::IsCatalogModuleCurrentUseCase)
    factoryOf(::GetModuleReadmeUseCase)
    factoryOf(::GetModuleReleaseDetailsUseCase)
    factoryOf(::LoadModuleIconUseCase)
    factoryOf(::ResolveModuleUpdateUseCase)
    factoryOf(::GetModuleUpdateChangelogUseCase)
    factoryOf(::ObserveRepositorySourcesUseCase)
    factoryOf(::AddModuleRepositoryUseCase)
    factoryOf(::RenameModuleRepositoryUseCase)
    factoryOf(::RemoveModuleRepositoryUseCase)
    factoryOf(::ObserveProfileTemplatesUseCase)
    factoryOf(::ObserveProfileTemplateRefreshingUseCase)
    factoryOf(::ObserveProfileTemplateOfflineUseCase)
    factoryOf(::RefreshProfileTemplatesUseCase)
    factoryOf(::GetProfileTemplateUseCase)
    factoryOf(::SaveProfileTemplateUseCase)
    factoryOf(::DeleteProfileTemplateUseCase)
    factoryOf(::ImportProfileTemplatesUseCase)
    factoryOf(::ExportProfileTemplatesUseCase)
    factoryOf(::ObserveDynamicManagerStateUseCase)
    factoryOf(::RefreshDynamicManagerUseCase)
    factoryOf(::SelectDynamicManagerUseCase)
    factoryOf(::SetManualDynamicManagerUseCase)
    factoryOf(::ClearDynamicManagerUseCase)
    factoryOf(::ObserveSulogStateUseCase)
    factoryOf(::RefreshSulogUseCase)
    factoryOf(::EnableSulogUseCase)
    factoryOf(::CleanSulogUseCase)
    factoryOf(::ObserveUmountStateUseCase)
    factoryOf(::RefreshUmountPathsUseCase)
    factoryOf(::AddUmountPathUseCase)
    factoryOf(::RemoveUmountPathUseCase)
    factoryOf(::ObserveKernelFlashUseCase)
    factoryOf(::StartKernelFlashUseCase)
    factoryOf(::ObserveSuperUserStateUseCase)
    factoryOf(::RefreshSuperUsersUseCase)
    factoryOf(::BackupAllowlistUseCase)
    factoryOf(::ImportAllowlistUseCase)
    factoryOf(::FetchRemoteTextUseCase)
    factoryOf(::IsModuleUriAccessibleUseCase)
    factoryOf(::TakeModuleUriPermissionUseCase)
    factoryOf(::ExtractModuleNameUseCase)
    factoryOf(::ExtractModuleIdUseCase)
    factoryOf(::ObserveInstalledModulesUseCase)
    factoryOf(::RefreshInstalledModulesUseCase)
    factoryOf(::CalculateInstalledModuleSizeUseCase)
    factoryOf(::UpdateCachedModuleEnabledUseCase)
    factoryOf(::ExecuteModuleActionUseCase)
    factoryOf(::PeekOneshotScriptUseCase)
    factoryOf(::PrepareScriptUseCase)
    factoryOf(::ReleaseScriptUseCase)
    factoryOf(::RunScriptUseCase)
    factoryOf(::GetLastScriptRunUseCase)
    factoryOf(::SaveModuleActionLogUseCase)
    factoryOf(::SetModuleEnabledUseCase)
    factoryOf(::SetModuleRemovedUseCase)
    factoryOf(::TransliterateTextUseCase)
}

val viewModelModule = module {
    viewModel { parameters ->
        AppProfileViewModel(
            uid = parameters[0],
            packageName = parameters[1],
            getAppGroup = get(),
            getProfile = get(),
            getDefaultUmountModules = get(),
            setProfile = get(),
            getSepolicy = get(),
            setSepolicy = get(),
            controlApp = get(),
            validateSepolicy = get(),
            device = get(),
        )
    }
    viewModelOf(::HomeViewModel)
    viewModelOf(::InstallViewModel)
    viewModelOf(::MainIntentViewModel)
    viewModelOf(::KernelFlashViewModel)
    viewModelOf(::SettingsViewModel)
    viewModelOf(::ModuleViewModel)
    viewModelOf(::SuperUserViewModel)
    viewModelOf(::SuSFSViewModel)
    viewModel { parameters -> ModuleRepoViewModel(get(), get(), get(), get(), get(), get(), get(), get(), get(), parameters.getOrNull<String>()) }
    viewModel { parameters -> ModuleDetailViewModel(parameters[0], parameters[1], get(), get(), get(), get(), get(), get(), get()) }
    viewModelOf(::RepositorySourcesViewModel)
    viewModelOf(::TemplateViewModel)
    viewModel { parameters ->
        TemplateEditorViewModel(
            templateId = parameters[0],
            readOnly = parameters[1],
            isCreation = parameters[2],
            getTemplate = get(),
            saveTemplate = get(),
            deleteTemplate = get(),
        )
    }
    viewModelOf(::SulogViewModel)
    viewModelOf(::DynamicManagerViewModel)
    viewModelOf(::FlashViewModel)
    viewModelOf(::UmountManagerScreenViewModel)
    viewModel { parameters ->
        ExecuteModuleActionViewModel(
            moduleId = parameters[0],
            executeModuleAction = get(),
            saveModuleActionLog = get(),
        )
    }
}

val appModules = listOf(coreModule, repositoryModule, useCaseModule, viewModelModule)

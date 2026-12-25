package com.sukisu.ultra.ui.wear

import android.content.Context
import android.content.Intent
import android.os.Bundle
import androidx.activity.compose.setContent
import androidx.core.splashscreen.SplashScreen.Companion.installSplashScreen
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.lifecycleScope
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.launch
import com.sukisu.ultra.domain.model.StartupState
import com.sukisu.ultra.domain.usecase.ApplyLanguageUseCase
import com.sukisu.ultra.domain.usecase.EnsureManagerInstalledUseCase
import com.sukisu.ultra.domain.usecase.ObserveStartupStateUseCase
import com.sukisu.ultra.ui.viewmodel.HomeUiAction
import com.sukisu.ultra.ui.viewmodel.HomeViewModel
import com.sukisu.ultra.ui.viewmodel.ModuleUiAction
import com.sukisu.ultra.ui.viewmodel.ModuleViewModel
import com.sukisu.ultra.ui.viewmodel.SettingsUiAction
import com.sukisu.ultra.ui.viewmodel.SettingsViewModel
import org.koin.android.ext.android.inject
import org.koin.androidx.viewmodel.ext.android.viewModel

open class ManagerActivity : BaseActivity() {
    private val homeViewModel: HomeViewModel by viewModel()
    private val settingsViewModel: SettingsViewModel by viewModel()
    private val moduleViewModel: ModuleViewModel by viewModel()
    private val observeStartupState: ObserveStartupStateUseCase by inject()
    private val ensureManagerInstalled: EnsureManagerInstalledUseCase by inject()
    private val applyLanguage: ApplyLanguageUseCase by inject()
    private val intentChannel = Channel<Intent>(capacity = Channel.BUFFERED)

    override fun attachBaseContext(newBase: Context?) {
        super.attachBaseContext(newBase?.let(applyLanguage::invoke))
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        installSplashScreen()
        super.onCreate(savedInstanceState)
        window.setBackgroundDrawableResource(android.R.color.transparent)
        lifecycleScope.launch { ensureManagerInstalled() }
        homeViewModel.dispatch(HomeUiAction.Refresh(showIndicator = false))
        if (savedInstanceState == null) {
            intent?.let { intentChannel.trySend(it) }
        }
        val startupState = observeStartupState()
        setContent {
            ManagerTheme {
                when (val state = startupState.collectAsStateWithLifecycle().value) {
                    StartupState.Loading -> StartupStatus()
                    is StartupState.Failed -> StartupStatus(state.message)
                    StartupState.Ready -> ManagerScreen(intentChannel)
                }
            }
        }
    }

    override fun onResume() {
        super.onResume()
        settingsViewModel.dispatch(SettingsUiAction.Initialize)
        moduleViewModel.dispatch(ModuleUiAction.ReloadSettings)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        intentChannel.trySend(intent)
    }
}

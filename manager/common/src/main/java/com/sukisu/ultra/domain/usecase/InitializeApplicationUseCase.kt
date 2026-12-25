package com.sukisu.ultra.domain.usecase

import com.sukisu.ultra.data.AppSettingsRepository
import com.sukisu.ultra.data.companion.CompanionBridgeRepository
import com.sukisu.ultra.data.startup.ApplicationInitializationRepository
import com.sukisu.ultra.data.startup.StartupRepository

class InitializeApplicationUseCase(
    private val settingsRepository: AppSettingsRepository,
    private val startupRepository: StartupRepository,
    private val initializationRepository: ApplicationInitializationRepository,
    private val companionBridgeRepository: CompanionBridgeRepository,
) {
    suspend operator fun invoke() {
        runCatching {
            settingsRepository.preload()
            // Register the bridge before the first Activity resumes, then load its saved peer.
            companionBridgeRepository.refresh()
            initializationRepository.initialize()
        }.onSuccess {
            startupRepository.markReady()
        }.onFailure { error ->
            startupRepository.markFailed(error)
        }
    }
}

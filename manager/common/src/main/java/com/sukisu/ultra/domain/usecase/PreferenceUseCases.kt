package com.sukisu.ultra.domain.usecase

import com.sukisu.ultra.data.AppSettingsRepository
import com.sukisu.ultra.domain.model.AppPreferences

class GetAppPreferencesUseCase(private val repository: AppSettingsRepository) {
    operator fun invoke(): AppPreferences = repository.app.value
}

class UpdateAppPreferencesUseCase(private val repository: AppSettingsRepository) {
    operator fun invoke(transform: (AppPreferences) -> AppPreferences): AppPreferences = repository.app.update(transform)
}

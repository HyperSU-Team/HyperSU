package com.sukisu.ultra.domain

import com.sukisu.ultra.data.network.LinkRepository
import com.sukisu.ultra.data.settings.PreferencesRepository

class GetPreferencesUseCase(private val repository: PreferencesRepository) {
    operator fun invoke() = repository.read()
}

class UpdatePreferenceUseCase(private val repository: PreferencesRepository) {
    operator fun invoke(preference: Preference, value: String) = repository.update(preference, value)
}

class GetSearchHistoryUseCase(private val repository: PreferencesRepository) {
    operator fun invoke(scope: String) = repository.recent(scope)
}

class SaveSearchHistoryUseCase(private val repository: PreferencesRepository) {
    operator fun invoke(scope: String, queries: List<String>) = repository.saveRecent(scope, queries)
}

class OpenExternalLinkUseCase(private val repository: LinkRepository) {
    operator fun invoke(url: String) = repository.openExternal(url)
}

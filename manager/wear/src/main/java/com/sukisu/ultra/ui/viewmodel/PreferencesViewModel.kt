package com.sukisu.ultra.ui.viewmodel

import androidx.lifecycle.ViewModel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import com.sukisu.ultra.domain.GetPreferencesUseCase
import com.sukisu.ultra.domain.Preference
import com.sukisu.ultra.domain.UpdatePreferenceUseCase

/**
 * @author Hanhan_awa
 * @date 2026/10/1.
 */

class PreferencesViewModel(
    getPreferences: GetPreferencesUseCase,
    private val updatePreference: UpdatePreferenceUseCase,
) : ViewModel() {
    private val mutableState = MutableStateFlow(getPreferences())
    val state = mutableState.asStateFlow()

    fun set(preference: Preference, value: String) {
        mutableState.value = updatePreference(preference, value)
    }

    fun set(preference: Preference, enabled: Boolean) = set(preference, enabled.toString())
}

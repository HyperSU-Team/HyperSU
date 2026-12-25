package com.sukisu.ultra.ui.viewmodel

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.launch
import com.sukisu.ultra.domain.model.FlashProgress
import com.sukisu.ultra.domain.usecase.GetAppPreferencesUseCase
import com.sukisu.ultra.domain.usecase.ObserveKernelFlashUseCase
import com.sukisu.ultra.domain.usecase.RebootUseCase
import com.sukisu.ultra.domain.usecase.StartKernelFlashUseCase
import com.sukisu.ultra.domain.usecase.UpdateAppPreferencesUseCase

data class KernelFlashUiState(
    val requestUri: String? = null,
    val selectedSlot: String? = null,
    val flash: FlashProgress = FlashProgress(),
    val fullLog: String = "",
    val autoExit: Boolean = false,
)

sealed interface KernelFlashUiAction {
    data class Start(val uri: String, val selectedSlot: String?, val skipKsud: Boolean = false) : KernelFlashUiAction
    data object ConsumeAutoExit : KernelFlashUiAction
    data object Reboot : KernelFlashUiAction
}

sealed interface KernelFlashUiEvent {
    data class Error(val message: String) : KernelFlashUiEvent
}

class KernelFlashViewModel(
    observeKernelFlash: ObserveKernelFlashUseCase,
    private val startKernelFlash: StartKernelFlashUseCase,
    getPreferences: GetAppPreferencesUseCase,
    private val updatePreferences: UpdateAppPreferencesUseCase,
    private val reboot: RebootUseCase,
) : ViewModel() {
    private val autoExit = MutableStateFlow(getPreferences().autoExitAfterFlash)
    val state: StateFlow<KernelFlashUiState> = combine(
        observeKernelFlash(),
        autoExit,
    ) { session, shouldAutoExit ->
        KernelFlashUiState(
            requestUri = session.requestUri,
            selectedSlot = session.selectedSlot,
            flash = session.progress,
            fullLog = session.fullLog,
            autoExit = shouldAutoExit,
        )
    }.stateIn(viewModelScope, SharingStarted.Eagerly, KernelFlashUiState(autoExit = autoExit.value))

    private val mutableEvents = MutableSharedFlow<KernelFlashUiEvent>(extraBufferCapacity = 1)
    val events: SharedFlow<KernelFlashUiEvent> = mutableEvents.asSharedFlow()

    fun dispatch(action: KernelFlashUiAction) {
        when (action) {
            is KernelFlashUiAction.Start -> startKernelFlash(action.uri, action.selectedSlot, action.skipKsud)

            KernelFlashUiAction.ConsumeAutoExit -> {
                updatePreferences { it.copy(autoExitAfterFlash = false) }
                autoExit.value = false
            }

            KernelFlashUiAction.Reboot -> viewModelScope.launch {
                reboot().onFailure {
                    mutableEvents.tryEmit(KernelFlashUiEvent.Error(it.message.orEmpty()))
                }
            }
        }
    }
}

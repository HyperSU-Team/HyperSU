package com.sukisu.ultra.domain.usecase

import com.sukisu.ultra.data.update.ManagerUpdateRepository
import com.sukisu.ultra.domain.model.ManagerUpdateChannel
import com.sukisu.ultra.domain.model.ManagerUpdateInfo

class CheckManagerUpdateUseCase(
    private val repository: ManagerUpdateRepository,
) {
    suspend operator fun invoke(channel: ManagerUpdateChannel): ManagerUpdateInfo? = when (channel) {
        ManagerUpdateChannel.STABLE -> repository.checkStableUpdate()
        ManagerUpdateChannel.BETA -> repository.checkBetaUpdate()
    }
}

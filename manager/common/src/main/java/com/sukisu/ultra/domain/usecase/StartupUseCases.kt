package com.sukisu.ultra.domain.usecase

import com.sukisu.ultra.data.startup.StartupRepository

class ObserveStartupStateUseCase(
    private val repository: StartupRepository,
) {
    operator fun invoke() = repository.state
}

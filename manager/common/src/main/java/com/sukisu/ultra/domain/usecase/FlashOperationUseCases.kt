package com.sukisu.ultra.domain.usecase

import com.sukisu.ultra.data.flash.FlashRepository
import com.sukisu.ultra.domain.model.FlashOperation

class ExecuteFlashOperationUseCase(private val repository: FlashRepository) {
    operator fun invoke(operation: FlashOperation) = repository.execute(operation)
}

package com.sukisu.ultra.domain.usecase

import android.net.Uri
import java.io.File
import com.sukisu.ultra.data.logging.BugreportRepository

class GenerateBugreportUseCase(
    private val repository: BugreportRepository,
) {
    operator fun invoke(): File = repository.create()

    suspend fun exportTo(uri: Uri) = repository.export(uri)
}

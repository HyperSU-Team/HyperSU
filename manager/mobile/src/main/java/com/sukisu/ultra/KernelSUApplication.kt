package com.sukisu.ultra

import com.sukisu.ultra.di.platformModules as managerPlatformModules

class KernelSUApplication : BaseKernelSUApplication() {
    override val platformModules = managerPlatformModules
}

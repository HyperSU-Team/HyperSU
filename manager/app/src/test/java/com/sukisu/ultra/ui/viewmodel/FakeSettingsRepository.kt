package com.sukisu.ultra.ui.viewmodel

import com.sukisu.ultra.data.repository.SettingsRepository
import java.lang.reflect.Proxy

/**
 * A [SettingsRepository] backed by the JVM alone.
 *
 * None of the search paths needs a stored value other than a default, so this is a proxy rather
 * than a hand-written fake: getters answer with the zero value of their type, setters are
 * swallowed. Strings get `""` rather than null because the interface declares them non-null.
 */
internal fun fakeSettingsRepository(): SettingsRepository {
    return Proxy.newProxyInstance(
        SettingsRepository::class.java.classLoader,
        arrayOf(SettingsRepository::class.java),
    ) { _, method, _ ->
        when (method.returnType) {
            java.lang.Boolean.TYPE -> false
            java.lang.Integer.TYPE -> 0
            java.lang.Long.TYPE -> 0L
            java.lang.Float.TYPE -> 0f
            java.lang.Double.TYPE -> 0.0
            Void.TYPE, Unit::class.java -> Unit
            String::class.java -> ""
            else -> null
        }
    } as SettingsRepository
}

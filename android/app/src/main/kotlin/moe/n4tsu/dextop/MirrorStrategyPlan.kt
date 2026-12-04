package moe.n4tsu.dextop

import java.lang.reflect.InvocationTargetException
import java.lang.reflect.Method
import java.lang.reflect.UndeclaredThrowableException

/**
 * Pure helpers for choosing and walking mirror backends. They hold no Android
 * state so the selection, fallback and failure reporting can be unit tested.
 */

/** Reflection wraps the framework's real answer; report that instead of the wrapper. */
internal fun Throwable.unwrapReflection(): Throwable {
    var current = this
    repeat(8) {
        val next = when (current) {
            is InvocationTargetException -> (current as InvocationTargetException).targetException
            is UndeclaredThrowableException -> (current as UndeclaredThrowableException).undeclaredThrowable
            else -> null
        } ?: return current
        current = next
    }
    return current
}

/** One line a user can paste into an issue: root class, message, and the wrapper if any. */
internal fun describeMirrorFailure(error: Throwable): String {
    val root = error.unwrapReflection()
    val message = root.message?.takeIf { it.isNotBlank() } ?: "no message"
    val wrapper = if (root === error) "" else " (via ${error.javaClass.simpleName})"
    return "${root.javaClass.simpleName}: $message$wrapper"
}

/** Root-cause stack for the operation log; bounded so one failure cannot fill it. */
internal fun mirrorFailureTrace(error: Throwable, maxFrames: Int = 12): String {
    val root = error.unwrapReflection()
    val frames = root.stackTrace.take(maxFrames).joinToString(" <- ") {
        "${it.className.substringAfterLast('.')}.${it.methodName}:${it.lineNumber}"
    }
    val cause = root.cause?.takeIf { it !== root }?.let {
        " causedBy=${it.javaClass.simpleName}: ${it.message}"
    }.orEmpty()
    return "${root.javaClass.name}: ${root.message} at $frames$cause"
}

/**
 * The backend order for one attach. A configured backend is still tried first
 * and alone, exactly as before, unless the device profile opts in to walking
 * the rest of its own order after that backend fails.
 */
internal fun resolveMirrorStrategies(
    configured: String?,
    environmentOrder: List<String>,
    fallbackAfterConfigured: Boolean,
    /** Backend that last attached in this session; only honoured by opted-in profiles. */
    lastWorking: String? = null
): List<String> = when {
    configured == null -> environmentOrder
    !fallbackAfterConfigured -> listOf(configured)
    else -> {
        val order = listOf(configured) + environmentOrder.filter { it != configured }
        // Do not re-ask the framework for a backend it already refused on
        // every surface change; start from the one that attached.
        if (lastWorking != null && lastWorking in order) listOf(lastWorking) + order.filter { it != lastWorking }
        else order
    }
}

internal data class MirrorStrategyWalk<T>(val attachment: T?, val strategy: String?, val attempts: List<StrategyAttempt>)

/**
 * Tries each strategy in order and stops at the first that attaches. Every
 * failure is reported to [onFailure] with the original throwable; none is dropped.
 */
internal fun <T> walkMirrorStrategies(
    strategies: List<String>,
    isSupported: (String) -> Boolean?,
    attach: (String) -> T,
    onFailure: (String, Throwable) -> Unit
): MirrorStrategyWalk<T> {
    val attempts = mutableListOf<StrategyAttempt>()
    for (id in strategies) {
        val supported = isSupported(id) ?: continue
        if (!supported) {
            attempts += StrategyAttempt(id, false, "API unavailable")
            continue
        }
        val result = runCatching { attach(id) }
        if (result.isSuccess) {
            attempts += StrategyAttempt(id, true, "attached")
            return MirrorStrategyWalk(result.getOrThrow(), id, attempts)
        }
        val error = result.exceptionOrNull()!!
        attempts += StrategyAttempt(id, false, describeMirrorFailure(error))
        onFailure(id, error)
    }
    return MirrorStrategyWalk(null, null, attempts)
}

/**
 * Runs [use] on a freshly acquired resource and releases it if [use] throws,
 * so a half-attached mirror layer is never left behind.
 */
internal inline fun <R, T> releasingOnFailure(resource: R, release: (R) -> Unit, use: (R) -> T): T =
    try {
        use(resource)
    } catch (error: Throwable) {
        runCatching { release(resource) }.onFailure(error::addSuppressed)
        throw error
    }

/** Signature check shared by the backend and its capability probe. */
internal fun findWindowManagerMirrorOperation(windowManager: Class<*>, layerType: Class<*>): Method {
    val operation = windowManager.getMethod("mirrorDisplay", Int::class.javaPrimitiveType, layerType)
    check(operation.returnType == Boolean::class.javaPrimitiveType) {
        "mirrorDisplay returns ${operation.returnType.name}, expected boolean"
    }
    return operation
}

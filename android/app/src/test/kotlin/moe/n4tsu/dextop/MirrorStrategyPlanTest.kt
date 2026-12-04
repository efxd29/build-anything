package moe.n4tsu.dextop

import java.lang.reflect.InvocationTargetException
import java.lang.reflect.UndeclaredThrowableException
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertSame
import kotlin.test.assertTrue

class MirrorStrategyPlanTest {
    private val defaultOrder = listOf("virtual_display", "window_manager", "surface_control")
    private val note20 = DeviceIdentity(
        "samsung", "samsung", "SM-N980F", "c1s", "c1sxx",
        "samsung/c1sxx/c1s:13/TP1A.220624.014/N980FXXSIHYH3:user/release-keys", 33
    )

    // Device detection

    @Test fun note20OnAndroid13GetsItsOwnSamsungDexProfile() {
        val environment = DesktopEnvironmentRegistry.resolve(note20)
        assertEquals("samsung_dex", environment.id)
        assertTrue(environment.platformManaged)
        assertEquals(DesktopStartupMode.OEM_MANAGED, environment.startupMode)
        assertTrue(environment.mirrorFallbackAfterConfiguredBackend)
        assertEquals(defaultOrder, environment.mirrorStrategies)
    }

    @Test fun note20ProfileDiffersFromSamsungDexOnlyByTheFallbackSwitch() {
        assertEquals(
            DesktopEnvironmentRegistry.samsungDex(),
            DesktopEnvironmentRegistry.resolve(note20).copy(mirrorFallbackAfterConfiguredBackend = false)
        )
    }

    @Test fun note20RuleDoesNotLeakToOtherSamsungDevicesOrAndroidVersions() {
        listOf(
            note20.copy(sdk = 34),
            note20.copy(sdk = 31),
            note20.copy(model = "SM-N986B", device = "c2s"),
            note20.copy(model = "SM-N981B", device = "c1q"),
            note20.copy(device = "c1q"),
            note20.copy(model = "SM-S918B", device = "dm3q"),
        ).forEach { other ->
            val environment = DesktopEnvironmentRegistry.resolve(other)
            assertEquals("samsung_dex", environment.id)
            assertFalse(environment.mirrorFallbackAfterConfiguredBackend, other.toString())
        }
    }

    @Test fun note20MatchIsCaseInsensitiveLikeEveryOtherRule() {
        val shouting = note20.copy(manufacturer = "SAMSUNG", model = "sm-n980f", device = "C1S")
        assertTrue(DesktopEnvironmentRegistry.resolve(shouting).mirrorFallbackAfterConfiguredBackend)
    }

    // Non-Samsung regression

    @Test fun otherVendorsKeepTheirProfilesAndNeverFallBack() {
        val pixel = DeviceIdentity("Google", "google", "Pixel 9", "tokay", "tokay", "google/tokay/build", 33)
        val xiaomi = pixel.copy(manufacturer = "Xiaomi", brand = "xiaomi", model = "2201123G", device = "cupid")
        val unknown = pixel.copy(manufacturer = "Acme", brand = "acme", model = "SM-N980F", device = "c1s")
        assertEquals("pixel_android", DesktopEnvironmentRegistry.resolve(pixel).id)
        assertEquals("hyperos_miui", DesktopEnvironmentRegistry.resolve(xiaomi).id)
        assertEquals("android_freeform", DesktopEnvironmentRegistry.resolve(unknown).id)
        listOf(pixel, xiaomi, unknown).forEach {
            val environment = DesktopEnvironmentRegistry.resolve(it)
            assertFalse(environment.mirrorFallbackAfterConfiguredBackend)
            assertEquals(defaultOrder, environment.mirrorStrategies)
        }
        assertFalse(DesktopEnvironmentRegistry.legacyPixelAosp(pixel).mirrorFallbackAfterConfiguredBackend)
    }

    // Backend selection

    @Test fun configuredBackendStaysAloneUnlessTheProfileOptsIn() {
        assertEquals(listOf("virtual_display"), resolveMirrorStrategies("virtual_display", defaultOrder, false))
        assertEquals(listOf("surface_control"), resolveMirrorStrategies("surface_control", defaultOrder, false))
        assertEquals(listOf("virtual_display"), resolveMirrorStrategies("virtual_display", defaultOrder, false, "window_manager"))
    }

    @Test fun automaticUsesTheEnvironmentOrderUnchanged() {
        assertEquals(defaultOrder, resolveMirrorStrategies(null, defaultOrder, false))
        assertEquals(defaultOrder, resolveMirrorStrategies(null, defaultOrder, true))
        val legacy = listOf("window_manager", "surface_control", "virtual_display")
        assertEquals(legacy, resolveMirrorStrategies(null, legacy, false))
    }

    @Test fun optedInProfileTriesTheConfiguredBackendFirstThenTheRest() {
        assertEquals(defaultOrder, resolveMirrorStrategies("virtual_display", defaultOrder, true))
        assertEquals(
            listOf("surface_control", "virtual_display", "window_manager"),
            resolveMirrorStrategies("surface_control", defaultOrder, true)
        )
    }

    @Test fun optedInProfileStartsFromTheBackendThatLastAttached() {
        assertEquals(
            listOf("window_manager", "virtual_display", "surface_control"),
            resolveMirrorStrategies("virtual_display", defaultOrder, true, "window_manager")
        )
        assertEquals(defaultOrder, resolveMirrorStrategies("virtual_display", defaultOrder, true, "not_a_backend"))
    }

    // Exception unwrapping

    @Test fun reflectionWrappersAreUnwrappedToTheFrameworkError() {
        val root = SecurityException("Requires CAPTURE_VIDEO_OUTPUT")
        val wrapped = UndeclaredThrowableException(InvocationTargetException(root))
        assertSame(root, wrapped.unwrapReflection())
        assertSame(root, root.unwrapReflection())
        assertEquals(
            "SecurityException: Requires CAPTURE_VIDEO_OUTPUT (via InvocationTargetException)",
            describeMirrorFailure(InvocationTargetException(root))
        )
    }

    @Test fun wrapperWithoutTargetAndBlankMessagesStillDescribeThemselves() {
        val empty = InvocationTargetException(null)
        assertSame(empty, empty.unwrapReflection())
        assertEquals("InvocationTargetException: no message", describeMirrorFailure(empty))
        assertEquals("IllegalStateException: no message", describeMirrorFailure(IllegalStateException()))
    }

    @Test fun realReflectiveCallReportsTheThrownErrorAndItsFrames() {
        val method = Refuser::class.java.getMethod("refuse")
        val failure = assertFailsWith<InvocationTargetException> { method.invoke(Refuser()) }
        assertEquals("SecurityException: denied by test (via InvocationTargetException)", describeMirrorFailure(failure))
        val trace = mirrorFailureTrace(failure)
        assertTrue(trace.startsWith("java.lang.SecurityException: denied by test at "), trace)
        assertTrue("Refuser.refuse" in trace, trace)
    }

    // Fallback selection

    @Test fun walkFallsBackPastARefusedBackendAndKeepsItsReason() {
        val failures = mutableListOf<Pair<String, Throwable>>()
        val walk = walkMirrorStrategies(
            defaultOrder,
            isSupported = { true },
            attach = { id ->
                if (id == "virtual_display") throw InvocationTargetException(SecurityException("Requires CAPTURE_VIDEO_OUTPUT"))
                "layer:$id"
            },
            onFailure = { id, error -> failures += id to error }
        )
        assertEquals("layer:window_manager", walk.attachment)
        assertEquals("window_manager", walk.strategy)
        assertEquals(
            listOf(
                StrategyAttempt("virtual_display", false, "SecurityException: Requires CAPTURE_VIDEO_OUTPUT (via InvocationTargetException)"),
                StrategyAttempt("window_manager", true, "attached")
            ),
            walk.attempts
        )
        assertEquals(listOf("virtual_display"), failures.map { it.first })
        assertTrue(failures.single().second is InvocationTargetException)
    }

    @Test fun walkStopsAtTheFirstWorkingBackend() {
        val tried = mutableListOf<String>()
        val walk = walkMirrorStrategies(defaultOrder, { true }, { tried += it; it }, { _, _ -> })
        assertEquals(listOf("virtual_display"), tried)
        assertEquals("virtual_display", walk.strategy)
    }

    @Test fun walkSkipsUnavailableAndUnknownBackendsWithoutCallingThem() {
        val tried = mutableListOf<String>()
        val walk = walkMirrorStrategies(
            listOf("virtual_display", "made_up", "surface_control", "window_manager"),
            isSupported = { id -> when (id) { "made_up" -> null; "surface_control" -> false; else -> true } },
            attach = { id -> tried += id; if (id == "virtual_display") error("refused") else id },
            onFailure = { _, _ -> }
        )
        assertEquals(listOf("virtual_display", "window_manager"), tried)
        assertEquals(
            listOf("virtual_display" to "IllegalStateException: refused", "surface_control" to "API unavailable", "window_manager" to "attached"),
            walk.attempts.map { it.strategy to it.detail }
        )
    }

    @Test fun walkReportsEveryFailureWhenNothingAttaches() {
        val failures = mutableListOf<String>()
        val walk = walkMirrorStrategies<String>(
            defaultOrder, { it != "surface_control" }, { error("no $it") }, { id, _ -> failures += id }
        )
        assertNull(walk.attachment)
        assertNull(walk.strategy)
        assertEquals(listOf("virtual_display", "window_manager"), failures)
        assertEquals(3, walk.attempts.size)
        assertTrue(walk.attempts.none { it.succeeded })
    }

    // Surface lifecycle

    @Test fun mirrorLayerIsReleasedWhenAttachingItFails() {
        val layer = FakeLayer()
        val failure = assertFailsWith<IllegalStateException> {
            releasingOnFailure(layer, { it.release() }) { error("IWindowManager rejected mirror") }
        }
        assertEquals("IWindowManager rejected mirror", failure.message)
        assertEquals(1, layer.releases)
    }

    @Test fun mirrorLayerIsKeptWhenAttachingSucceeds() {
        val layer = FakeLayer()
        assertSame(layer, releasingOnFailure(layer, { it.release() }) { it })
        assertEquals(0, layer.releases)
    }

    @Test fun releaseFailureDoesNotHideTheAttachFailure() {
        val failure = assertFailsWith<IllegalStateException> {
            releasingOnFailure(Unit, { throw UnsupportedOperationException("release") }) { error("attach") }
        }
        assertEquals("attach", failure.message)
        assertTrue(failure.suppressed.single() is UnsupportedOperationException)
    }

    // Session restart: a second walk after a total failure starts clean.

    @Test fun restartAfterFailureWalksTheSameOrderAgain() {
        var refuse = true
        fun start() = walkMirrorStrategies(
            resolveMirrorStrategies("virtual_display", defaultOrder, true),
            { true }, { id -> if (refuse) error("refused $id") else id }, { _, _ -> }
        )
        assertNull(start().attachment)
        refuse = false
        val second = start()
        assertEquals("virtual_display", second.strategy)
        assertEquals(1, second.attempts.size)
    }

    // Reflection method discovery

    @Test fun findsTheAndroid13MirrorOperationShape() {
        val operation = findWindowManagerMirrorOperation(Android13WindowManager::class.java, FakeLayer::class.java)
        assertEquals(listOf(Int::class.javaPrimitiveType, FakeLayer::class.java), operation.parameterTypes.toList())
    }

    @Test fun rejectsMissingOrDifferentlyShapedMirrorOperations() {
        assertFailsWith<NoSuchMethodException> {
            findWindowManagerMirrorOperation(NoMirrorWindowManager::class.java, FakeLayer::class.java)
        }
        assertFailsWith<NoSuchMethodException> {
            findWindowManagerMirrorOperation(Android13WindowManager::class.java, String::class.java)
        }
        assertFailsWith<IllegalStateException> {
            findWindowManagerMirrorOperation(LayerReturningWindowManager::class.java, FakeLayer::class.java)
        }
    }

    class Refuser { fun refuse(): Unit = throw SecurityException("denied by test") }
    class FakeLayer { var releases = 0; fun release() { releases++ } }
    interface Android13WindowManager { fun mirrorDisplay(displayId: Int, outSurfaceControl: FakeLayer): Boolean }
    interface NoMirrorWindowManager { fun somethingElse(displayId: Int): Boolean }
    interface LayerReturningWindowManager { fun mirrorDisplay(displayId: Int, layer: FakeLayer): FakeLayer }
}

package com.scrcpy.remote

import com.scrcpy.remote.session.SamsungTarget
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class SamsungTargetTest {

    @Test fun manufacturerAloneIdentifiesASamsung() {
        assertTrue(SamsungTarget.isSamsung("samsung\n\n"))
    }

    @Test fun brandAloneIdentifiesASamsung() {
        // A device may fill in only one of the two properties the command reads.
        assertTrue(SamsungTarget.isSamsung("\nsamsung\n"))
    }

    @Test fun casingAndWhitespaceDoNotHideASamsung() {
        assertTrue(SamsungTarget.isSamsung("  Samsung \r\nsamsung"))
    }

    @Test fun anotherMakerIsNotASamsung() {
        assertFalse(SamsungTarget.isSamsung("OPPO\nOPPO"))
        assertFalse(SamsungTarget.isSamsung("Google\ngoogle"))
    }

    @Test fun anUnreadDeviceIsNotASamsung() {
        assertFalse(SamsungTarget.isSamsung(""))
        assertFalse(SamsungTarget.isSamsung("unknown"))
    }

    @Test fun aNameMerelyContainingSamsungDoesNotCount() {
        // The gate guards a branded feature: a near miss must not open it.
        assertFalse(SamsungTarget.isSamsung("samsung-like"))
    }
}

package com.scrcpy.remote.session

/**
 * Whether the mirrored device is a Samsung, from the `getprop` output
 * [com.scrcpy.remote.scrcpy.ScrcpySession.readManufacturer] returns.
 *
 * Samsung DeX exists only on Samsung devices, so the panel entry that starts it is gated
 * on this: offering it for any other maker would start an ordinary virtual display and
 * call it DeX. The command reads the manufacturer and the brand because a device may
 * fill in only one of them; either one naming Samsung is enough.
 */
internal object SamsungTarget {
    fun isSamsung(getpropOutput: String): Boolean =
        getpropOutput.lineSequence()
            .map { it.trim() }
            .any { it.equals("samsung", ignoreCase = true) }
}

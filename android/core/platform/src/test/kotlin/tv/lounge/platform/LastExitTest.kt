package tv.lounge.platform

import android.app.ApplicationExitInfo
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** Which of Android's words on how a process ended count as a crash of the start asked about. */
class LastExitTest {
    private val started = 1_000_000L

    private fun crashed(reason: Int?, status: Int = 0, endedAtMs: Long = started + 500) = LastExit.crashed(reason, status, endedAtMs, started)

    @Test
    fun crashesOfEitherKindAndAppsThatStopAnsweringCount() {
        assertTrue(crashed(ApplicationExitInfo.REASON_CRASH))
        assertTrue(crashed(ApplicationExitInfo.REASON_CRASH_NATIVE, status = 31))
        assertTrue(crashed(ApplicationExitInfo.REASON_ANR))
        assertTrue(crashed(ApplicationExitInfo.REASON_INITIALIZATION_FAILURE))
    }

    @Test
    fun aSignalCountsUnlessItIsAndroidEndingTheProcess() {
        assertTrue(crashed(ApplicationExitInfo.REASON_SIGNALED, status = 31))
        assertTrue(crashed(ApplicationExitInfo.REASON_SIGNALED, status = 6))
        assertFalse(crashed(ApplicationExitInfo.REASON_SIGNALED, status = 9))
    }

    @Test
    fun endsThatAreNotFaultsDoNotCount() {
        assertFalse(crashed(ApplicationExitInfo.REASON_LOW_MEMORY))
        assertFalse(crashed(ApplicationExitInfo.REASON_USER_REQUESTED))
        assertFalse(crashed(ApplicationExitInfo.REASON_EXIT_SELF))
        assertFalse(crashed(ApplicationExitInfo.REASON_PACKAGE_UPDATED))
        assertFalse(crashed(ApplicationExitInfo.REASON_OTHER))
    }

    @Test
    fun withNoWordOnThatProcessTheEndCounts() {
        assertTrue(crashed(null))
        assertTrue(crashed(ApplicationExitInfo.REASON_LOW_MEMORY, endedAtMs = started - 1))
    }
}

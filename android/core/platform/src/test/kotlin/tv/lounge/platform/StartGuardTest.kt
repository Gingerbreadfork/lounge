package tv.lounge.platform

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** A build that crashes at every start is held back after three, and only that build. */
class StartGuardTest {
    @get:Rule val folder = TemporaryFolder()

    private val file: File get() = File(folder.root, "start-guard")
    private var clock = 1_000_000L
    /** The start times the guard asked about. */
    private val asked = mutableListOf<Long>()

    /**
     * A new process of [build], [after] the one before, on the TV's start numbered [boot]: whether
     * its start may go ahead. [crashed] is Android's word on how the last process ended, or null
     * on an Android that cannot say.
     */
    private fun start(build: Long = 1, boot: Long = 7, crashed: Boolean? = true, after: Long = 1_000): Boolean {
        clock += after
        val word = crashed?.let { answer -> { since: Long -> asked += since; answer } }
        return StartGuard(file, build, boot, now = { clock }, crashedSince = word).begin()
    }

    private fun settle() = StartGuard(file, 1, 7).settled()

    @Test
    fun theFourthStartAfterThreeThatCrashedIsHeldBack() {
        repeat(3) { assertTrue(start()) }
        assertFalse(start())
    }

    @Test
    fun aHeldStartStaysHeldHoweverOftenItIsTried() {
        repeat(3) { start() }
        repeat(5) { assertFalse(start()) }
    }

    @Test
    fun aStartThatSettledClearsTheCount() {
        repeat(2) { start() }
        settle()
        repeat(3) { assertTrue(start()) }
        assertFalse(start())
    }

    @Test
    fun settlingLetsAHeldBuildStartAgain() {
        repeat(3) { start() }
        assertFalse(start())
        settle()
        assertTrue(start())
    }

    @Test
    fun anotherBuildStartsFromNothing() {
        repeat(3) { start(build = 1) }
        assertFalse(start(build = 1))
        repeat(3) { assertTrue(start(build = 2)) }
        assertFalse(start(build = 2))
    }

    @Test
    fun aStartThatEndedWithoutACrashIsNotCounted() {
        repeat(2) { start() }
        assertTrue(start(crashed = false))
        repeat(2) { assertTrue(start()) }
        assertFalse(start())
    }

    @Test
    fun theGuardAsksAboutTheStartBeforeThisOne() {
        start()
        val first = clock
        start()
        assertEquals(listOf(first), asked)
    }

    @Test
    fun aStartCutShortByTheTvRestartingIsNotCounted() {
        repeat(2) { start(boot = 7) }
        assertTrue(start(boot = 8))
        repeat(2) { assertTrue(start(boot = 8)) }
        assertFalse(start(boot = 8))
    }

    @Test
    fun aHeldBuildStaysHeldAfterTheTvRestartsOrItsProcessEndsQuietly() {
        repeat(3) { start() }
        assertFalse(start(boot = 8))
        assertFalse(start(crashed = false))
    }

    @Test
    fun aHeldStartAsksNothingAndLeavesTheFileAlone() {
        repeat(3) { start() }
        asked.clear()
        val before = file.readText()
        assertFalse(start())
        assertEquals(emptyList<Long>(), asked)
        assertEquals(before, file.readText())
    }

    @Test
    fun whereAndroidCannotSayEarlyEndsCountWhenTheNextStartIsSoon() {
        repeat(3) { assertTrue(start(crashed = null, after = 1_000)) }
        assertFalse(start(crashed = null))
    }

    @Test
    fun whereAndroidCannotSayAnEarlyEndLongBeforeTheNextStartIsNotCounted() {
        repeat(2) { start(crashed = null) }
        assertTrue(start(crashed = null, after = StartGuard.RESTARTED_SOON_MS + 1))
        repeat(2) { assertTrue(start(crashed = null)) }
        assertFalse(start(crashed = null))
    }

    @Test
    fun aClockSetBackSinceTheLastStartIsNotCounted() {
        repeat(2) { start(crashed = null) }
        assertTrue(start(crashed = null, after = -5_000))
        repeat(2) { assertTrue(start(crashed = null)) }
        assertFalse(start(crashed = null))
    }

    @Test
    fun aFileThatCannotBeReadCountsAsNoEarlyStarts() {
        for (text in listOf("", "3", "x y", "1 7 many 5", "1 7 3 5 extra", "1 7 3")) {
            file.writeText(text)
            assertTrue(text, start())
        }
    }

    @Test
    fun aFileThatCannotBeWrittenHoldsNothingBack() {
        val guard = StartGuard(File(folder.root, "missing/start-guard"), 1, 7)
        repeat(5) { assertTrue(guard.begin()) }
        guard.settled()
    }
}

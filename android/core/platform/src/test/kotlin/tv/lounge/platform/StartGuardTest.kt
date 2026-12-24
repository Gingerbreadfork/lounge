package tv.lounge.platform

import java.io.File
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** A build that crashes at every start is held back after three, and only that build. */
@OptIn(ExperimentalCoroutinesApi::class)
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

    /** A new process soon after the last, on an Android that cannot say how that one ended, or null when it is held back. */
    private fun process(crashedSince: ((Long) -> Boolean)? = null): StartGuard? {
        clock += 1_000
        return StartGuard(file, 1, 7, now = { clock }, crashedSince = crashedSince).takeIf { it.begin() }
    }

    /** What the home on screen tells [guard], on this test's own clock. */
    private fun TestScope.home(guard: StartGuard) = HomeLeft(this, guard, settleMs = 1_000)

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
    fun aHeldBuildTriedAgainIsNotHeldForAnEndThatWasNoCrash() {
        repeat(3) { start() }
        assertFalse(start())
        StartGuard(file, 1, 7, now = { clock }).triedAgain()
        // Android ended it out of sight, or the TV restarted, before it had run for long.
        assertTrue(start(crashed = false))
        settle()
        repeat(3) { start() }
        StartGuard(file, 1, 7, now = { clock }).triedAgain()
        assertTrue(start(boot = 8))
    }

    @Test
    fun aHeldBuildTriedAgainThatCrashesIsHeldAfterOneMoreStart() {
        repeat(3) { start() }
        StartGuard(file, 1, 7, now = { clock }).triedAgain()
        assertTrue(start())
        assertFalse(start())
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

    @Test
    fun whereAndroidCannotSayAStartWhoseHomeWasLeftIsAGoodOne() = runTest {
        repeat(6) {
            home(process()!!).left()
            advanceTimeBy(1_001)
        }
    }

    @Test
    fun aCrashBroughtOnByLeavingTheHomeCounts() = runTest {
        repeat(3) {
            home(process()!!).left()
            advanceTimeBy(500)
            // The process is gone here, and its wait with it.
            coroutineContext[kotlinx.coroutines.Job]!!.children.forEach { it.cancel() }
        }
        assertEquals(null, process())
    }

    @Test
    fun aCrashAfterComingBackToTheHomeCounts() = runTest {
        repeat(3) {
            val home = home(process()!!)
            home.left()
            advanceTimeBy(1_001)
            home.back()
            advanceTimeBy(1)
        }
        assertEquals(null, process())
    }

    @Test
    fun comingBackBeforeLeavingCountedLeavesTheStartUnsettled() = runTest {
        repeat(3) {
            val home = home(process()!!)
            home.left()
            advanceTimeBy(500)
            home.back()
            advanceTimeBy(5_000)
        }
        assertEquals(null, process())
    }

    @Test
    fun anErrorNobodyCaughtCountsWhereverTheHomeIs() = runTest {
        repeat(3) {
            val guard = process()!!
            val home = home(guard)
            home.left()
            advanceTimeBy(1_001)
            guard.crashed()
            // Android shows its dialog, and Lounge is behind it for as long as nobody answers.
            home.left()
            advanceTimeBy(5_000)
            guard.settled()
        }
        assertEquals(null, process())
    }

    @Test
    fun aStartAllowedAfterTwoCrashesCountsFromNothingOnceTheHomeWasLeft() {
        repeat(2) { process() }
        process()!!.left(true)
        repeat(3) { assertTrue(process() != null) }
        assertEquals(null, process())
    }

    @Test
    fun leavingAfterTheStartSettledWritesNothing() {
        val guard = process()!!
        guard.settled()
        guard.left(true)
        guard.left(false)
        assertFalse(file.exists())
    }

    @Test
    fun whereAndroidSaysHowAProcessEndedLeavingChangesNothing() {
        repeat(3) {
            val guard = process(crashedSince = { true })!!
            val before = file.readText()
            guard.left(true)
            assertEquals(before, file.readText())
            guard.crashed()
            assertEquals(before, file.readText())
        }
        assertEquals(null, process(crashedSince = { true }))
    }
}

package tv.lounge.platform

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** What was set up is told apart from what never was, and only what was set up and lost is said. */
class HoldsTest {
    private val launcherx = "com.google.android.apps.tv.launcherx"
    private val everything = HoldsExpected(home = true, homesOff = setOf(launcherx), buttons = true, power = true)
    private val holding = HoldsFound(isHome = true, buttonsListed = true, buttonsRunning = true, buttonsNeeded = true, powerReady = true, powerNeeded = true)

    @Test
    fun a_tv_where_nothing_was_set_up_has_lost_nothing() {
        val bare = HoldsFound(isHome = false, homesOn = setOf(launcherx), buttonsNeeded = true, powerNeeded = true)
        assertEquals(emptyList<Lost>(), Holds.lost(HoldsExpected(), bare))
        assertEquals(emptyList<Lost>(), Holds.lost(everything, holding))
    }

    @Test
    fun each_thing_set_up_and_lost_is_said_most_important_first() {
        val lost = Holds.lost(everything, HoldsFound(isHome = false, buttonsListed = true, buttonsNeeded = true, powerNeeded = true))
        assertEquals(listOf(Lost.Home, Lost.ButtonsStalled, Lost.PowerSetup), lost)
        assertEquals(Lost.Home, Holds.noticed(lost))
        // A service still listed is stalled; one gone from the list was turned off.
        assertEquals(listOf(Lost.ButtonsOff), Holds.lost(everything, holding.copy(buttonsListed = false, buttonsRunning = false)))
    }

    @Test
    fun a_home_power_setup_switched_off_and_on_again_is_said_apart_from_losing_the_home() {
        val found = holding.copy(homesOn = setOf(launcherx, "com.other.home"))
        assertEquals(listOf(Lost.HomeBackOn), Holds.lost(everything, found))
        assertEquals(setOf(launcherx), Holds.homesBackOn(everything, found))
        assertEquals("home_back_on", Holds.noticed(Holds.lost(everything, found))?.key)
        // Losing the home says that alone, whatever else is on again.
        assertEquals(listOf(Lost.Home), Holds.lost(everything, found.copy(isHome = false)))
        // A home Power Setup never switched off says nothing.
        assertEquals(emptyList<Lost>(), Holds.lost(everything.copy(homesOff = emptySet()), found))
    }

    @Test
    fun a_dismissed_notice_takes_the_tv_as_it_is_for_the_persons_choice() {
        assertEquals(everything.copy(home = false, homesOff = emptySet()), Holds.accepted(everything, Lost.Home, emptySet()))
        val keptOff = everything.copy(homesOff = setOf(launcherx, "com.b"))
        assertEquals(keptOff.copy(homesOff = setOf("com.b")), Holds.accepted(keptOff, Lost.HomeBackOn, setOf(launcherx)))
        assertEquals(everything.copy(buttons = false), Holds.accepted(everything, Lost.ButtonsOff, emptySet()))
        // Once accepted, the same TV raises nothing.
        val chose = holding.copy(isHome = false)
        assertEquals(emptyList<Lost>(), Holds.lost(Holds.accepted(everything, Lost.Home, emptySet()), chose))
        assertEquals("notice:lost:home:3", Holds.noticeId("home", 3))
    }

    @Test
    fun what_nothing_needs_is_not_lost() {
        // No button has a new job and Home is not taken, so Button presses being off matters to nothing.
        assertEquals(emptyList<Lost>(), Holds.lost(everything, holding.copy(buttonsRunning = false, buttonsNeeded = false)))
        // Power Setup away while nothing in use needs it is no loss either.
        assertEquals(emptyList<Lost>(), Holds.lost(everything, holding.copy(powerReady = false, powerNeeded = false)))
    }

    @Test
    fun power_setup_is_said_on_the_access_page_alone() {
        assertNull(Holds.noticed(listOf(Lost.PowerSetup)))
        assertEquals(Lost.ButtonsOff, Holds.noticed(listOf(Lost.PowerSetup, Lost.ButtonsOff)))
    }

    @Test
    fun what_is_expected_is_noted_as_it_is_seen_and_homes_off_only_from_power_setup() {
        val first = Holds.noted(HoldsExpected(), isHome = true, powerReady = false)
        assertEquals(HoldsExpected(home = true), first)
        assertEquals(first.copy(power = true), Holds.noted(first, isHome = true, powerReady = true))
        // Not the home now does not take back what was noted: that is the loss to say.
        assertEquals(first, Holds.noted(first, isHome = false, powerReady = false))
        // Given back, Lounge still answering Home is not noted, so another home chosen after raises nothing.
        val givenBack = HoldsExpected(givenBack = true)
        assertEquals(givenBack, Holds.noted(givenBack, isHome = true, powerReady = false))
        val chose = Holds.noted(givenBack, isHome = false, powerReady = false)
        assertEquals(HoldsExpected(), chose)
        assertEquals(emptyList<Lost>(), Holds.lost(chose, holding.copy(isHome = false)))
        // Once it has stopped being the home, being made it again is noted as before.
        assertEquals(HoldsExpected(home = true), Holds.noted(chose, isHome = true, powerReady = false))
    }

    @Test
    fun only_a_service_still_listed_as_on_is_started_again_unasked() {
        assertTrue(Holds.mendsItself(Lost.ButtonsStalled, canWriteSettings = true))
        assertFalse(Holds.mendsItself(Lost.ButtonsStalled, canWriteSettings = false))
        // Off may be the person's own choice, so it is asked about and never switched back on unasked.
        assertFalse(Holds.mendsItself(Lost.ButtonsOff, canWriteSettings = true))
        assertFalse(Holds.mendsItself(Lost.Home, canWriteSettings = true))
    }

    @Test
    fun the_repair_is_power_setup_where_connected_then_lounge_itself_then_by_hand() {
        assertEquals(Repair.PowerSetup, Holds.repair(Lost.Home, powerReady = true, canWriteSettings = true))
        assertEquals(Repair.ByHand, Holds.repair(Lost.Home, powerReady = false, canWriteSettings = true))
        assertEquals(Repair.PowerSetup, Holds.repair(Lost.ButtonsOff, powerReady = true, canWriteSettings = true))
        assertEquals(Repair.OwnSetting, Holds.repair(Lost.ButtonsStalled, powerReady = false, canWriteSettings = true))
        assertEquals(Repair.ByHand, Holds.repair(Lost.ButtonsOff, powerReady = false, canWriteSettings = false))
        assertEquals(Repair.ByHand, Holds.repair(Lost.PowerSetup, powerReady = false, canWriteSettings = true))
        assertEquals(Repair.PowerSetup, Holds.repair(Lost.HomeBackOn, powerReady = true, canWriteSettings = false))
        assertEquals(Repair.ByHand, Holds.repair(Lost.HomeBackOn, powerReady = false, canWriteSettings = true))
    }

    @Test
    fun each_new_loss_has_a_notice_of_its_own() {
        var lastKey = ""
        var round: Int? = null
        fun check(key: String?): Int {
            val next = Holds.round(lastKey, round, key) { 29_000_000 }
            round = next
            lastKey = key.orEmpty()
            return next
        }
        // With no round kept, the count starts past any small round the core may hold dismissed.
        assertEquals(29_000_000, check(null))
        assertEquals(29_000_001, check("home"))
        assertEquals(29_000_001, check("home"))
        // Each new loss is a new round, so a dismissal never covers one the person has not seen.
        assertEquals(29_000_002, check("buttons"))
        assertEquals(29_000_003, check("home"))
        assertEquals(29_000_003, check(null))
        assertEquals(29_000_004, check("buttons"))
        assertEquals(29_419_200, Holds.freshRound(1_765_152_000_000))
    }

    @Test
    fun button_presses_listed_but_not_running_is_told_apart_from_off() {
        assertEquals(ButtonPressesState.Running, Holds.buttonPresses(running = true, listed = true))
        assertEquals(ButtonPressesState.Stalled, Holds.buttonPresses(running = false, listed = true))
        assertEquals(ButtonPressesState.Off, Holds.buttonPresses(running = false, listed = false))
        // Pressed on its own row, a stalled service is started by Lounge, or Power Setup, before anyone is sent to Android's page.
        assertEquals(Repair.OwnSetting, Holds.repair(Lost.ButtonsStalled, powerReady = false, canWriteSettings = true))
        assertEquals(Repair.PowerSetup, Holds.repair(Lost.ButtonsStalled, powerReady = true, canWriteSettings = true))
        assertEquals(Repair.ByHand, Holds.repair(Lost.ButtonsStalled, powerReady = false, canWriteSettings = false))
    }

    @Test
    fun what_power_setup_did_to_the_home_screens_is_read_from_each_action() {
        assertEquals(HomeRun.Taken, Holds.homeRun("home"))
        assertEquals(HomeRun.Off("com.google.android.apps.tv.launcherx"), Holds.homeRun("home_off_com.google.android.apps.tv.launcherx"))
        assertEquals(HomeRun.On("com.a"), Holds.homeRun("home_on_com.a"))
        assertNull(Holds.homeRun("tv_listings"))
    }

    @Test
    fun a_cut_short_restart_is_finished_only_in_the_same_run_of_the_tv_and_while_expected() {
        assertTrue(Holds.finishesRestart(markedBoot = 41, boot = 41, expected = true))
        assertFalse(Holds.finishesRestart(markedBoot = 40, boot = 41, expected = true))
        assertFalse(Holds.finishesRestart(markedBoot = null, boot = 41, expected = true))
        // The person turned it off since, so it is never put back against them.
        assertFalse(Holds.finishesRestart(markedBoot = 41, boot = 41, expected = false))
    }

    @Test
    fun the_list_of_services_keeps_every_other_one() {
        val lounge = "tv.lounge.launcher/tv.lounge.launcher.RemoteButtonService"
        val talkback = "com.google.android.marvin.talkback/.TalkBackService"
        assertEquals(lounge, Holds.servicesWith(null, lounge))
        assertEquals(lounge, Holds.servicesWith("null", lounge))
        assertEquals("$talkback:$lounge", Holds.servicesWith(talkback, lounge))
        assertEquals("$lounge:$talkback", Holds.servicesWith("$lounge:$talkback", lounge))
        assertEquals(talkback, Holds.servicesWithout("$lounge:$talkback", lounge))
        assertEquals("", Holds.servicesWithout(lounge, lounge))
        assertTrue(Holds.listed("$talkback:$lounge", lounge))
        // Another service whose name starts the same is not Lounge's.
        assertFalse(Holds.listed("${lounge}Two", lounge))
    }

    @Test
    fun home_is_taken_only_where_another_home_answers_it_and_lounge_works() {
        var asked = 0
        val notHome = { asked++; false }
        assertTrue(HomeButton.takes(switchOn = true, working = true, isHome = notHome))
        assertFalse(HomeButton.takes(switchOn = true, working = true) { true })
        // With the switch off, or Lounge held back after crashing at every start, the package list is never read.
        assertFalse(HomeButton.takes(switchOn = false, working = true, isHome = notHome))
        assertFalse(HomeButton.takes(switchOn = true, working = false, isHome = notHome))
        assertEquals(1, asked)
    }

    @Test
    fun the_check_wants_keys_taken_exactly_when_the_service_does() {
        assertTrue(HomeButton.wantsKeys(changed = true, listening = false, homeSwitch = false, loungeIsHome = true, working = true))
        assertTrue(HomeButton.wantsKeys(changed = false, listening = true, homeSwitch = false, loungeIsHome = null, working = false))
        assertTrue(HomeButton.wantsKeys(changed = false, listening = false, homeSwitch = true, loungeIsHome = false, working = true))
        assertFalse(HomeButton.wantsKeys(changed = false, listening = false, homeSwitch = true, loungeIsHome = true, working = true))
        assertFalse(HomeButton.wantsKeys(changed = false, listening = false, homeSwitch = true, loungeIsHome = null, working = true))
        assertFalse(HomeButton.wantsKeys(changed = false, listening = false, homeSwitch = true, loungeIsHome = false, working = false))
        // Lounge the home with the switch left on: the service rightly asks for no keys, which is no loss.
        val needed = HomeButton.wantsKeys(changed = false, listening = false, homeSwitch = true, loungeIsHome = true, working = true)
        assertEquals(emptyList<Lost>(), Holds.lost(everything, holding.copy(buttonsRunning = false, buttonsNeeded = needed)))
    }

    @Test
    fun lounge_opens_at_the_start_only_early_and_before_any_key() {
        assertTrue(HomeButton.opensAtStart(takes = true, startedAfterBootMs = 25_000, keyArrived = false))
        assertFalse(HomeButton.opensAtStart(takes = true, startedAfterBootMs = HomeButton.START_WINDOW_MS, keyArrived = false))
        assertFalse(HomeButton.opensAtStart(takes = true, startedAfterBootMs = 25_000, keyArrived = true))
        assertFalse(HomeButton.opensAtStart(takes = false, startedAfterBootMs = 25_000, keyArrived = false))
    }

    /** Runs [HomePresses] on a clock of its own, where [advance] moves time on and fires what fell due. */
    private class Clock {
        var now = 0L
        val due = mutableListOf<Pair<Long, () -> Unit>>()
        val later: (Long, () -> Unit) -> () -> Unit = { delay, block ->
            val entry = (now + delay) to block
            due += entry
            ({ due.remove(entry) })
        }
        fun advance(by: Long) {
            now += by
            due.filter { it.first <= now }.forEach { due.remove(it); it.second() }
        }
    }

    @Test
    fun a_press_opens_lounge_and_a_hold_of_a_second_opens_the_tvs_own_home() {
        val clock = Clock()
        val jobs = mutableListOf<HomeJob>()
        val home = HomePresses(HomeButton.HOLD_MS, clock.later) { jobs += it }
        // A slow press still opens Lounge.
        home.pressed(0, listening = false)
        clock.advance(800)
        home.released(800, listening = false)
        assertEquals(listOf(HomeJob.Lounge), jobs)
        // Held, the TV's own home opens while Home is still down, and the release does nothing more.
        home.pressed(0, listening = false)
        clock.advance(HomeButton.HOLD_MS)
        assertEquals(listOf(HomeJob.Lounge, HomeJob.TvHome), jobs)
        home.released(1_400, listening = false)
        assertEquals(listOf(HomeJob.Lounge, HomeJob.TvHome), jobs)
        assertTrue(clock.due.isEmpty())
    }

    @Test
    fun a_press_whose_release_never_came_does_not_fire_later() {
        val clock = Clock()
        val jobs = mutableListOf<HomeJob>()
        val home = HomePresses(HomeButton.HOLD_MS, clock.later) { jobs += it }
        home.pressed(0, listening = false)
        clock.advance(300)
        // A second press down before the first came up starts over.
        home.pressed(0, listening = false)
        assertEquals(1, clock.due.size)
        clock.advance(300)
        home.released(300, listening = false)
        clock.advance(5_000)
        assertEquals(listOf(HomeJob.Lounge), jobs)
        // A screen finding out whether Home arrives is told, and nothing opens.
        home.pressed(0, listening = true)
        assertTrue(clock.due.isEmpty())
        home.released(100, listening = true)
        assertEquals(listOf(HomeJob.Lounge, HomeJob.Heard), jobs)
        home.pressed(0, listening = false)
        home.stop()
        assertTrue(clock.due.isEmpty())
    }

    @Test
    fun home_is_said_to_open_lounge_only_once_a_press_has_reached_it() {
        assertEquals(HomeStanding.Off, HomeButton.standing(switchOn = false, seen = true, isHome = false, serviceOn = true))
        assertEquals(HomeStanding.NotSeen, HomeButton.standing(switchOn = true, seen = false, isHome = false, serviceOn = true))
        assertEquals(HomeStanding.Works, HomeButton.standing(switchOn = true, seen = true, isHome = false, serviceOn = true))
        assertEquals(HomeStanding.LoungeIsHome, HomeButton.standing(switchOn = true, seen = true, isHome = true, serviceOn = true))
        // With Button presses off nothing is said to work, seen or not.
        assertEquals(HomeStanding.NeedsService, HomeButton.standing(switchOn = true, seen = true, isHome = false, serviceOn = false))
        // Seen on the TV's software before an update, it has to be seen again.
        assertTrue(HomeButton.stillSeen(seen = true, seenOn = "tcl/9", fingerprint = "tcl/9"))
        assertFalse(HomeButton.stillSeen(seen = true, seenOn = "tcl/9", fingerprint = "tcl/10"))
        assertFalse(HomeButton.stillSeen(seen = true, seenOn = null, fingerprint = "tcl/9"))
        // The try waits while Lounge is left; back in Lounge it says how it went.
        assertEquals(HomeTrial.Waiting, HomeButton.trial(heard = false, seen = false, cameBack = false))
        assertEquals(HomeTrial.Works, HomeButton.trial(heard = true, seen = false, cameBack = false))
        assertEquals(HomeTrial.Works, HomeButton.trial(heard = false, seen = true, cameBack = true))
        assertEquals(HomeTrial.NotReached, HomeButton.trial(heard = false, seen = false, cameBack = true))
        assertFalse(HomeButton.held(HomeButton.HOLD_MS - 1))
        assertTrue(HomeButton.held(HomeButton.HOLD_MS))
    }

    @Test
    fun a_restart_cancelled_halfway_still_leaves_the_service_listed() = runBlocking {
        val lounge = "tv.lounge.launcher/tv.lounge.launcher.RemoteButtonService"
        val talkback = "com.google.android.marvin.talkback/.TalkBackService"
        var list: String? = "$talkback:$lounge"
        val written = java.util.Collections.synchronizedList(mutableListOf<String>())
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        val notes = java.util.Collections.synchronizedList(mutableListOf<String?>())
        val restart = ServiceRestart(scope, gapMs = 200) { notes += it }
        fun write(value: String) { list = value; written += value }
        val caller = launch(Dispatchers.Default) { restart.restart(lounge, { list }) { write(it) } }
        delay(50)
        caller.cancel()
        // Two at once take turns, so the second never reads the list the first took the service out of.
        val second = async(Dispatchers.Default) { restart.restart(lounge, { list }) { write(it) } }
        assertTrue(second.await())
        assertEquals(listOf(talkback, "$talkback:$lounge", talkback, "$talkback:$lounge"), written.toList())
        assertTrue(Holds.listed(list, lounge))
        // Each restart is noted before its first write and cleared after its second.
        assertEquals(listOf(lounge, null, lounge, null), notes.toList())
        scope.cancel()
    }

    @Test
    fun a_restart_that_never_put_the_service_back_stays_noted_for_the_next_start() = runBlocking {
        val lounge = "tv.lounge.launcher/tv.lounge.launcher.RemoteButtonService"
        var list: String? = lounge
        var writes = 0
        var noted: String? = null
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        val busy = mutableListOf<Boolean>()
        val restart = ServiceRestart(scope, gapMs = 10, busy = { busy += it }) { noted = it }
        // The second write fails, as it would never come for a process that ended between the two.
        val listed = restart.restart(lounge, { list }) { value -> if (++writes == 2) error("gone") else list = value }
        assertFalse(listed)
        assertEquals(lounge, noted)
        // The flag that keeps the unbind from being taken for the person's never outlives the restart.
        assertEquals(listOf(true, false), busy)
        // The next start puts it back from the note.
        list = Holds.servicesWith(list, noted!!)
        assertTrue(Holds.listed(list, lounge))
        scope.cancel()
    }
}

package tv.lounge.update

import android.app.Activity
import android.app.AlarmManager
import android.content.Context
import android.content.ContextWrapper
import android.content.Intent
import android.content.pm.ActivityInfo
import android.content.pm.PackageInfo
import android.content.pm.PackageInstaller
import android.content.pm.ResolveInfo
import android.content.pm.Signature
import android.media.AudioManager
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.os.Build
import android.os.PowerManager
import java.io.File
import java.security.MessageDigest
import java.time.Duration
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.shadows.ShadowNetworkCapabilities
import org.robolectric.shadows.ShadowPowerManager
import org.robolectric.shadows.ShadowSystemClock
import org.robolectric.util.ReflectionHelpers
import tv.lounge.power.PowerSetup

/** When an update goes in without a press, and how an install ends that nothing comes of. */
@RunWith(RobolectricTestRunner::class)
class QuietInstallTest {
    private val hour = 3_600_000L
    private val context = RuntimeEnvironment.getApplication()
    private val prefs = context.getSharedPreferences(UpdateManager.PREFS, Context.MODE_PRIVATE)
    private val audio = shadowOf(context.getSystemService(AudioManager::class.java))
    private val screen = shadowOf(context.getSystemService(PowerManager::class.java))
    private val power = PowerSetup(context)
    private val scope = CoroutineScope(Job() + Dispatchers.Default)
    private val file = File(context.filesDir, "lounge.apk").apply { writeText("an update") }
    private val hash = MessageDigest.getInstance("SHA-256").digest(file.readBytes()).joinToString("") { "%02x".format(it) }
    private val release = Release(Version.parse("9.0.0")!!, "v9.0.0", file.name, "http://127.0.0.1:1/a", file.length(), hash, null, "", "")
    private var tv = TvNow()
    private val sdk = Build.VERSION.SDK_INT

    /** A TV on which Lounge may replace itself without Android asking. */
    @Before
    fun letLoungeInstallItself() {
        // The archive below is only found by the call Android had until 13.
        ReflectionHelpers.setStaticField(Build.VERSION::class.java, "SDK_INT", 32)
        val pm = shadowOf(context.packageManager)
        val signed = arrayOf(Signature("30"))
        @Suppress("DEPRECATION")
        pm.getInternalMutablePackageInfo(context.packageName).apply { signatures = signed; longVersionCode = 1 }
        @Suppress("DEPRECATION")
        pm.setPackageArchiveInfo(file.path, PackageInfo().apply { packageName = context.packageName; versionName = "9.0.0"; longVersionCode = 2; signatures = signed })
        pm.setInstallSourceInfo(context.packageName, context.packageName, context.packageName)
        pm.setCanRequestPackageInstalls(true)
        // A look at GitHub is not due.
        prefs.edit().putLong("last_check", System.currentTimeMillis()).commit()
    }

    @After
    fun stop() {
        power.sleepTimer.cancel()
        scope.cancel()
        ReflectionHelpers.setStaticField(Build.VERSION::class.java, "SDK_INT", sdk)
    }

    private fun manager(timeoutMs: Long = 60_000L, on: Context = context) = UpdateManager(on, power, "1.0.0", installTimeoutMs = timeoutMs) { tv }.also { updates ->
        updates.start(scope)
        updates.until { it is UpdateState.UpToDate }
        updates.set(UpdateState.Ready(release, file, hash, updates.currentPath()))
        assertEquals(InstallPath.Silent, updates.currentPath())
    }

    @Suppress("UNCHECKED_CAST")
    private fun UpdateManager.set(state: UpdateState) {
        (UpdateManager::class.java.getDeclaredField("_state").apply { isAccessible = true }.get(this) as MutableStateFlow<UpdateState>).value = state
    }

    private fun UpdateManager.until(there: (UpdateState) -> Boolean) = runBlocking { withTimeout(10_000) { while (!there(state.value)) delay(5) } }

    /** Whether a pass of the background work now starts the install. The update waits again after it. */
    private fun UpdateManager.goesIn(): Boolean {
        runBlocking { tick() }
        val going = state.value is UpdateState.Installing
        set(UpdateState.Ready(release, file, hash, currentPath()))
        return going
    }

    /** Chooses [mode] and leaves it for long enough to count. */
    private fun UpdateManager.choose(mode: UpdateMode) {
        setMode(mode)
        ShadowSystemClock.advanceBy(Duration.ofSeconds(11))
    }

    private fun waitedFor(ms: Long) = prefs.edit().putString("waiting_on", "1.0.0").putLong("waiting_from", System.currentTimeMillis() - ms).commit()

    @Test
    fun whatAnUpdateWaitsFor() {
        fun enough(resting: Boolean = false, hidden: Boolean = true, playing: Boolean = false, sleepTimer: Boolean = false, hours: Long = 0) =
            quietEnough(resting, hidden, playing, sleepTimer, hours * hour)
        // At rest it goes in at once, whatever was left on the screen.
        assertTrue(enough(resting = true))
        assertTrue(enough(resting = true, hidden = false))
        // Someone in another app is left alone for a day, and a film for three.
        assertFalse(enough(hours = 23))
        assertTrue(enough(hours = 24))
        assertFalse(enough(playing = true, hours = 71))
        assertFalse(enough(resting = true, playing = true, hours = 71))
        assertTrue(enough(playing = true, hours = 72))
        // Never over the home, and never while the sleep timer runs, which ends by itself.
        assertFalse(enough(hidden = false, hours = 1000))
        assertFalse(enough(sleepTimer = true, hours = 1000))
        assertFalse(enough(resting = true, sleepTimer = true))
    }

    @Test
    fun aPersonWhoAsksToBeToldFirstDecidesEachStep() {
        val updates = manager()
        updates.choose(UpdateMode.Tell)
        // Not even at the best of times, and not after any wait.
        tv = TvNow(screensaver = true)
        waitedFor(100 * hour)
        assertFalse(updates.goesIn())
        screen.setIsInteractive(false)
        updates.noteScreenOff()
        Thread.sleep(300)
        assertTrue("${updates.state.value}", updates.state.value is UpdateState.Ready)
        screen.setIsInteractive(true)
        // With a network, so only the choice holds it back. One that was found is not downloaded, and one whose download failed is not tried again.
        val network = context.getSystemService(ConnectivityManager::class.java)
        shadowOf(network).setNetworkCapabilities(network.activeNetwork, ShadowNetworkCapabilities.newInstance().also { shadowOf(it).addCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET) })
        val found = UpdateState.Available(release.copy(sha256 = "0"))
        updates.set(found)
        runBlocking { updates.tick() }
        assertEquals(found, updates.state.value)
        val failed = UpdateState.Failed("Cause.", Next.WhenAsked, release, 1L, "Cause.")
        updates.set(failed)
        runBlocking { updates.tick() }
        assertEquals(failed, updates.state.value)
        updates.choose(UpdateMode.Install)
        assertEquals(Next.Later, (updates.state.value as UpdateState.Failed).next)
        updates.set(found)
        runBlocking { updates.tick() }
        assertTrue("${updates.state.value}", updates.state.value is UpdateState.Failed)
        updates.set(UpdateState.Ready(release, file, hash, updates.currentPath()))
        updates.choose(UpdateMode.Install)
        assertTrue(updates.goesIn())
    }

    @Test
    fun aChoiceThatIsOnlySteppedOverDoesNothing() {
        val updates = manager()
        updates.choose(UpdateMode.Off)
        tv = TvNow(screensaver = true)
        updates.setMode(UpdateMode.Install)
        assertFalse(updates.goesIn())
        ShadowSystemClock.advanceBy(Duration.ofSeconds(11))
        assertTrue(updates.goesIn())
    }

    @Test
    fun aPressOnThePhoneInstallsWithoutOpeningLoungeOverAnotherApp() {
        for (inFront in listOf(false, true)) {
            prefs.edit().remove(UpdateManager.KEY_RETURN).commit()
            val updates = manager()
            updates.choose(UpdateMode.Tell)
            updates.noteOnScreen(true)
            if (!inFront) updates.noteOnScreen(false)
            updates.interact(Robolectric.buildActivity(Activity::class.java).get(), scope)
            updates.until { it is UpdateState.Installing }
            assertEquals(inFront, prefs.contains(UpdateManager.KEY_RETURN))
        }
    }

    @Test
    fun theOlderSwitchForTheCheckIsKeptAndAChoiceOutlivesARestart() {
        assertEquals(UpdateMode.Install, manager().mode.value)
        prefs.edit().putBoolean("auto", false).commit()
        val updates = manager()
        assertEquals(UpdateMode.Off, updates.mode.value)
        updates.choose(UpdateMode.Tell)
        assertEquals(UpdateMode.Tell, manager().mode.value)
    }

    @Test
    fun onlyAVersionThatReplacedAnotherCameAsAnUpdate() {
        val first = UpdateManager(context, power, "1.0.0")
        assertFalse(first.cameAsUpdate())
        assertFalse(first.cameAsUpdate())
        // It stays one over restarts, until the next takes its place.
        repeat(2) { assertTrue(UpdateManager(context, power, "1.1.0").cameAsUpdate()) }
    }

    @Test
    fun aFilmInAnotherAppIsNotInterrupted() {
        val updates = manager()
        audio.setIsMusicActive(true)
        assertFalse(updates.goesIn())
        // A session counts too, for a film that is muted.
        audio.setIsMusicActive(false)
        tv = TvNow(playing = true)
        waitedFor(30 * hour)
        assertFalse(updates.goesIn())
        tv = TvNow()
        power.sleepTimer.set(30)
        assertFalse(updates.goesIn())
        power.sleepTimer.cancel()
        assertTrue(updates.goesIn())
        updates.noteForeground(true)
        assertFalse(updates.goesIn())
    }

    @Test
    fun anUpdateReachesATvThatAlwaysPlaysAndCountsItsWaitOverRestartsAndReleases() {
        audio.setIsMusicActive(true)
        assertFalse(manager().goesIn())
        val from = prefs.getLong("waiting_from", 0)
        assertTrue(from > 0)
        val again = manager()
        assertFalse(again.goesIn())
        assertEquals(from, prefs.getLong("waiting_from", 0))
        waitedFor(73 * hour)
        assertTrue(again.goesIn())
        // Turning updates on again starts the wait afresh, and so does the version it led to.
        again.choose(UpdateMode.Install)
        assertFalse(again.goesIn())
        prefs.edit().putString("waiting_on", "0.9.0").putLong("waiting_from", 1).commit()
        assertFalse(again.goesIn())
    }

    @Test
    fun theScreensaverIsAGoodTimeAndLoungeThatIsNotWorkingWaitsForNone() {
        val updates = manager()
        assertFalse(updates.goesIn())
        tv = TvNow(screensaver = true)
        assertTrue(updates.goesIn())
        tv = TvNow(working = false, playing = true)
        assertTrue(updates.goesIn())
    }

    @Test
    fun anUpdateGoesInAsTheScreenGoesOffOnceTheFilmHasStopped() {
        val updates = manager()
        updates.noteOnScreen(true)
        updates.noteOnScreen(false)
        audio.setIsMusicActive(true)
        // An app that goes on saying it plays is not believed without sound.
        tv = TvNow(playing = true)
        screen.setIsInteractive(false)
        updates.noteScreenOff()
        assertTrue(ShadowPowerManager.getLatestWakeLock().isHeld)
        Thread.sleep(300)
        assertTrue("${updates.state.value}", updates.state.value is UpdateState.Ready)
        audio.setIsMusicActive(false)
        updates.until { it is UpdateState.Installing }
        // The other app is what the person comes back to.
        assertFalse(prefs.contains(UpdateManager.KEY_RETURN))
    }

    @Test
    fun aTvThatSleepsOnLoungeComesBackToIt() {
        // Android may take Lounge off the screen before the install or while it runs.
        for (first in listOf(true, false)) {
            prefs.edit().remove(UpdateManager.KEY_RETURN).commit()
            screen.setIsInteractive(true)
            val updates = manager()
            updates.noteOnScreen(true)
            updates.noteForeground(true)
            screen.setIsInteractive(false)
            if (first) updates.noteOnScreen(false)
            updates.noteScreenOff()
            updates.until { it is UpdateState.Installing }
            if (!first) updates.noteOnScreen(false)
            assertTrue("$first", prefs.contains(UpdateManager.KEY_RETURN))
        }
    }

    /** Whether an alarm waits to open Lounge again. */
    private fun alarmSet() = shadowOf(context.getSystemService(AlarmManager::class.java)).scheduledAlarms.isNotEmpty()

    @Test
    fun aTvTurnedOffUnderTheScreensaverComesBackToLounge() {
        // Android may say that the screensaver is up before the home leaves the screen or after.
        for (saidFirst in listOf(true, false)) {
            prefs.edit().remove(UpdateManager.KEY_RETURN).commit()
            screen.setIsInteractive(true)
            val updates = manager()
            updates.noteOnScreen(true)
            if (saidFirst) updates.noteScreensaver(true)
            updates.noteOnScreen(false)
            if (!saidFirst) updates.noteScreensaver(true)
            screen.setIsInteractive(false)
            updates.noteScreensaver(false)
            updates.noteScreenOff()
            updates.until { it is UpdateState.Installing }
            assertTrue("$saidFirst", prefs.contains(UpdateManager.KEY_RETURN))
        }
    }

    @Test
    fun aTvThatWokeInAnotherAppStaysThere() {
        val updates = manager()
        updates.set(UpdateState.UpToDate(0))
        updates.noteOnScreen(true)
        screen.setIsInteractive(false)
        updates.noteOnScreen(false)
        updates.noteScreenOff()
        // An app's button on the remote wakes the TV in that app, and Lounge is not seen.
        screen.setIsInteractive(true)
        updates.noteScreenOn()
        updates.set(UpdateState.Ready(release, file, hash, updates.currentPath()))
        screen.setIsInteractive(false)
        updates.noteScreenOff()
        updates.until { it is UpdateState.Installing }
        assertFalse(prefs.contains(UpdateManager.KEY_RETURN))
        assertFalse(alarmSet())
    }

    @Test
    fun anInstallThatNeverStartsLeavesNothingToOpenLounge() {
        loungeIsTheHome()
        // The download is spoilt after its check, as the alarm that brings Lounge back is set.
        var alarms = 0
        val spoiling = object : ContextWrapper(context) {
            override fun getSystemService(name: String): Any? {
                if (name == Context.ALARM_SERVICE && alarms++ == 0) file.appendText("damaged")
                return super.getSystemService(name)
            }
        }
        val updates = manager(on = spoiling)
        updates.noteOnScreen(true)
        screen.setIsInteractive(false)
        updates.noteOnScreen(false)
        updates.noteScreenOff()
        updates.until { it is UpdateState.Failed }
        assertTrue(alarms > 0)
        assertFalse(alarmSet())
        assertFalse(prefs.contains(UpdateManager.KEY_RETURN))
    }

    @Test
    fun anUpdateUnderTheScreensaverComesBackToWhatWasBehindIt() {
        val updates = manager()
        updates.noteOnScreen(true)
        updates.noteScreensaver(true)
        updates.noteOnScreen(false)
        tv = TvNow(screensaver = true)
        assertTrue(updates.goesIn())
        assertTrue(prefs.contains(UpdateManager.KEY_RETURN))
        // The person comes back to the home, goes to another app and leaves the TV to its screensaver there.
        prefs.edit().remove(UpdateManager.KEY_RETURN).commit()
        updates.noteScreensaver(false)
        updates.noteOnScreen(true)
        updates.noteOnScreen(false)
        ShadowSystemClock.advanceBy(Duration.ofMinutes(10))
        updates.noteScreensaver(true)
        assertTrue(updates.goesIn())
        assertFalse(prefs.contains(UpdateManager.KEY_RETURN))
        // Turned off under a screensaver over the home, the TV wakes in another app and stays there.
        updates.noteOnScreen(true)
        updates.noteScreensaver(true)
        updates.noteOnScreen(false)
        updates.set(UpdateState.UpToDate(0))
        screen.setIsInteractive(false)
        updates.noteScreenOff()
        screen.setIsInteractive(true)
        updates.set(UpdateState.Ready(release, file, hash, updates.currentPath()))
        tv = TvNow()
        waitedFor(25 * hour)
        assertTrue(updates.goesIn())
        assertFalse(prefs.contains(UpdateManager.KEY_RETURN))
    }

    @Test
    fun anAlarmOpensLoungeWhereTheTvDoesNotTellItOfItsUpdate() {
        loungeIsTheHome()
        fun sleeps(): UpdateManager {
            screen.setIsInteractive(true)
            val updates = manager()
            updates.noteOnScreen(true)
            screen.setIsInteractive(false)
            updates.noteOnScreen(false)
            updates.noteScreenOff()
            updates.until { it is UpdateState.Installing }
            return updates
        }
        assertFalse(alarmSet())
        sleeps()
        assertTrue(alarmSet())
        val opens = shadowOf(shadowOf(context.getSystemService(AlarmManager::class.java)).scheduledAlarms.single().operation).savedIntent
        assertTrue("$opens", opens.hasCategory(Intent.CATEGORY_HOME))
        // Told of the update after all, Lounge opens at once and the alarm goes.
        UpdatedReceiver().onReceive(context, Intent(Intent.ACTION_MY_PACKAGE_REPLACED))
        assertTrue(shadowOf(context).nextStartedActivity.hasCategory(Intent.CATEGORY_HOME))
        assertFalse(alarmSet())
        // It goes as well once Lounge is on the screen in the new version, and after an install that failed.
        sleeps()
        manager().noteOnScreen(true)
        assertFalse(alarmSet())
        val updates = sleeps()
        runBlocking { withTimeout(10_000) { while (updates.session() <= 0) delay(5) } }
        updates.onInstallResult(updates.session(), PackageInstaller.STATUS_FAILURE_ABORTED, null, null)
        assertFalse(alarmSet())
    }

    private fun loungeIsTheHome() = shadowOf(context.packageManager).addResolveInfoForIntent(
        Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_HOME),
        ResolveInfo().apply { activityInfo = ActivityInfo().apply { packageName = context.packageName; name = "Home" } },
    )

    /** Lounge in front with a press on its update, until Android has the install. */
    private fun pressed(): UpdateManager {
        val updates = manager()
        updates.noteOnScreen(true)
        updates.noteForeground(true)
        updates.interact(Robolectric.buildActivity(Activity::class.java).get(), scope)
        runBlocking { withTimeout(10_000) { while (updates.session() <= 0) delay(5) } }
        updates.until { it is UpdateState.Installing }
        return updates
    }

    private fun UpdateManager.session() = ReflectionHelpers.getField<Int>(this, "activeSession")

    @Test
    fun anUpdateThePersonStartsOpensLoungeAgainUnlessTheyLeave() {
        loungeIsTheHome()
        val updates = pressed()
        runBlocking { withTimeout(10_000) { while (!alarmSet()) delay(5) } }
        updates.noteOnScreen(false)
        assertFalse(alarmSet())
        assertFalse(prefs.contains(UpdateManager.KEY_RETURN))
    }

    @Test
    fun anUpdateAndroidAsksAboutOpensLoungeAgainOnceThePersonHasAnswered() {
        loungeIsTheHome()
        val updates = pressed()
        runBlocking { withTimeout(10_000) { while (!alarmSet()) delay(5) } }
        // While Android's dialog is up nothing goes in, however long it is read.
        updates.onInstallResult(updates.session(), PackageInstaller.STATUS_PENDING_USER_ACTION, null, Intent("confirm"))
        assertTrue("${updates.state.value}", updates.state.value is UpdateState.NeedsConfirmation)
        assertFalse(alarmSet())
        updates.noteForeground(true)
        assertTrue(alarmSet())
        // Gone to another app before the update is in, the person is left there.
        updates.noteOnScreen(false)
        assertFalse(alarmSet())
        updates.noteOnScreen(true)
        updates.noteForeground(true)
        assertTrue(alarmSet())
        // They answered no.
        updates.onInstallResult(updates.session(), PackageInstaller.STATUS_FAILURE_ABORTED, null, null)
        assertFalse(alarmSet())
        assertFalse(prefs.contains(UpdateManager.KEY_RETURN))
    }

    @Test
    fun anUpdateThatWaitsForAPressSetsNoAlarm() {
        loungeIsTheHome()
        val updates = manager()
        updates.noteOnScreen(true)
        updates.set(UpdateState.NeedsConfirmation(release, file, Intent("confirm")))
        updates.noteForeground(true)
        assertFalse(alarmSet())
    }

    @Test
    fun anInstallNothingComesOfCanBeTriedAgain() {
        for (auto in listOf(false, true)) {
            prefs.edit().remove("failed_tag").putBoolean("auto", auto).commit()
            val updates = manager(timeoutMs = 1_500)
            runBlocking { updates.install(interactive = true) }
            assertTrue("${updates.state.value}", updates.state.value is UpdateState.Installing)
            updates.until { it is UpdateState.Failed }
            val failed = updates.state.value as UpdateState.Failed
            assertEquals(release to (if (auto) Next.Later else Next.WhenAsked), failed.release to failed.next)
            assertTrue(failed.message, failed.message.startsWith(context.getString(R.string.update_manager_install_unfinished)))
        }
    }

    @Test
    fun noRoomOnTheTvIsNotOneOfTheReleasesTriesAndAnyOtherRefusalIs() {
        prefs.edit().remove("failed_tag").remove("failed_tries").commit()
        val updates = manager()
        fun refusedWith(status: Int) {
            updates.set(UpdateState.Ready(release, file, hash, updates.currentPath()))
            runBlocking { updates.install(interactive = true) }
            val session = context.packageManager.packageInstaller.mySessions.last().sessionId
            updates.onInstallResult(session, status, null, null)
            updates.until { it is UpdateState.Failed }
        }
        repeat(Failures.MAX_TRIES + 1) { refusedWith(PackageInstaller.STATUS_FAILURE_STORAGE) }
        assertEquals(0, prefs.getInt("failed_tries", 0))
        assertEquals(context.getString(R.string.update_manager_install_no_space), (updates.state.value as UpdateState.Failed).message)
        repeat(2) { refusedWith(PackageInstaller.STATUS_FAILURE) }
        assertEquals(2, prefs.getInt("failed_tries", 0))
        refusedWith(PackageInstaller.STATUS_FAILURE_ABORTED)
        assertEquals(Failures.MAX_TRIES, prefs.getInt("failed_tries", 0))
    }

    @Test
    fun anInstallThatWasAnsweredIsLeftAsItEnded() {
        val updates = manager(timeoutMs = 1_500)
        runBlocking { updates.install(interactive = true) }
        val session = context.packageManager.packageInstaller.mySessions.last().sessionId
        updates.onInstallResult(session, PackageInstaller.STATUS_FAILURE_STORAGE, null, null)
        Thread.sleep(2_000)
        assertEquals(context.getString(R.string.update_manager_install_no_space), (updates.state.value as UpdateState.Failed).message)
    }
}

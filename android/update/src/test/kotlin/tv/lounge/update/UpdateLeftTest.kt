package tv.lounge.update

import android.app.Activity
import android.content.Intent
import java.io.File
import java.net.ServerSocket
import java.security.MessageDigest
import kotlin.concurrent.thread
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import tv.lounge.power.PowerSetup

/** A download whose screen is left before it is done. */
@RunWith(RobolectricTestRunner::class)
class UpdateLeftTest {
    private val body = ByteArray(1_000_000) { (it * 31).toByte() }
    private val context = RuntimeEnvironment.getApplication()
    private val updates = UpdateManager(context, PowerSetup(context), "1.0.0")
    private val screen = CoroutineScope(Job() + Dispatchers.Default)
    private val release = Release(Version.parse("9.0.0")!!, "v9.0.0", "lounge.apk", "http://127.0.0.1:${serve()}/a", body.size.toLong(), MessageDigest.getInstance("SHA-256").digest(body).joinToString("") { "%02x".format(it) }, null, "", "")

    /** Serves [body] in pieces, so there is time to leave in the middle. */
    private fun serve(): Int {
        val server = ServerSocket(0)
        thread(isDaemon = true) {
            val socket = server.accept()
            val request = socket.getInputStream().bufferedReader()
            while (request.readLine()?.isNotEmpty() == true) Unit
            val out = socket.getOutputStream()
            out.write("HTTP/1.1 200 OK\r\nContent-Length: ${body.size}\r\nConnection: close\r\n\r\n".toByteArray())
            for (at in body.indices step 100_000) {
                out.write(body, at, minOf(100_000, body.size - at))
                out.flush()
                Thread.sleep(40)
            }
            socket.close()
        }
        return server.localPort
    }

    private fun leaveMidway() = runBlocking {
        withTimeout(10_000) { while (((updates.state.value as? UpdateState.Downloading)?.progress ?: 0f) < 0.3f) delay(5) }
        screen.cancel()
        withTimeout(20_000) { while (updates.state.value is UpdateState.Downloading) delay(5) }
    }

    @Suppress("UNCHECKED_CAST")
    private fun set(state: UpdateState) {
        (UpdateManager::class.java.getDeclaredField("_state").apply { isAccessible = true }.get(updates) as MutableStateFlow<UpdateState>).value = state
    }

    private fun found() = set(UpdateState.Available(release))

    @Test
    fun aDownloadGoesOnWhenTheScreenIsLeftAndWaitsToBeInstalled() {
        found()
        updates.noteOnScreen(true)
        updates.interact(Robolectric.buildActivity(Activity::class.java).get(), screen)
        updates.noteOnScreen(false)
        leaveMidway()
        Thread.sleep(200)
        assertTrue("${updates.state.value}", updates.state.value is UpdateState.Ready)
        // Lounge does not open again by itself over the app the person went to.
        assertFalse(context.getSharedPreferences(UpdateManager.PREFS, 0).contains(UpdateManager.KEY_RETURN))
    }

    @Test
    fun aDownloadThereIsNoRoomForIsNotBegunAndIsNotOneOfTheReleasesTries() {
        val network = context.getSystemService(android.net.ConnectivityManager::class.java)
        shadowOf(network).setNetworkCapabilities(network.activeNetwork, org.robolectric.shadows.ShadowNetworkCapabilities.newInstance().also { shadowOf(it).addCapability(android.net.NetworkCapabilities.NET_CAPABILITY_INTERNET) })
        val prefs = context.getSharedPreferences(UpdateManager.PREFS, 0)
        val old = File(File(context.noBackupFilesDir, "updates").apply { mkdirs() }, "lounge-8.apk").apply { writeText("an earlier release") }
        // Larger than any storage, and from an address that would fail if it were asked.
        val huge = release.copy(apkName = "lounge-9.apk", apkUrl = "http://127.0.0.1:1/a", apkSize = 1L shl 60)
        repeat(Failures.MAX_TRIES + 1) {
            val ended = runBlocking { updates.download(huge) }
            assertEquals(context.getString(R.string.update_manager_not_stored), (ended as UpdateState.Failed).cause)
        }
        assertEquals(0, prefs.getInt("failed_tries", 0))
        // What the earlier release left was cleared first, to make what room there is.
        assertFalse(old.exists())
        // A download that fails for another reason is still one of the tries.
        runBlocking { updates.download(release.copy(apkName = "lounge-9.apk", apkUrl = "http://127.0.0.1:1/a")) }
        assertEquals(1, prefs.getInt("failed_tries", 0))
    }

    @Test
    fun aPersonWhoDecidesEachStepIsAskedAgainAfterTheDownload() {
        updates.setMode(UpdateMode.Tell)
        found()
        updates.noteOnScreen(true)
        updates.interact(Robolectric.buildActivity(Activity::class.java).get(), screen)
        runBlocking { withTimeout(20_000) { while (updates.state.value !is UpdateState.Ready) delay(5) } }
        Thread.sleep(200)
        // An install would have asked for the way back, or failed on a file that is no app.
        assertTrue("${updates.state.value}", updates.state.value is UpdateState.Ready)
        assertFalse(context.getSharedPreferences(UpdateManager.PREFS, 0).contains(UpdateManager.KEY_RETURN))
    }

    @Test
    fun anInstallUnderWayWhenTheScreenIsLeftDoesNotOpenLoungeAgain() {
        val prefs = context.getSharedPreferences(UpdateManager.PREFS, 0)
        for ((state, kept) in listOf(UpdateState.Installing(release) to false, UpdateState.NeedsConfirmation(release, File("x"), Intent()) to true)) {
            prefs.edit().putLong(UpdateManager.KEY_RETURN, 1L).commit()
            set(state)
            updates.noteOnScreen(false)
            assertEquals("$state", kept, prefs.contains(UpdateManager.KEY_RETURN))
        }
    }

    @Test
    fun aDownloadThatIsCalledOffIsNotAFailedOne() {
        screen.launch { updates.download(release) }
        leaveMidway()
        assertTrue("${updates.state.value}", updates.state.value is UpdateState.Available)
        val kept = context.getSharedPreferences(UpdateManager.PREFS, 0).all.keys
        assertFalse("$kept", kept.any { "fail" in it })
    }
}

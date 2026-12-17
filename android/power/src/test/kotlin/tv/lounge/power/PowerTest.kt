package tv.lounge.power

import java.math.BigInteger
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.security.KeyPairGenerator
import java.security.interfaces.RSAPublicKey
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment

@RunWith(RobolectricTestRunner::class)
class PowerTest {
    private val resources get() = RuntimeEnvironment.getApplication().resources

    @Test
    fun androidPublicKeyLayoutMatchesAdb() {
        val gen = KeyPairGenerator.getInstance("RSA")
        gen.initialize(2048)
        val pub = gen.generateKeyPair().public as RSAPublicKey
        val bytes = AdbKeys.encodeAndroidPublicKey(pub)
        assertEquals(4 + 4 + 256 + 256 + 4, bytes.size)

        val b = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN)
        assertEquals(64, b.int)
        val n0inv = b.int.toLong() and 0xffffffffL
        val modulus = ByteArray(256).also { b.get(it) }
        val rr = ByteArray(256).also { b.get(it) }
        assertEquals(65537, b.int)

        val n = BigInteger(1, modulus.reversedArray())
        assertEquals(pub.modulus, n)
        // n0inv is -n^-1 mod 2^32: n * n0inv + 1 must be divisible by 2^32.
        val r32 = BigInteger.ONE.shiftLeft(32)
        assertEquals(BigInteger.ZERO, n.multiply(BigInteger.valueOf(n0inv)).add(BigInteger.ONE).mod(r32))
        assertEquals(BigInteger.ONE.shiftLeft(4096).mod(n), BigInteger(1, rr.reversedArray()))
    }

    @Test
    fun exitCodeMarkerIsSplitOff() {
        val r = AdbBackend.parseResult("Success\r\n__rc=0\r\n")
        assertTrue(r.ok)
        assertEquals("Success", r.output)
        val f = AdbBackend.parseResult("Error: unknown command\n__rc=255\n")
        assertEquals(255, f.exitCode)
        assertEquals("Error: unknown command", f.output)
        assertEquals(-1, AdbBackend.parseResult("no marker").exitCode)
    }

    @Test
    fun onlyThisDevicesDaemonIsTrusted() {
        val banner = "device::ro.product.name=kirkwood;ro.product.model=Google TV Streamer;ro.product.device=kirkwood;features=shell_v2,cmd"
        assertTrue(AdbClient.bannerIsThisDevice(banner, "kirkwood", "Google TV Streamer", "kirkwood"))
        assertFalse(AdbClient.bannerIsThisDevice(banner, "kirkwood", "Other TV", "kirkwood"))
        assertFalse(AdbClient.bannerIsThisDevice("device::features=shell_v2", "kirkwood", "Google TV Streamer", "kirkwood"))
        assertFalse(AdbClient.bannerIsThisDevice("host::ro.product.name=kirkwood", "kirkwood", "Google TV Streamer", "kirkwood"))

        assertEquals(true, AdbClient.tcpPortMatches("5555", null, 5555))
        assertEquals(true, AdbClient.tcpPortMatches(null, "5555", 5555))
        assertEquals(false, AdbClient.tcpPortMatches("-1", "5555", 5555))
        assertEquals(false, AdbClient.tcpPortMatches("7000", null, 5555))
        assertNull(AdbClient.tcpPortMatches(null, null, 5555))
    }

    @Test
    fun onlyTheWaitsOfferedBecomeACommand() {
        assertEquals("settings put system screen_off_timeout 600000", PowerSetup.screensaverCommand(10))
        assertNull(PowerSetup.screensaverCommand(7))
        assertNull(PowerSetup.screensaverCommand(-1))
    }

    @Test
    fun theScreensaversWaitIsReadInMinutesAndNeverIsNotAWait() {
        assertEquals(10, PowerSetup.waitInMinutes(600_000))
        assertEquals(1, PowerSetup.waitInMinutes(15_000))
        assertNull(PowerSetup.waitInMinutes(Int.MAX_VALUE))
        assertNull(PowerSetup.waitInMinutes(-1))
        assertNull(PowerSetup.waitInMinutes(0))
    }

    @Test
    fun aPressStepsToTheNextWaitOfferedFromWhereverTheTvIs() {
        assertEquals(15, PowerSetup.nextWait(10, forward = true))
        assertEquals(5, PowerSetup.nextWait(10, forward = false))
        // A wait the TV was given elsewhere moves to its neighbours, and the ends go round.
        assertEquals(5, PowerSetup.nextWait(3, forward = true))
        assertEquals(2, PowerSetup.nextWait(3, forward = false))
        assertEquals(1, PowerSetup.nextWait(120, forward = true))
        assertEquals(60, PowerSetup.nextWait(120, forward = false))
        assertEquals(60, PowerSetup.nextWait(1, forward = false))
        assertEquals(1, PowerSetup.nextWait(null, forward = true))
    }

    @Test
    fun theScreensaverFlagIsReadFromTheActionOutput() {
        assertEquals("0", PowerSetup.previousScreensaverEnabled("0"))
        assertEquals("null", PowerSetup.previousScreensaverEnabled("null\n"))
        assertNull(PowerSetup.previousScreensaverEnabled("Error: permission denied"))
        assertNull(PowerSetup.previousScreensaverEnabled(""))
    }

    @Test
    fun cecDevicesComeOutOfDumpsys() {
        val dump = """
            mDeviceInfos:
                CEC: logical_address: 0x00 device_type: 0 cec_version: 5 vendor_id: 7173227 display_name: Living Room TV power_status: 1 physical_address: 0x0000 port_id: -1
                CEC: logical_address: 0x08 device_type: 4 cec_version: 6 vendor_id: 6673 display_name: Living Room TV power_status: 0 physical_address: 0x4000 port_id: 0
                CEC: logical_address: 0x04 device_type: 4 cec_version: 5 vendor_id: 1 display_name: PlayStation 5 power_status: 1 physical_address: 0x1000 port_id: 1
        """.trimIndent()
        val devices = PowerSetup.parseCecDevices(dump, resources)
        assertEquals(listOf(0, 4, 8), devices.map { it.logicalAddress })
        assertTrue(devices[0].isTv)
        assertEquals("PlayStation 5", devices[1].name)
        assertEquals(0x1000, devices[1].physicalAddress)
        assertTrue(devices[2].isOn)
    }

    @Test
    fun googleTvsOwnHomesComeBeforeLounge() {
        val homes = listOf(
            HomeApp("com.google.android.apps.tv.launcherx", "Google TV Home", priority = 2, enabled = true, appEnabled = true),
            HomeApp("com.google.android.tungsten.setupwraith", "Setup", priority = 1, enabled = true, appEnabled = true),
            HomeApp("com.example.launcher", "Another launcher", priority = 0, enabled = true, appEnabled = true),
            HomeApp("com.google.android.tvrecommendations", "Old home", priority = 3, enabled = false, appEnabled = false),
        )
        assertEquals(listOf("com.google.android.apps.tv.launcherx", "com.google.android.tungsten.setupwraith"), PowerSetup.outranking(homes, ownPriority = 0).map { it.packageName })
        assertEquals(emptyList<HomeApp>(), PowerSetup.outranking(homes, ownPriority = 3))
    }

    @Test
    fun onlyWholeAppsSwitchedOffAreOfferedBack() {
        val homes = listOf(
            HomeApp("com.google.android.apps.tv.launcherx", "Google TV Home", priority = 2, enabled = false, appEnabled = false),
            HomeApp("com.example.setup", "Setup", priority = 1, enabled = false, appEnabled = true),
        )
        assertEquals(listOf("com.google.android.apps.tv.launcherx"), PowerSetup.switchedOff(homes).map { it.packageName })
    }

    @Test
    fun aSuccessDropsWhatItUndoes() {
        val done = PowerResult(true, "")
        val off = PowerSetup.withResult(emptyMap(), "home_off_com.x", done)
        assertEquals(setOf("home_off_com.x"), off.keys)
        // Turning the home back on undoes turning it off.
        assertEquals(setOf("home_on_com.x"), PowerSetup.withResult(off, "home_on_com.x", done).keys)
        // A failure undoes nothing.
        assertEquals(setOf("home_off_com.x", "home_on_com.x"), PowerSetup.withResult(off, "home_on_com.x", PowerResult(false, "exit 1")).keys)
        assertEquals(setOf("animations_reset"), PowerSetup.withResult(mapOf("animations" to done), "animations_reset", done).keys)
        assertEquals(setOf("animations", "usage"), PowerSetup.withResult(mapOf("animations" to done), "usage", done).keys)
    }

    @Test
    fun didntTakeOnlyWhenTheCheckRightAfterFoundNoChange() {
        val done = PowerResult(true, "")
        val ran = mapOf("home" to done)
        val notTaken = PowerSetup.withTook(ran, "home", false).getValue("home")
        assertTrue(PowerSetup.didntTake(false, notTaken))
        assertFalse(PowerSetup.didntTake(true, notTaken))
        // It took, and something else undid it later.
        val took = PowerSetup.withTook(ran, "home", true).getValue("home")
        assertFalse(PowerSetup.didntTake(false, took))
        // Nothing was read after it ran.
        assertFalse(PowerSetup.didntTake(false, done))
        val failed = mapOf("home" to PowerResult(false, "exit 1"))
        assertEquals(failed, PowerSetup.withTook(failed, "home", false))
    }

    @Test
    fun aFailedConnectKeepsItsReasonUntilSomethingChanges() {
        val failed = PowerStatus.Failed(resources.getString(R.string.backends_tls))
        assertEquals(failed, PowerSetup.keptFailure(PowerStatus.NotPaired, failed))
        assertEquals(PowerStatus.NotPaired, PowerSetup.keptFailure(PowerStatus.NotPaired, null))
        assertEquals(PowerStatus.Ready("adb"), PowerSetup.keptFailure(PowerStatus.Ready("adb"), failed))
        val off = PowerStatus.Unavailable(resources.getString(R.string.power_setup_debugging_off), debuggingOff = true)
        assertEquals(off, PowerSetup.keptFailure(off, failed))
    }

    @Test
    fun aFailedCommandIsSaidInASentence() {
        val refused = "Exception occurred while executing 'grant':\njava.lang.SecurityException: grantRuntimePermission: Neither user 2000 nor current process has android.permission.GRANT_RUNTIME_PERMISSIONS."
        assertTrue(PowerSetup.failureSentence(resources, refused).startsWith("This TV doesn't let USB debugging do that."))
        assertTrue(PowerSetup.failureSentence(resources, "cmd: Can't find service: hdmi_control").startsWith("This TV's version of Android has no command for that"))
        assertEquals("Android protects that app, so it can't be turned off.", PowerSetup.failureSentence(resources, "Error: java.lang.IllegalArgumentException: Cannot disable a protected package: com.x"))
        // Nothing the shell printed is passed on.
        for (raw in listOf("", "Error: unknown failure 0x7f", "Failure [INSTALL_FAILED_VERSION_DOWNGRADE]")) {
            assertEquals("The TV didn't do that. Try again.", PowerSetup.failureSentence(resources, raw))
        }
    }

    @Test
    fun kidsModeHoldsEachAppInTurnAndOneRefusalDoesNotStopTheRest() {
        assertEquals(
            "pm suspend --user 0 'com.a' >/dev/null 2>&1; pm suspend --user 0 'com.b' >/dev/null 2>&1; true",
            PowerSetup.holdCommand(listOf("com.a", "com.b"), held = true, userId = 0),
        )
        assertEquals("pm unsuspend --user 10 'com.a' >/dev/null 2>&1; true", PowerSetup.holdCommand(listOf("com.a"), held = false, userId = 10))
    }

    @Test
    fun forceStopNamesTheUserQuotesThePackageAndNeverStopsLounge() {
        assertEquals("am force-stop --user 10 'a'\\''b'", PowerSetup.forceStopCommand("a'b", 10))
        val app = RuntimeEnvironment.getApplication()
        val power = PowerSetup(app)
        assertNull(power.forceStop(app.packageName, "Lounge"))
        val action = power.forceStop("tv.a", "Alpha")!!
        assertEquals("Force stop Alpha", action.title)
        assertTrue(action.command.startsWith("am force-stop --user ") && action.command.endsWith(" 'tv.a'"))
    }

    @Test
    fun theTvsWakefulnessIsReadFromItsPowerDump() {
        assertEquals("Awake", PowerSetup.wakefulnessIn("  mWakefulness=Awake\n"))
        assertEquals("Dreaming", PowerSetup.wakefulnessIn("mWakefulness=Dreaming"))
        assertEquals(null, PowerSetup.wakefulnessIn("Power Manager State:"))
    }

    @Test
    fun kidsModeClosesItsAppsAndBringsLoungeForwardWhenTheTimeIsUp() {
        assertEquals(
            "am force-stop --user 0 'com.a' >/dev/null 2>&1; am start --user 0 -a android.intent.action.MAIN -c android.intent.category.HOME -n 'tv.lounge/.Main' >/dev/null 2>&1; true",
            PowerSetup.kidsCloseCommand(listOf("com.a"), "tv.lounge/.Main", userId = 0),
        )
        // With nothing to close, Lounge still comes forward.
        assertEquals(
            "am start --user 10 -a android.intent.action.MAIN -c android.intent.category.HOME -n 'tv.lounge/.Main' >/dev/null 2>&1; true",
            PowerSetup.kidsCloseCommand(emptyList(), "tv.lounge/.Main", userId = 10),
        )
    }

    @Test
    fun homeCommandsNameTheUserAndQuoteThePackage() {
        assertEquals("pm disable-user --user 0 'com.google.android.apps.tv.launcherx'", PowerSetup.disableCommand("com.google.android.apps.tv.launcherx", 0))
        assertEquals("pm enable --user 10 'a'\\''b'", PowerSetup.enableCommand("a'b", 10))
        assertEquals("cmd package set-home-activity --user 10 tv.lounge/.Main", PowerSetup.homeCommand("tv.lounge/.Main", 10))
        assertEquals("pm grant --user 10 tv.lounge android.permission.READ_TV_LISTINGS", PowerSetup.grantCommand("tv.lounge", "android.permission.READ_TV_LISTINGS", 10))
    }

    /**
     * Runs the command that turns the key service on in a shell where `settings` keeps each value
     * in a file, and returns every list it wrote in turn, the switch, and what `appops` and then `pm` were asked.
     */
    private fun allowed(component: String, before: String?): Triple<List<String>, String, String> {
        val dir = java.nio.file.Files.createTempDirectory("settings").toFile()
        try {
            if (before != null) java.io.File(dir, "enabled_accessibility_services").writeText(before)
            val settings = "settings() { f=${dir.path}/\$3; case \$1 in get) if [ -f \"\$f\" ]; then cat \"\$f\"; else echo null; fi;; " +
                "put) printf %s \"\$4\" > \"\$f\"; printf '%s\\n' \"\$4\" >> \"\$f.puts\";; esac; }"
            val others = "sleep() { :; }; appops() { echo \"\$*\" >> ${dir.path}/asked; }; pm() { echo \"\$*\" >> ${dir.path}/asked; return 1; }"
            val process = ProcessBuilder("sh", "-c", "$settings; $others; ${PowerSetup.allowServiceCommand(component, userId = 0)}").redirectErrorStream(true).start()
            assertEquals(process.inputStream.readBytes().toString(Charsets.UTF_8), 0, process.waitFor())
            return Triple(
                java.io.File(dir, "enabled_accessibility_services.puts").readLines(),
                java.io.File(dir, "accessibility_enabled").readText(),
                java.io.File(dir, "asked").readText().trim(),
            )
        } finally {
            dir.deleteRecursively()
        }
    }

    @Test
    fun theKeyServiceIsTurnedOnBesideWhateverElseIsOn() {
        val lounge = "tv.lounge.launcher/tv.lounge.launcher.RemoteButtonService"
        val talkback = "com.google.android.marvin.talkback/.TalkBackService"
        fun after(before: String?) = allowed(lounge, before).let { (lists, switch, _) -> lists to switch }
        assertEquals(listOf(lounge) to "1", after(null))
        assertEquals(listOf(lounge) to "1", after(""))
        assertEquals(listOf("$talkback:$lounge") to "1", after(talkback))
        // Another app's service of a longer name is not taken for Lounge's.
        assertEquals(listOf("${lounge}Two:$lounge") to "1", after("${lounge}Two"))
    }

    @Test
    fun aKeyServiceListedAlreadyIsTakenOutAndPutBack() {
        val lounge = "tv.lounge.launcher/tv.lounge.launcher.RemoteButtonService"
        val talkback = "com.google.android.marvin.talkback/.TalkBackService"
        fun lists(before: String) = allowed(lounge, before).first
        assertEquals(listOf("", lounge), lists(lounge))
        assertEquals(listOf(talkback, "$lounge:$talkback"), lists("$lounge:$talkback"))
        assertEquals(listOf(talkback, "$talkback:$lounge"), lists("$talkback:$lounge"))
        assertEquals(listOf("$talkback:${lounge}Two", "$talkback:$lounge:${lounge}Two"), lists("$talkback:$lounge:${lounge}Two"))
    }

    @Test
    fun turningTheKeyServiceOnAsksForLoungeToStartByItselfAndToWriteTheSettingItself() {
        val lounge = "tv.lounge.launcher.debug/tv.lounge.launcher.RemoteButtonService"
        // A TV that refuses the grant still has the service turned on.
        assertEquals(
            "set tv.lounge.launcher.debug AUTO_START allow\ngrant --user 0 tv.lounge.launcher.debug android.permission.WRITE_SECURE_SETTINGS",
            allowed(lounge, null).third,
        )
    }
}

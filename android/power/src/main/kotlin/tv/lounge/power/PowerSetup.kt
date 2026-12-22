package tv.lounge.power

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.Resources
import android.provider.Settings
import androidx.annotation.StringRes
import java.io.File
import java.util.concurrent.atomic.AtomicLong
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

/** A shell action the helper is allowed to run, shown to the person before it runs. */
data class PowerAction(val id: String, val title: String, val detail: String, val command: String, val timeoutMs: Int = Privileged.DEFAULT_TIMEOUT_MS)

/** A value dropped into a shell command, quoted so it is one word whatever it contains. */
internal fun shellQuote(value: String): String = "'" + value.replace("'", "'\\''") + "'"

/** One thing the helper did, for the sheet and diagnostics. */
data class PowerLogEntry(val atMs: Long, val action: String, val command: String, val result: ShellResult?, val error: String?)

/**
 * A home screen on this device besides Lounge: [enabled] when Android can pick it now, [appEnabled]
 * false when its whole app is switched off.
 */
data class HomeApp(val packageName: String, val label: String, val priority: Int, val enabled: Boolean, val appEnabled: Boolean)

/** A CEC device the TV knows about, from `dumpsys hdmi_control`. */
data class CecDevice(val logicalAddress: Int, val type: Int, val name: String, val powerStatus: Int, val physicalAddress: Int) {
    val isTv: Boolean get() = logicalAddress == 0
    val isOn: Boolean get() = powerStatus == 0
}

/**
 * Power Setup: shell access through the device's own ADB daemon or Shizuku, for the few things an
 * app cannot do itself: the home role, its own optional accesses, HDMI-CEC. Every command is
 * whitelisted and logged.
 */
class PowerSetup(private val context: Context) {
    private val keys = AdbKeys(File(context.filesDir, "power"))
    private val adb = AdbBackend(AdbClient(keys), context)
    private val shizuku = ShizukuBackend(context)
    private val lock = Mutex()
    private val giveUpAt = AtomicLong(Long.MAX_VALUE)
    /** Why the last Connect failed, shown until the next try or a connection. */
    @Volatile private var pairFailure: PowerStatus.Failed? = null
    private val _status = MutableStateFlow<PowerStatus>(PowerStatus.Unavailable(context.getString(R.string.power_setup_checking)))
    private val _log = MutableStateFlow<List<PowerLogEntry>>(emptyList())
    private val _results = MutableStateFlow<Map<String, PowerResult>>(emptyMap())
    private val _running = MutableStateFlow<Set<String>>(emptySet())
    private val _applied = MutableStateFlow<Map<String, Boolean>>(emptyMap())
    /** Outlives every sheet, so work begun in one is finished and kept after Back. */
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val _accessGranted = MutableSharedFlow<Unit>(extraBufferCapacity = 1, onBufferOverflow = BufferOverflow.DROP_OLDEST)

    val status: StateFlow<PowerStatus> = _status.asStateFlow()
    val log: StateFlow<List<PowerLogEntry>> = _log.asStateFlow()
    /** How each action last went while Lounge has been running, by action id. */
    val results: StateFlow<Map<String, PowerResult>> = _results.asStateFlow()
    /** The actions [start] is running, by id. */
    val running: StateFlow<Set<String>> = _running.asStateFlow()
    /** Whether what each setup action sets up is so, by action id, as [recheck] last read it. */
    val applied: StateFlow<Map<String, Boolean>> = _applied.asStateFlow()
    /** Emits after one of Lounge's own accesses has been granted, so the app can read them again. */
    val accessGranted: SharedFlow<Unit> = _accessGranted.asSharedFlow()
    private val _ran = MutableSharedFlow<String>(extraBufferCapacity = 32, onBufferOverflow = BufferOverflow.DROP_OLDEST)

    /** Emits the id of each action that ran without an error, every time it does, whoever ran it. */
    val ran: SharedFlow<String> = _ran.asSharedFlow()
    val packageName: String get() = context.packageName
    val hasKey: Boolean get() = keys.exists

    /** The key's fingerprint as the device's prompt shows it. The first call makes the key, so it runs off the main thread. */
    suspend fun fingerprint(): String = withContext(Dispatchers.IO) { keys.fingerprint() }
    val shizukuInstalled: Boolean get() = shizuku.installed

    val adbEnabled: Boolean
        get() = runCatching { Settings.Global.getInt(context.contentResolver, Settings.Global.ADB_ENABLED, 0) == 1 }.getOrDefault(false)

    /** Finds out which backend works, without prompting anyone. With debugging off, nothing on the ADB port is adbd. */
    suspend fun refresh(): PowerStatus = lock.withLock {
        val s = when {
            shizuku.permitted -> PowerStatus.Ready("shizuku")
            !adbEnabled -> if (shizuku.installed) PowerStatus.Unavailable(context.getString(R.string.power_setup_shizuku_waiting)) else debuggingOff()
            adb.available() -> PowerStatus.Ready("adb")
            else -> PowerStatus.NotPaired
        }
        val shown = keptFailure(s, pairFailure)
        if (shown !is PowerStatus.Failed) pairFailure = null
        _status.value = shown
        shown
    }

    /**
     * Connects to the daemon and, if our key is new to it, waits while the person answers the
     * on-screen prompt. Returns the resulting status.
     */
    suspend fun pair(): PowerStatus = lock.withLock {
        withContext(Dispatchers.IO) {
            if (!adbEnabled) {
                return@withContext debuggingOff().also { _status.value = it }
            }
            giveUpAt.set(Long.MAX_VALUE)
            pairFailure = null
            val outcome = AdbClient(keys).connect(onWaitingForUser = { _status.value = PowerStatus.WaitingForApproval }, giveUpAt = giveUpAt)
            val s = when (outcome) {
                is AdbClient.Outcome.Online -> {
                    outcome.connection.close()
                    if (keyKept()) PowerStatus.Ready("adb") else PowerStatus.Failed(context.getString(R.string.power_setup_allowed_once))
                }
                AdbClient.Outcome.Refused -> PowerStatus.Failed(context.getString(R.string.backends_unreachable))
                AdbClient.Outcome.Unknown, AdbClient.Outcome.Denied -> PowerStatus.NotPaired
                is AdbClient.Outcome.TlsRequired -> PowerStatus.Failed(context.getString(R.string.backends_tls))
                is AdbClient.Outcome.NotThisDevice -> PowerStatus.Failed(context.getString(R.string.backends_not_this_tv))
                is AdbClient.Outcome.Error -> PowerStatus.Failed(context.getString(R.string.backends_dropped))
            }
            when (outcome) {
                is AdbClient.Outcome.TlsRequired -> outcome.detail
                is AdbClient.Outcome.NotThisDevice -> outcome.detail
                is AdbClient.Outcome.Error -> outcome.detail
                else -> null
            }?.let { android.util.Log.w("Lounge", "power setup: $it") }
            pairFailure = s as? PowerStatus.Failed
            _status.value = s
            s
        }
    }

    /**
     * Whether the TV knows Lounge's key on a new connection. A prompt allowed without "Always allow"
     * lets in only the connection that asked, and Android saves a kept key a moment after the prompt closes.
     */
    private suspend fun keyKept(): Boolean {
        repeat(KEY_CHECKS) { attempt ->
            if (attempt > 0) delay(KEY_CHECK_GAP_MS)
            when (val o = AdbClient(keys).connect(presentKey = false, connectTimeoutMs = 1_500)) {
                is AdbClient.Outcome.Online -> { o.connection.close(); return true }
                AdbClient.Outcome.Unknown, AdbClient.Outcome.Denied -> Unit
                // Not reaching the daemon says nothing about the key; the first action finds out.
                else -> return true
            }
        }
        return false
    }

    private fun debuggingOff() = PowerStatus.Unavailable(context.getString(R.string.power_setup_debugging_off), debuggingOff = true)

    fun requestShizuku(requestCode: Int) = shizuku.requestPermission(requestCode)

    /** The launcher's window has focus again: if the prompt was up, it has been answered. */
    fun noteWindowFocused() {
        if (_status.value == PowerStatus.WaitingForApproval) {
            giveUpAt.set(System.currentTimeMillis() + 3_000)
        }
    }

    /** Forgets the key so the device prompts again next time, and how each action went with it. */
    fun forget() {
        keys.forget()
        pairFailure = null
        _results.value = emptyMap()
        _status.value = PowerStatus.NotPaired
    }

    private fun backend(): Privileged? = when (val s = _status.value) {
        is PowerStatus.Ready -> if (s.backend == "shizuku") shizuku else adb
        else -> null
    }

    /** Runs [actions] in order, stopping at the first that fails; returns that one's result, or the last. */
    suspend fun runAll(actions: List<PowerAction>): ShellResult {
        var last = ShellResult(0, "")
        for (action in actions) {
            last = run(action)
            if (!last.ok) break
        }
        return last
    }

    /**
     * Runs [action] in Power Setup's own scope, so it finishes and keeps its result after the sheet
     * that asked has closed. One still running is not started again.
     */
    fun start(action: PowerAction) {
        var fresh = false
        _running.update { ids -> fresh = action.id !in ids; ids + action.id }
        if (!fresh) return
        scope.launch {
            try {
                runCatching { run(action) }
                recheck()
                _results.update { withTook(it, action.id, _applied.value[action.id]) }
            } finally {
                _running.update { it - action.id }
            }
        }
    }

    /** Runs [block] to its end in Power Setup's own scope, even when the sheet that asked closes first. */
    suspend fun <T> finish(block: suspend () -> T): T = scope.async { block() }.await()

    /** Reads again what is already so on the TV, for [applied]. */
    suspend fun recheck() = withContext(Dispatchers.IO) {
        _applied.value = (setupActions + normalAnimations).mapNotNull { a -> isApplied(a)?.let { a.id to it } }.toMap()
    }

    /** Runs one whitelisted action. A failure's raw reason goes to the log, and its sentence to [results]. */
    suspend fun run(action: PowerAction): ShellResult {
        // After a restart nothing is known until checked; with a key or Shizuku there, check now.
        val backend = backend() ?: (if (hasKey || shizuku.installed) refresh().let { backend() } else null)
            ?: throw PrivilegedException(context.getString(R.string.power_setup_not_connected)).also { keepResult(action, PowerResult(false, "", it.message)) }
        return try {
            val r = backend.run(action.command, action.timeoutMs)
            record(PowerLogEntry(System.currentTimeMillis(), action.title, action.command, r, null))
            if (!r.ok) android.util.Log.w("Lounge", "power setup: ${action.id} exited ${r.exitCode}: ${r.output.take(LOGGED_OUTPUT)}")
            keepResult(action, PowerResult(r.ok, r.output, if (r.ok) null else failureSentence(context.resources, r.output)))
            if (r.ok && (action.id == TV_LISTINGS || action.id == NOTIFICATIONS || action.id == USAGE || action.id == HOME_NETWORK)) _accessGranted.tryEmit(Unit)
            if (r.ok) _ran.tryEmit(action.id)
            r
        } catch (e: kotlinx.coroutines.CancellationException) {
            throw e
        } catch (e: Exception) {
            val failure = e as? PrivilegedException ?: PrivilegedException(context.getString(R.string.power_setup_did_not_run), e)
            android.util.Log.w("Lounge", "power setup: ${action.id} did not run", e)
            record(PowerLogEntry(System.currentTimeMillis(), action.title, action.command, null, listOfNotNull(failure.message, failure.cause?.message).joinToString(": ")))
            keepResult(action, PowerResult(false, "", failure.message))
            // A lost connection or a timeout says nothing about the pairing; only a refused key does.
            if (backend === adb && e is KeyNotApprovedException) _status.value = PowerStatus.NotPaired
            throw failure
        }
    }

    private fun record(entry: PowerLogEntry) {
        // Two commands can finish at once; update keeps both entries.
        _log.update { (it + entry).takeLast(60) }
    }

    private fun keepResult(action: PowerAction, result: PowerResult) {
        _results.update { withResult(it, action.id, result) }
    }

    /**
     * Whether what [action] sets up is already so, read from the system; null when that cannot be
     * told. Reads settings and the package list, so call it off the main thread.
     */
    fun isApplied(action: PowerAction): Boolean? = runCatching {
        val resolver = context.contentResolver
        fun scales() = listOf("window_animation_scale", "transition_animation_scale", "animator_duration_scale").map { Settings.Global.getFloat(resolver, it, 1f) }
        when (action.id) {
            HOME -> context.packageManager.resolveActivity(Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_HOME), PackageManager.MATCH_DEFAULT_ONLY)?.activityInfo?.packageName == context.packageName
            TV_LISTINGS -> context.checkSelfPermission("android.permission.READ_TV_LISTINGS") == PackageManager.PERMISSION_GRANTED
            HOME_NETWORK -> homeNetworkOpen(context)
            NOTIFICATIONS -> androidx.core.app.NotificationManagerCompat.getEnabledListenerPackages(context).contains(context.packageName)
            USAGE -> context.getSystemService(android.app.AppOpsManager::class.java)?.let { ops ->
                if (android.os.Build.VERSION.SDK_INT >= 29) {
                    ops.unsafeCheckOpNoThrow(android.app.AppOpsManager.OPSTR_GET_USAGE_STATS, android.os.Process.myUid(), context.packageName)
                } else {
                    @Suppress("DEPRECATION")
                    ops.checkOpNoThrow(android.app.AppOpsManager.OPSTR_GET_USAGE_STATS, android.os.Process.myUid(), context.packageName)
                } == android.app.AppOpsManager.MODE_ALLOWED
            }
            OVERLAY -> Settings.canDrawOverlays(context)
            ANIMATIONS -> scales().all { it == 0.5f }
            ANIMATIONS_RESET -> scales().all { it == 1f }
            else -> null
        }
    }.getOrNull()

    // ----- the whitelist -----

    private val home = ComponentName(context.packageName, "tv.lounge.launcher.MainActivity").flattenToShortString()

    /** An action worded in the language in use when it is read. */
    private fun action(id: String, @StringRes title: Int, @StringRes detail: Int, command: String, timeoutMs: Int = Privileged.DEFAULT_TIMEOUT_MS) =
        PowerAction(id, context.getString(title), context.getString(detail), command, timeoutMs)

    /**
     * Holds the apps in [packages] closed, or lets them go again. Android opens its own "not
     * available" screen in place of a held app, whatever tries to start it. Null when there is
     * nothing to do, and otherwise how the last command ended.
     */
    suspend fun hold(packages: List<String>, held: Boolean): ShellResult? {
        var last: ShellResult? = null
        // A few at a time, so no command outgrows what the shell takes.
        for (some in packages.distinct().filter { it != context.packageName }.chunked(HELD_AT_ONCE)) {
            val title = context.getString(if (held) R.string.power_setup_kids_hold_title else R.string.power_setup_kids_release_title)
            last = run(PowerAction(if (held) KIDS_HOLD else KIDS_RELEASE, title, "", holdCommand(some, held, userId)))
        }
        return last
    }

    /** Stops [packageName] at once, as Android's own Force stop does. Null for Lounge, which never stops itself. */
    fun forceStop(packageName: String, label: String): PowerAction? = packageName.takeIf { it != context.packageName }?.let {
        PowerAction(FORCE_STOP, context.getString(R.string.power_setup_force_stop_title, label), "", forceStopCommand(it, userId))
    }

    /**
     * Closes [packages] as Kids mode's time runs out and brings Lounge to the front, since holding
     * an app closed may not stop the one on the screen.
     */
    suspend fun closeForKids(packages: List<String>): ShellResult =
        run(PowerAction(KIDS_CLOSE, context.getString(R.string.power_setup_kids_close_title), "", kidsCloseCommand(packages.filter { it != context.packageName }, home, userId)))

    /**
     * What the system says the TV is doing, for Kids mode: Awake, Dreaming for the screensaver,
     * Dozing or Asleep. Null when it cannot be asked.
     */
    suspend fun wakefulness(): String? =
        runCatching { run(PowerAction(KIDS_AWAKE, context.getString(R.string.power_setup_kids_awake_title), "", WAKEFULNESS_COMMAND)) }.getOrNull()?.takeIf { it.ok }?.let { wakefulnessIn(it.output) }

    val homeRole: PowerAction get() = action(HOME, R.string.power_setup_home_title, R.string.power_setup_home_detail, homeCommand(home, userId))
    val tvListings: PowerAction get() = action(TV_LISTINGS, R.string.power_setup_tv_listings_title, R.string.power_setup_tv_listings_detail, grantCommand(context.packageName, "android.permission.READ_TV_LISTINGS", userId))
    val notificationAccess: PowerAction get() = action(NOTIFICATIONS, R.string.power_setup_notifications_title, R.string.power_setup_notifications_detail, "cmd notification allow_listener ${context.packageName}/tv.lounge.collector.media.NowPlayingListener")
    val usageAccess: PowerAction get() = action(USAGE, R.string.power_setup_usage_title, R.string.power_setup_usage_detail, "appops set ${context.packageName} GET_USAGE_STATS allow")
    val homeNetwork: PowerAction get() = action(HOME_NETWORK, R.string.power_setup_home_network_title, R.string.power_setup_home_network_detail, grantCommand(context.packageName, ACCESS_LOCAL_NETWORK, userId))
    /** Starts the screensaver after [minutes] with nothing pressed. Only the times in [SCREENSAVER_MINUTES] are taken. */
    fun screensaverAfter(minutes: Int): PowerAction? = screensaverCommand(minutes)?.let {
        action("saver_after", R.string.power_setup_saver_after_title, R.string.power_setup_saver_after_detail, it)
    }

    /** Starts the screensaver the TV is set to, and says whether it came up, which it does not where the TV has it off. */
    suspend fun startScreensaver(): Boolean = screensaverCall(SAVER_START, R.string.power_setup_saver_start_title, DREAM_COMMAND) == "Dreaming"

    /** Ends the TV's screensaver, and says whether it has gone. */
    suspend fun endScreensaver(): Boolean = screensaverCall(SAVER_END, R.string.power_setup_saver_end_title, AWAKEN_COMMAND) == "Awake"

    /** Runs [command] and returns the wakefulness it prints, or null when it could not be run. */
    private suspend fun screensaverCall(id: String, @StringRes title: Int, command: String): String? =
        runCatching { run(PowerAction(id, context.getString(title), "", command)) }.getOrNull()?.let { wakefulnessIn(it.output) }

    /** How long the TV waits before its screensaver, to the nearest minute, or null where it does not say. */
    fun screensaverMinutes(): Int? = runCatching { waitInMinutes(Settings.System.getInt(context.contentResolver, Settings.System.SCREEN_OFF_TIMEOUT)) }.getOrNull()

    val drawOverApps: PowerAction get() = action(OVERLAY, R.string.power_setup_overlay_title, R.string.power_setup_overlay_detail, "appops set ${context.packageName} SYSTEM_ALERT_WINDOW allow")
    val quickAnimations: PowerAction get() = action(ANIMATIONS, R.string.power_setup_animations_title, R.string.power_setup_animations_detail, "settings put global window_animation_scale 0.5; settings put global transition_animation_scale 0.5; settings put global animator_duration_scale 0.5")
    val normalAnimations: PowerAction get() = action(ANIMATIONS_RESET, R.string.power_setup_animations_reset_title, R.string.power_setup_animations_reset_detail, "settings put global window_animation_scale 1.0; settings put global transition_animation_scale 1.0; settings put global animator_duration_scale 1.0")
    val optimise: PowerAction get() = action("optimise", R.string.power_setup_optimise_title, R.string.power_setup_optimise_detail, "cmd package compile -r bg-dexopt ${context.packageName}", timeoutMs = 5 * 60_000)

    val oneTouchPlay: PowerAction get() = action("cec_otp", R.string.power_setup_wake_title, R.string.power_setup_wake_detail, "cmd hdmi_control onetouchplay")
    val tvPower: PowerAction get() = action("cec_tv_power", R.string.power_setup_tv_power_title, R.string.power_setup_tv_power_detail, "input keyevent KEYCODE_TV_POWER")
    val everythingOff: PowerAction get() = action("sleep", R.string.power_setup_sleep_title, R.string.power_setup_sleep_detail, "input keyevent KEYCODE_SLEEP")

    /**
     * Shuts the system down in order and starts it again. The command waits for the TV to go down
     * and the connection goes with it, so it is left running and this only says it was started.
     */
    val restart: PowerAction get() = action("restart", R.string.power_setup_restart_title, R.string.power_setup_restart_detail, RESTART_COMMAND)

    /** Turns everything off after a while, as Everything off does when pressed. */
    val sleepTimer: SleepTimer by lazy { SleepTimer(context) { run(everythingOff).ok } }
    val systemAudioOn: PowerAction get() = action("cec_sam_on", R.string.power_setup_soundbar_title, R.string.power_setup_soundbar_detail, "cmd hdmi_control setsystemaudiomode on")
    val systemAudioOff: PowerAction get() = action("cec_sam_off", R.string.power_setup_tv_sound_title, R.string.power_setup_tv_sound_detail, "cmd hdmi_control setsystemaudiomode off")
    fun selectDevice(d: CecDevice) = PowerAction("cec_select_${d.logicalAddress}", context.getString(R.string.power_setup_select_title, d.name), context.getString(R.string.power_setup_select_detail, d.name), "cmd hdmi_control deviceselect ${d.logicalAddress}")

    /** A remote key for whatever is in front, while Lounge is not; only the d-pad, Back, Home and Menu, anything else is refused. */
    fun inputKey(keyCode: Int): PowerAction? {
        val name = REMOTE_KEYS[keyCode] ?: return null
        // From Android 12 the input service answers `cmd` directly, without starting a new process.
        val command = if (android.os.Build.VERSION.SDK_INT >= 31) "cmd input keyevent $name" else "input keyevent $name"
        return PowerAction("key_$name", "Remote: $name", "Presses a remote key for the app in front.", command, timeoutMs = 5_000)
    }

    /**
     * Turns on the service that sees the remote's keys, beside whatever accessibility services are
     * on already, and lets Lounge write that setting itself, so it can start the service again
     * after an update without Power Setup.
     */
    val remoteButtons: PowerAction get() = action(
        "buttons",
        R.string.power_setup_buttons_title,
        R.string.power_setup_buttons_detail,
        allowServiceCommand(ComponentName(context.packageName, "tv.lounge.launcher.RemoteButtonService").flattenToString(), userId),
    )

    val setupActions: List<PowerAction> get() = listOfNotNull(homeRole, tvListings, notificationAccess, usageAccess, homeNetwork.takeIf { asksForHomeNetwork }, drawOverApps, quickAnimations, optimise)

    // ----- home screens that come before Lounge -----

    /** This app's user, which `pm` needs named: Android gives each user its own range of uids. */
    private val userId: Int get() = android.os.Process.myUid() / 100_000

    /** Lounge's own home priority as Android sees it, and every other home screen on the device. */
    private fun homes(): Pair<Int, List<HomeApp>> {
        val pm = context.packageManager
        val intent = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_HOME)
        val all = runCatching { pm.queryIntentActivities(intent, PackageManager.MATCH_DISABLED_COMPONENTS) }.getOrDefault(emptyList())
        val pickable = runCatching { pm.queryIntentActivities(intent, 0) }.getOrDefault(emptyList()).map { it.activityInfo.packageName }.toSet()
        val own = all.filter { it.activityInfo.packageName == context.packageName }.maxOfOrNull { it.priority } ?: 0
        // Below zero are the system's stand-ins, such as the one shown before the device unlocks.
        val others = all.filter { it.activityInfo.packageName != context.packageName && it.priority >= 0 }
            .groupBy { it.activityInfo.packageName }
            .map { (pkg, found) ->
                HomeApp(pkg, found.first().loadLabel(pm).toString(), found.maxOf { it.priority }, pkg in pickable, found.first().activityInfo.applicationInfo.enabled)
            }
        return own to others
    }

    /**
     * Everything that makes Lounge the home screen: choosing it, then switching off each home
     * screen Android would still pick first and those in [alsoOff] that are on. Reads the package
     * list, so call it off the main thread.
     */
    fun takeHome(alsoOff: Set<String> = emptySet()): List<PowerAction> {
        val (own, others) = homes()
        return listOf(homeRole) + (outranking(others, own) + others.filter { it.enabled && it.packageName in alsoOff }).distinctBy { it.packageName }.map { home ->
            PowerAction(
                "home_off_${home.packageName}",
                context.getString(R.string.power_setup_home_off_title, home.label),
                context.getString(R.string.power_setup_home_off_detail),
                disableCommand(home.packageName, userId),
            )
        }
    }

    /** Home screens Android would open before Lounge. Reads the package list, so call it off the main thread. */
    fun homesFirst(): List<HomeApp> = homes().let { (own, others) -> outranking(others, own) }

    /** Every other home screen Android can pick now, by package. Reads the package list, so call it off the main thread. */
    fun homesOn(): Set<String> = homes().second.filter { it.enabled }.map { it.packageName }.toSet()

    /** Home screens switched off as a whole app. Reads the package list, so call it off the main thread. */
    fun homesOff(): List<HomeApp> = switchedOff(homes().second)

    /** Turns back on the home screens that are switched off. Reads the package list, so call it off the main thread. */
    fun giveBackHome(): List<PowerAction> = homesOff().map { home ->
        PowerAction(
            "home_on_${home.packageName}",
            context.getString(R.string.power_setup_home_on_title, home.label),
            context.getString(R.string.power_setup_home_on_detail),
            enableCommand(home.packageName, userId),
        )
    }

    private val ambient = ComponentName(context.packageName, "tv.lounge.launcher.AmbientDreamService").flattenToShortString()

    /** Prints the screensaver's enabled flag as it was (see [previousScreensaverEnabled]), then switches to Lounge's. */
    val useAmbient: PowerAction get() = action(
        "ambient",
        R.string.power_setup_ambient_title,
        R.string.power_setup_ambient_detail,
        "settings get secure screensaver_enabled; settings put secure screensaver_components $ambient; settings put secure screensaver_enabled 1",
    )

    /**
     * Puts the screensaver back: [component] as it was, and the enabled flag as [useAmbient] printed
     * it ("1", "0" or "null" for unset). An unknown flag is left alone.
     */
    fun restoreScreensaver(component: String?, enabled: String?): PowerAction {
        val restoreComponent = if (component.isNullOrBlank()) "settings delete secure screensaver_components" else "settings put secure screensaver_components ${shellQuote(component)}"
        val restoreEnabled = when (enabled) {
            "0", "1" -> "; settings put secure screensaver_enabled $enabled"
            "null" -> "; settings delete secure screensaver_enabled"
            else -> ""
        }
        return action("ambient_restore", R.string.power_setup_ambient_restore_title, R.string.power_setup_ambient_restore_detail, restoreComponent + restoreEnabled)
    }

    /** The system screensaver component as flattened by Settings, or null when none is set. */
    val currentScreensaver: String?
        get() = runCatching { Settings.Secure.getString(context.contentResolver, "screensaver_components") }.getOrNull()?.takeIf { it.isNotBlank() }

    /** A readable name for a flattened component: its app's label, else its package. */
    fun labelFor(component: String): String {
        val cn = ComponentName.unflattenFromString(component.substringBefore(',')) ?: return component
        return runCatching {
            context.packageManager.getApplicationLabel(context.packageManager.getApplicationInfo(cn.packageName, 0)).toString()
        }.getOrDefault(cn.packageName)
    }

    /** CEC devices on the bus right now, the TV first. */
    suspend fun cecDevices(): List<CecDevice> {
        val backend = backend() ?: return emptyList()
        val out = runCatching { backend.run("dumpsys hdmi_control").output }.getOrDefault("")
        return parseCecDevices(out, context.resources)
    }

    /** A television has pass-through inputs of its own (HDMI, tuner); a box plugged into one has none. */
    val isTelevision: Boolean by lazy {
        val tim = context.getSystemService(android.media.tv.TvInputManager::class.java)
        runCatching { tim?.tvInputList.orEmpty().any { it.isPassthroughInput } }.getOrDefault(false)
    }

    val hasCec: Boolean get() = context.packageManager.hasSystemFeature("android.hardware.hdmi.cec")

    /** A box plugged into a TV gets the TV controls card; a TV gets its Inputs row instead. */
    val hasTvControls: Boolean get() = hasCec && !isTelevision

    companion object {
        const val KIDS_HOLD = "kids_hold"
        const val KIDS_RELEASE = "kids_release"
        const val FORCE_STOP = "force_stop"
        const val KIDS_CLOSE = "kids_close"
        const val KIDS_AWAKE = "kids_awake"
        const val WAKEFULNESS_COMMAND = "dumpsys power | grep -m1 'mWakefulness='"
        const val SAVER_START = "saver_start"
        const val SAVER_END = "saver_end"

        /** Android's dream service answers 1 by starting the screensaver and 2 by ending it. Its own shell command is kept for root. */
        const val DREAM_COMMAND = "service call dreams 1; sleep 1; $WAKEFULNESS_COMMAND"
        const val AWAKEN_COMMAND = "service call dreams 2; sleep 1; $WAKEFULNESS_COMMAND"

        /** The wakefulness in a `dumpsys power` line, such as Awake or Dreaming. */
        fun wakefulnessIn(output: String): String? = Regex("mWakefulness=(\\w+)").find(output)?.groupValues?.get(1)
        private const val HELD_AT_ONCE = 12
        private const val HOME = "home"
        private const val TV_LISTINGS = "tv_listings"
        private const val NOTIFICATIONS = "notifications"
        /** The waits, in minutes, that the screensaver can be given. */
        val SCREENSAVER_MINUTES = listOf(1, 2, 5, 10, 15, 30, 60)

        /** A wait in milliseconds to the nearest minute. Null for none set and for a TV told never to start one. */
        fun waitInMinutes(ms: Int): Int? = ms.takeIf { it in 1..NEVER_MS }?.let { ((it + 30_000L) / 60_000L).toInt().coerceAtLeast(1) }

        /** The wait a press moves to from [minutes]: the next one offered that is longer, or shorter, going round at the ends. */
        fun nextWait(minutes: Int?, forward: Boolean): Int = when {
            minutes == null -> SCREENSAVER_MINUTES.first()
            forward -> SCREENSAVER_MINUTES.firstOrNull { it > minutes } ?: SCREENSAVER_MINUTES.first()
            else -> SCREENSAVER_MINUTES.lastOrNull { it < minutes } ?: SCREENSAVER_MINUTES.last()
        }

        /** A day. A wait longer than this is how a TV writes never. */
        private const val NEVER_MS = 24 * 60 * 60_000

        /** The command that makes the TV wait [minutes] before its screensaver, or null for a wait not offered. */
        fun screensaverCommand(minutes: Int): String? =
            minutes.takeIf { it in SCREENSAVER_MINUTES }?.let { "settings put system screen_off_timeout ${it * 60_000}" }
        private const val USAGE = "usage"
        private const val HOME_NETWORK = "home_network"
        private const val OVERLAY = "overlay"
        private const val ANIMATIONS = "animations"
        private const val ANIMATIONS_RESET = "animations_reset"

        /** How much of a failed command's output is logged. */
        private const val LOGGED_OUTPUT = 400

        /** How many times, and how far apart, Connect looks for a key the TV kept. */
        private const val KEY_CHECKS = 4
        private const val KEY_CHECK_GAP_MS = 500L

        /** A command that exited with an error, as a sentence chosen by what it printed. */
        fun failureSentence(resources: Resources, output: String): String {
            val o = output.lowercase()
            return resources.getString(
                when {
                    "securityexception" in o || "permission denial" in o || "not allowed" in o -> R.string.power_setup_failure_not_allowed
                    "unknown command" in o || "can't find service" in o || "no shell command implementation" in o -> R.string.power_setup_failure_no_command
                    "protected package" in o -> R.string.power_setup_failure_protected
                    else -> R.string.power_setup_failure_other
                },
            )
        }

        private val REMOTE_KEYS = mapOf(
            android.view.KeyEvent.KEYCODE_DPAD_UP to "KEYCODE_DPAD_UP",
            android.view.KeyEvent.KEYCODE_DPAD_DOWN to "KEYCODE_DPAD_DOWN",
            android.view.KeyEvent.KEYCODE_DPAD_LEFT to "KEYCODE_DPAD_LEFT",
            android.view.KeyEvent.KEYCODE_DPAD_RIGHT to "KEYCODE_DPAD_RIGHT",
            android.view.KeyEvent.KEYCODE_DPAD_CENTER to "KEYCODE_DPAD_CENTER",
            android.view.KeyEvent.KEYCODE_BACK to "KEYCODE_BACK",
            android.view.KeyEvent.KEYCODE_MENU to "KEYCODE_MENU",
        )

        /**
         * The home screens Android picks before one of [ownPriority], whichever home is chosen: it
         * goes by the priority a filter declares first, and an app's own count as zero.
         */
        fun outranking(homes: List<HomeApp>, ownPriority: Int): List<HomeApp> = homes.filter { it.enabled && it.priority > ownPriority }

        /** Home screens whose whole app is off. One with only its activity off, as a finished setup leaves it, is left alone. */
        fun switchedOff(homes: List<HomeApp>): List<HomeApp> = homes.filter { !it.appEnabled }

        /** What a status check shows: [found], or [failure] from the last Connect while the TV is still only waiting to be paired. */
        fun keptFailure(found: PowerStatus, failure: PowerStatus.Failed?): PowerStatus =
            if (found == PowerStatus.NotPaired && failure != null) failure else found

        /** The action that undoes [id], or null when it has none. */
        fun oppositeOf(id: String): String? = when {
            id.startsWith("home_off_") -> "home_on_" + id.removePrefix("home_off_")
            id.startsWith("home_on_") -> "home_off_" + id.removePrefix("home_on_")
            id == "animations" -> "animations_reset"
            id == "animations_reset" -> "animations"
            else -> null
        }

        /** [results] with [id]'s new [result]. A success drops the result of the action it undoes, which has stopped being true. */
        fun withResult(results: Map<String, PowerResult>, id: String, result: PowerResult): Map<String, PowerResult> =
            (if (result.ok) results - listOfNotNull(oppositeOf(id)).toSet() else results) + (id to result)

        /** [results] with whether [id]'s success showed on the TV right after it ran, as [applied] read it then. */
        fun withTook(results: Map<String, PowerResult>, id: String, applied: Boolean?): Map<String, PowerResult> {
            val last = results[id]?.takeIf { it.ok } ?: return results
            return results + (id to last.copy(took = applied))
        }

        /** Whether [last] ran without an error and the TV showed no change right after, while it still shows none. */
        fun didntTake(applied: Boolean?, last: PowerResult): Boolean = applied == false && last.ok && last.took == false

        // The hang-up that ends the connection is ignored before the restart is started, in a session of its own.
        const val RESTART_COMMAND = "trap '' HUP PIPE TERM; setsid sh -c 'sleep 1; svc power reboot' </dev/null >/dev/null 2>&1 &"

        /** Suspends or restores each package in turn. One that Android refuses does not stop the rest. */
        fun holdCommand(packages: List<String>, held: Boolean, userId: Int): String =
            packages.joinToString("; ") { "pm ${if (held) "suspend" else "unsuspend"} --user $userId ${shellQuote(it)} >/dev/null 2>&1" } + "; true"

        fun forceStopCommand(packageName: String, userId: Int) = "am force-stop --user $userId ${shellQuote(packageName)}"

        /** Stops each package in turn, then starts [home] in front of whatever is left. */
        fun kidsCloseCommand(packages: List<String>, home: String, userId: Int): String =
            (packages.map { "am force-stop --user $userId ${shellQuote(it)} >/dev/null 2>&1" } + "am start --user $userId -a android.intent.action.MAIN -c android.intent.category.HOME -n ${shellQuote(home)} >/dev/null 2>&1; true").joinToString("; ")

        fun homeCommand(component: String, userId: Int) = "cmd package set-home-activity --user $userId $component"
        fun grantCommand(packageName: String, permission: String, userId: Int) = "pm grant --user $userId $packageName $permission"
        fun disableCommand(packageName: String, userId: Int) = "pm disable-user --user $userId ${shellQuote(packageName)}"
        fun enableCommand(packageName: String, userId: Int) = "pm enable --user $userId ${shellQuote(packageName)}"

        /**
         * Turns [component] on among the accessibility services and keeps the others. One already
         * listed is taken out and put back, which has Android start it again where it had stopped.
         * A TCL TV starts the service of an app that is not running, as after an update, only for
         * an app with its auto-start permission, so that is given where the TV has one. The app
         * may also write secure settings from then on, where the TV allows it.
         */
        fun allowServiceCommand(component: String, userId: Int): String {
            val c = shellQuote(component)
            val app = shellQuote(component.substringBefore('/'))
            val put = "settings put secure enabled_accessibility_services"
            return "c=$c; s=\$(settings get secure enabled_accessibility_services); if [ \"\$s\" = null ]; then s=; fi; " +
                "case \":\$s:\" in *\":\$c:\"*) o=:\$s:; o=\${o%%\":\$c:\"*}:\${o#*\":\$c:\"}; o=\${o#:}; o=\${o%:}; $put \"\$o\"; sleep 1;; " +
                "*) s=\${s:+\$s:}\$c;; esac; " +
                "$put \"\$s\"; appops set $app AUTO_START allow >/dev/null 2>&1; " +
                "pm grant --user $userId $app android.permission.WRITE_SECURE_SETTINGS >/dev/null 2>&1; settings put secure accessibility_enabled 1"
        }

        /** The enabled flag [useAmbient] printed before switching: "1", "0" or "null", else null. */
        fun previousScreensaverEnabled(output: String): String? =
            output.lineSequence().firstOrNull()?.trim()?.takeIf { it == "0" || it == "1" || it == "null" }

        private val cecLine = Regex("""logical_address:\s*0x([0-9a-fA-F]+)\s+device_type:\s*(\d+).*?display_name:\s*(.*?)\s+power_status:\s*(-?\d+)\s+physical_address:\s*0x([0-9a-fA-F]+)""")

        /** The devices in a `dumpsys hdmi_control` dump. One with no name is given one from [resources]. */
        fun parseCecDevices(dump: String, resources: Resources): List<CecDevice> {
            val seen = LinkedHashMap<Int, CecDevice>()
            for (line in dump.lineSequence()) {
                val m = cecLine.find(line) ?: continue
                val d = CecDevice(
                    logicalAddress = m.groupValues[1].toInt(16),
                    type = m.groupValues[2].toInt(),
                    name = m.groupValues[3].trim().ifEmpty { resources.getString(R.string.power_setup_device, m.groupValues[1]) },
                    powerStatus = m.groupValues[4].toInt(),
                    physicalAddress = m.groupValues[5].toInt(16),
                )
                seen.putIfAbsent(d.logicalAddress, d)
            }
            return seen.values.sortedBy { it.logicalAddress }
        }
    }
}

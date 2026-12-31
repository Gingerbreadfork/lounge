package tv.lounge.update

import android.app.Activity
import android.app.AlarmManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInfo
import android.content.pm.PackageInstaller
import android.content.pm.PackageManager
import android.content.pm.Signature
import android.content.res.Resources
import android.media.AudioManager
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.net.Uri
import android.os.Build
import android.os.PowerManager
import android.os.SystemClock
import android.provider.Settings
import android.util.Log
import androidx.annotation.StringRes
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import tv.lounge.power.PowerAction
import tv.lounge.power.PowerSetup
import tv.lounge.power.PowerStatus

/** Where the updater stands. */
sealed interface UpdateState {
    val release: Release? get() = null
    /** A readable name for logs; class names are shortened in release builds. */
    val label: String

    /** Nothing checked yet this run. */
    data class Idle(val checkedAtMs: Long) : UpdateState {
        override val label: String get() = "Idle"
    }
    data object Checking : UpdateState {
        override val label: String get() = "Checking"
    }
    data class UpToDate(val checkedAtMs: Long) : UpdateState {
        override val label: String get() = "UpToDate"
    }
    data class Available(override val release: Release) : UpdateState {
        override val label: String get() = "Available"
    }
    data class Downloading(override val release: Release, val progress: Float) : UpdateState {
        override val label: String get() = "Downloading"
    }
    /** Downloaded and verified against [sha256], waiting for a quiet moment or a press. */
    data class Ready(override val release: Release, val file: File, val sha256: String, val path: InstallPath) : UpdateState {
        override val label: String get() = "Ready ($path)"
    }
    data class Installing(override val release: Release) : UpdateState {
        override val label: String get() = "Installing"
    }
    /** Android wants the person to confirm; [confirm] opens its dialog. */
    data class NeedsConfirmation(override val release: Release, val file: File, val confirm: Intent) : UpdateState {
        override val label: String get() = "NeedsConfirmation"
    }
    /**
     * [cause] says what went wrong, and [next] what follows, when the cause does not say so itself.
     * [message] is both as the screen says them, from [failureMessage].
     */
    data class Failed(val cause: String, val next: Next?, override val release: Release?, val atMs: Long, val message: String) : UpdateState {
        override val label: String get() = "Failed"
    }
}

/** What follows a failed check, download or install, as a sentence said after its cause. */
enum class Next(@StringRes val said: Int) {
    Later(R.string.update_manager_next_later),
    WhenAsked(R.string.update_manager_next_when_asked),
    NextRelease(R.string.update_manager_next_release),
}

/** A failure's whole text: [cause], then what [next] says follows. */
internal fun failureMessage(resources: Resources, cause: String, next: Next?): String =
    if (next == null) cause else twoSentences(cause, resources.getString(next.said))

/** What Lounge does about new versions without being asked. */
enum class UpdateMode {
    /** Looks for them, downloads them and installs them. */
    Install,
    /** Looks for them and says so on the home. The download waits for a press. */
    Tell,
    /** Looks only when asked. */
    Off,
}

/** What follows a failure that could go better another time: [again] is whether Lounge tries again by itself, [gaveUp] that this release has failed too often. */
internal fun nextAfter(again: Boolean, gaveUp: Boolean): Next = when {
    gaveUp -> Next.NextRelease
    again -> Next.Later
    else -> Next.WhenAsked
}

/** What the rest of Lounge knows of the TV, asked before an install nobody pressed for. */
data class TvNow(
    /** Whether an app says that it is playing something. */
    val playing: Boolean = false,
    /** Whether a screensaver is showing that is not Lounge's own, which an install would take off the screen. */
    val screensaver: Boolean = false,
    /** Whether Lounge's core is open. While it is not, a newer version is the likeliest way out. */
    val working: Boolean = true,
)

/**
 * Keeps Lounge current from its GitHub releases: a check every half day, a verified download,
 * and an install that asks nothing when Android or Power Setup allows it. [UpdateMode] says how
 * much of that happens without a press. Everything happens in
 * the background and off the main thread; the Settings sheet and the home notice only show where
 * it stands.
 */
class UpdateManager(
    private val context: Context,
    private val power: PowerSetup,
    val currentVersion: String,
    private val repo: String = "Gingerbreadfork/lounge",
    private val installTimeoutMs: Long = INSTALL_TIMEOUT_MS,
    private val tvNow: () -> TvNow = { TvNow() },
) {
    private val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
    private val _state = MutableStateFlow<UpdateState>(UpdateState.Idle(0L))
    private val _mode = MutableStateFlow(UpdateMode.Install)
    /** When the mode was last chosen, since the TV started. */
    @Volatile private var modeChosenAt = Long.MIN_VALUE / 2
    private val _confirmRequests = MutableSharedFlow<Intent>(extraBufferCapacity = 1)
    private val _hints = MutableSharedFlow<String>(extraBufferCapacity = 2)
    private val work = Mutex()
    /** Held by the background pass, so the loop's and one asked for at the home's return never overlap. */
    private val pass = Mutex()
    @Volatile private var inForeground = false
    /** Whether a screen of Lounge's is showing, the recovery screen included. */
    @Volatile private var onScreen = false
    /** Whether Lounge was on the screen when the TV went to sleep or its screensaver came up, so it is what the person comes back to. */
    @Volatile private var asleepOnLounge = false
    /** When Lounge last left the screen, since the TV started. */
    @Volatile private var leftScreenAt = Long.MIN_VALUE / 2
    @Volatile private var screensaver = false
    @Volatile private var lastAttemptMs = 0L
    /** The time on a failure that came of having no network. Such a failure is tried again as soon as there is one. */
    @Volatile private var offlineFailureAtMs = 0L
    /** Whether a pass is already waiting to run for the home's return. */
    private val returnPass = java.util.concurrent.atomic.AtomicBoolean(false)
    /** Set once the loop has waited out the start of the app, before which nothing is fetched. */
    @Volatile private var settled = false
    private var loop: Job? = null
    /** Waits for the install under way to end, one way or the other. */
    private var unfinished: Job? = null
    /** What a press asked for, which goes on when the screen it was pressed on closes. */
    private val asked = CoroutineScope(SupervisorJob() + Dispatchers.Default)

    val state: StateFlow<UpdateState> = _state.asStateFlow()
    val mode: StateFlow<UpdateMode> = _mode.asStateFlow()
    /** Android's confirmation dialogs, to be started by the activity. */
    val confirmRequests: SharedFlow<Intent> = _confirmRequests.asSharedFlow()
    /** Words for the home screen's own toast, said before Lounge hands over to one of Android's screens. */
    val hints: SharedFlow<String> = _hints.asSharedFlow()
    val lastCheckedMs: Long get() = prefs.getLong(KEY_LAST_CHECK, 0L)

    /** What the last run left: the release it found and, if its download still checks out, that it is ready. */
    private fun restoredState(): UpdateState {
        val release = prefs.getString(KEY_RELEASE_JSON, null)?.let { runCatching { Release.parse(it) }.getOrNull() }
        val installed = Version.parse(currentVersion)
        val checked = lastCheckedMs
        return when {
            checked == 0L -> UpdateState.Idle(0L)
            release == null || installed == null || release.version <= installed -> UpdateState.UpToDate(checked)
            failures.gaveUpOn(release.tag) -> failed(gaveUpMessage(release), null, release, checked)
            else -> readyIfDownloaded(release) ?: UpdateState.Available(release)
        }
    }

    /** Whether this version came as an update of another, rather than as a first install. */
    fun cameAsUpdate(): Boolean {
        val previous = prefs.getString(KEY_SEEN_VERSION, null)
        if (previous == currentVersion) return prefs.getBoolean(KEY_CAME_AS_UPDATE, false)
        prefs.edit().putString(KEY_SEEN_VERSION, currentVersion).putBoolean(KEY_CAME_AS_UPDATE, previous != null).apply()
        return previous != null
    }

    fun setMode(mode: UpdateMode) {
        // An update that waited while Lounge was not to install it waits its day from now.
        prefs.edit().putString(KEY_MODE, mode.name).remove(KEY_WAITING_FROM).apply()
        modeChosenAt = SystemClock.elapsedRealtime()
        _mode.value = mode
        // A failure on show says what happens next, which this has just changed.
        val failed = _state.value as? UpdateState.Failed ?: return
        if (failed.next == Next.Later || failed.next == Next.WhenAsked) _state.compareAndSet(failed, failed(failed.cause, whatNext(failed.release), failed.release, failed.atMs))
    }

    /** The mode chosen. A TV that has chosen none may hold an on or off for the check instead. */
    private fun savedMode(): UpdateMode =
        UpdateMode.entries.firstOrNull { it.name == prefs.getString(KEY_MODE, null) } ?: if (prefs.getBoolean(KEY_AUTO, true)) UpdateMode.Install else UpdateMode.Off

    /** What follows a failure with [release], after it has been counted. A look has none. */
    private fun whatNext(release: Release?): Next {
        val again = when (_mode.value) {
            UpdateMode.Install -> true
            UpdateMode.Tell -> release == null
            UpdateMode.Off -> false
        }
        return nextAfter(again, release != null && failures.gaveUpOn(release.tag))
    }

    /** A failure as the state to show, worded by [failureCause]. */
    private fun failed(e: Throwable, release: Release?): UpdateState.Failed {
        val (cause, settled) = failureCause(context.resources, e)
        return failed(cause, if (settled) null else whatNext(release), release, System.currentTimeMillis())
    }

    private fun failed(cause: String, next: Next?, release: Release?, atMs: Long): UpdateState.Failed =
        UpdateState.Failed(cause, next, release, atMs, failureMessage(context.resources, cause, next))

    /**
     * Whether there is a network Android lets Lounge use now. A sleeping TV has none, and a check
     * made then would only record a failure. Android's own test of the internet is not asked for:
     * a home network that blocks that test still reaches GitHub.
     */
    private fun online(): Boolean = runCatching {
        val manager = context.getSystemService(ConnectivityManager::class.java) ?: return@runCatching true
        val network = manager.activeNetwork ?: return@runCatching false
        val reach = manager.getNetworkCapabilities(network) ?: return@runCatching false
        reach.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
    }.getOrDefault(true)

    /** The activity tells the updater when it shows, so nothing opens over an app the person has gone to. */
    fun noteOnScreen(showing: Boolean) {
        onScreen = showing
        if (!showing) leftScreenAt = SystemClock.elapsedRealtime()
        asleepOnLounge = !showing && (!screenOn() || (screensaver && asleepOnLounge))
        val state = _state.value
        if (showing) {
            if (state !is UpdateState.Installing && prefs.contains(KEY_RETURN)) dropReturnAlarm(context)
        } else if (!asleepOnLounge) {
            if (state is UpdateState.Installing) dropReturn()
            // Android's own dialog may be what covers Lounge here, so only the alarm goes.
            if (state is UpdateState.NeedsConfirmation) dropReturnAlarm(context)
        }
    }

    /**
     * The screensaver has come up or gone. The home may leave the screen just before or just after
     * it comes up, and it goes too when the TV is turned off under it.
     */
    fun noteScreensaver(showing: Boolean) {
        val before = screensaver && asleepOnLounge
        screensaver = showing
        if (showing) {
            asleepOnLounge = before || onScreen || SystemClock.elapsedRealtime() - leftScreenAt < JUST_LEFT_MS
        } else if (screenOn()) {
            asleepOnLounge = false
        }
    }

    /**
     * The screen has just gone off, the best time for an update that waits. What was playing takes
     * a moment to stop and the TV may soon sleep, so it is kept awake while this looks a few times.
     */
    fun noteScreenOff() {
        screensaver = false
        if (_mode.value != UpdateMode.Install || _state.value !is UpdateState.Ready) return
        val scope = workScope ?: return
        val awake = runCatching {
            context.getSystemService(PowerManager::class.java).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "lounge:update").apply { acquire(KEPT_AWAKE_MS) }
        }.getOrNull()
        scope.launch(Dispatchers.IO) {
            for (look in 1..SCREEN_OFF_LOOKS) {
                if (screenOn()) break
                // The lock is left to run out, since Android has yet to put the update in.
                if (installIfQuiet()) return@launch
                delay(SCREEN_OFF_LOOK_MS)
            }
            runCatching { awake?.release() }
        }
    }

    /** The screen has come on. A TV that slept on Lounge and wakes in another app has left Lounge. */
    fun noteScreenOn() {
        if (screenOn()) asleepOnLounge = false
    }

    private fun screenOn(): Boolean = context.getSystemService(PowerManager::class.java)?.isInteractive != false

    /** The activity tells the updater when the home screen is on screen, so quiet installs wait. */
    fun noteForeground(foreground: Boolean) {
        inForeground = foreground
        if (!foreground) return
        // The install that asked is left alone to open Android's dialog.
        if (backFromAndroid()) return
        // A TV that has just woken takes the pass it missed without waiting for the loop's next
        // turn, once its network has had a moment to come up.
        if (settled && returnPass.compareAndSet(false, true)) {
            workScope?.launch(Dispatchers.IO) {
                try {
                    delay(RETURN_DELAY_MS)
                    runCatching { tick() }.onFailure { Log.w(TAG, "updates: ${it.message}") }
                } finally {
                    returnPass.set(false)
                }
            }
        }
    }

    /**
     * Carries on with the install that sent the person to one of Android's own screens. Back from
     * its dialog, the update may be going in. Back from its list of apps allowed to install, with
     * Lounge allowed, the install starts. Returns whether one was started.
     */
    fun backFromAndroid(): Boolean {
        if (pendingInteractive && _state.value is UpdateState.NeedsConfirmation) setReturnAlarm(RETURN_SOON_MS)
        if (!awaitingPermission) return false
        awaitingPermission = false
        if (!canRequestInstalls() || _state.value !is UpdateState.Ready) return false
        returnAfterInstall()
        workScope?.launch(Dispatchers.IO) { install(interactive = true) }
        return true
    }

    /**
     * Starts the background work. Restoring the last run's state reads and hashes files, so it
     * happens here, off the caller's thread. With [lookNow] the first pass looks for a release
     * however lately the last look was.
     */
    fun start(scope: CoroutineScope, lookNow: Boolean = false) {
        current = this
        workScope = scope
        if (loop != null) return
        scope.launch {
            var last = ""
            _state.collect {
                val line = "${it.label}${it.release?.let { r -> " ${r.tag}" } ?: ""}"
                if (line != last) Log.i(TAG, "updates: $line")
                last = line
            }
        }
        loop = scope.launch(Dispatchers.IO) {
            work.withLock {
                runCatching { context.packageManager.packageInstaller.let { pi -> pi.mySessions.forEach { pi.abandonSession(it.sessionId) } } }
                _mode.value = savedMode()
                lastAttemptMs = if (lookNow) 0L else lastCheckedMs
                if (_state.value is UpdateState.Idle) _state.value = restoredState()
                prefs.getString(KEY_PROFILE_SUSPECT, null)?.let { tag ->
                    val settled = suspicion(tag, prefs.getBoolean(KEY_PROFILE_NAMED, false), currentVersion)
                    if (settled != Suspicion.Keep) {
                        val edit = prefs.edit().remove(KEY_PROFILE_SUSPECT).remove(KEY_PROFILE_NAMED)
                        if (settled == Suspicion.Refused) edit.putString(KEY_PROFILE_REFUSED, Build.FINGERPRINT)
                        edit.apply()
                    }
                }
                // A download that is not newer than this version has been installed or overtaken.
                val keep = _state.value.release?.takeIf { r -> Version.parse(currentVersion)?.let { r.version > it } ?: true }
                    ?.let { r -> r.profiles.map { it.name } + r.apkName }.orEmpty()
                downloadDir().listFiles()?.filter { it.name !in keep }?.forEach { it.delete() }
                stagingDir()?.listFiles()?.forEach { it.delete() }
            }
            delay(FIRST_DELAY_MS)
            settled = true
            while (true) {
                runCatching { tick() }.onFailure { Log.w(TAG, "updates: ${it.message}") }
                delay(TICK_MS)
            }
        }
    }

    /**
     * One pass of the background work: a due check, then, as the mode allows, the download and a quiet install.
     * Nothing is fetched while there is no network, and nothing is recorded as failed for it.
     */
    internal suspend fun tick() {
        if (!pass.tryLock()) return
        try {
            passLocked()
        } finally {
            pass.unlock()
        }
    }

    private suspend fun passLocked() {
        // Set once a look in this pass got an answer, which shows there is a network whatever Android says.
        var reached = false
        repeat(3) {
            val mode = _mode.value
            if (mode == UpdateMode.Off) return
            // Stepping through the choices passes over some that are not meant.
            if (SystemClock.elapsedRealtime() - modeChosenAt < MODE_SETTLES_MS) return
            val s = _state.value
            val now = System.currentTimeMillis()
            val online = online()
            when {
                s is UpdateState.Checking || s is UpdateState.Downloading || s is UpdateState.Installing -> return
                // Due checks run from every resting state, so a newer release replaces one still waiting.
                checkDue(now, lastAttemptMs, online) -> {
                    val answeredBefore = lastCheckedMs
                    work.withLock { checkLocked(quiet = s.isWaiting()) }
                    reached = lastCheckedMs != answeredBefore
                }
                // The person has been told of it and decides the rest.
                mode == UpdateMode.Tell && s.release != null -> return
                s is UpdateState.Failed && s.release != null && failures.gaveUpOn(s.release.tag) -> return
                s is UpdateState.Failed && retryDue(now, s.atMs, online, failedOffline = s.atMs == offlineFailureAtMs) -> if (s.release != null) download(s.release) else check()
                s is UpdateState.Available && (online || reached) -> download(s.release)
                s is UpdateState.Ready -> if (!installIfQuiet()) return
                else -> return
            }
        }
    }

    /** Installs the update that is ready if it may go in now without a press. False when it goes on waiting. */
    private suspend fun installIfQuiet(): Boolean = work.withLock {
        if (_state.value is UpdateState.Ready && mayInstallNow(currentPath())) installLocked(interactive = false)
        _state.value !is UpdateState.Ready
    }

    /**
     * Whether an install by [path] may start now without a press. One that needs a confirmation only
     * prepares the session, so Android has the dialog ready for the notice; any other stops Lounge.
     */
    private fun mayInstallNow(path: InstallPath): Boolean = when (path) {
        InstallPath.NeedsPermission -> false
        InstallPath.Confirm -> true
        InstallPath.Silent, InstallPath.PowerSetup -> {
            val tv = tvNow()
            val screenOn = screenOn()
            // With the screen off, an app that still says it plays is believed only while there is sound.
            val playing = context.getSystemService(AudioManager::class.java)?.isMusicActive == true || (screenOn && tv.playing)
            // The screen going off ends the sleep timer.
            val sleepTimer = screenOn && power.sleepTimer.endsAt.value != null
            if (tv.working) quietEnough(resting = !screenOn || tv.screensaver, hidden = !inForeground, playing, sleepTimer, waitedMs()) else !inForeground
        }
    }

    /** How long there has been an update waiting to replace this version, over restarts and newer releases. */
    private fun waitedMs(): Long {
        val now = System.currentTimeMillis()
        val from = prefs.getLong(KEY_WAITING_FROM, 0L)
        if (prefs.getString(KEY_WAITING_ON, null) == currentVersion && from in 1..now) return now - from
        prefs.edit().putString(KEY_WAITING_ON, currentVersion).putLong(KEY_WAITING_FROM, now).apply()
        return 0L
    }

    private fun UpdateState.isWaiting(): Boolean =
        this is UpdateState.Available || this is UpdateState.Ready || this is UpdateState.NeedsConfirmation

    /**
     * Runs [block] and keeps its failure as a result. Being cancelled is no failure of the update,
     * so the state goes back to [before] and the cancellation carries on.
     */
    private suspend fun <T> attempt(before: UpdateState, block: suspend () -> T): Result<T> {
        val result = runCatching { block() }
        val e = result.exceptionOrNull()
        if (e is CancellationException && !currentCoroutineContext().isActive) {
            _state.value = before
            throw e
        }
        return result
    }

    /** Looks for a newer release from a press in the UI. */
    fun checkNow() {
        asked.launch { check() }
    }

    /** Looks for a newer release right now, and goes on to get it where Lounge installs them by itself. */
    suspend fun check(): UpdateState = withContext(Dispatchers.IO) {
        val found = work.withLock { checkLocked(quiet = false) }
        if (_mode.value != UpdateMode.Install) return@withContext found
        when (found) {
            is UpdateState.Available -> prepare(download(found.release))
            is UpdateState.Ready -> prepare(found)
            else -> found
        }
    }

    /**
     * After a check someone asked for, the next steps run now rather than on the background
     * loop's next pass: the download, then Android's dialog where the install needs one.
     */
    private suspend fun prepare(s: UpdateState): UpdateState =
        if (s is UpdateState.Ready && currentPath() == InstallPath.Confirm) install(interactive = false) else s

    /**
     * One look at GitHub. [quiet] leaves a waiting update on show while it looks and keeps it if the
     * look fails; the same release found again keeps its state, confirmation and all.
     */
    private suspend fun checkLocked(quiet: Boolean): UpdateState {
        val before = _state.value
        if (!quiet) _state.value = UpdateState.Checking
        lastAttemptMs = System.currentTimeMillis()
        val result = attempt(before) { fetchLatest() }
        val now = System.currentTimeMillis()
        val next = result.fold(
            onSuccess = { (release, json) ->
                prefs.edit().putLong(KEY_LAST_CHECK, now).putString(KEY_RELEASE_JSON, json).apply()
                val installed = Version.parse(currentVersion)
                when {
                    release == null -> UpdateState.UpToDate(now)
                    installed != null && release.version <= installed -> UpdateState.UpToDate(now)
                    failures.gaveUpOn(release.tag) -> failed(gaveUpMessage(release), null, release, now)
                    before.isWaiting() && before.release?.version == release.version -> before
                    else -> readyIfDownloaded(release) ?: UpdateState.Available(release)
                }
            },
            onFailure = {
                Log.w(TAG, "updates: the check failed: $it")
                if (quiet) before else failed(it, null).also { f -> if (!online()) offlineFailureAtMs = f.atMs }
            },
        )
        _state.value = next
        return next
    }

    /** Fetches and verifies the APK; the state ends at [UpdateState.Ready] or [UpdateState.Failed]. */
    suspend fun download(release: Release): UpdateState = withContext(Dispatchers.IO) {
        work.withLock {
            readyIfDownloaded(release)?.let { _state.value = it; return@withLock it }
            _state.value = UpdateState.Downloading(release, 0f)
            val result = attempt(UpdateState.Available(release)) { fetchApk(release) }
            // The update installs without its profile too; one that cannot be had only costs the compile.
            if (result.isSuccess) runCatching { fetchProfile(release) }.onFailure { Log.w(TAG, "updates: no profile for ${release.tag}: ${it.message}") }
            val next = result.fold(
                onSuccess = { (file, hash) -> UpdateState.Ready(release, file, hash, currentPath()) },
                onFailure = {
                    Log.w(TAG, "updates: the download failed: $it${it.cause?.let { c -> " ($c)" }.orEmpty()}")
                    // A download cut off by the network going is not one of the tries a release gets,
                    // and neither is one not begun for want of room.
                    val offline = !online()
                    if (!offline && it !is NoRoom) noteFailure(release, final = false)
                    failed(it, release).also { f -> if (offline) offlineFailureAtMs = f.atMs }
                },
            )
            _state.value = next
            next
        }
    }

    /**
     * Installs the downloaded update. Without a prompt where Android or Power Setup allow it;
     * otherwise Android's dialog is opened at once when [interactive], or kept for the notice.
     * Every path checks the file again first: its hash, that it is Lounge, and that it is signed
     * like the installed copy.
     */
    suspend fun install(interactive: Boolean): UpdateState = withContext(Dispatchers.IO) {
        work.withLock { installLocked(interactive) }
    }

    private suspend fun installLocked(interactive: Boolean): UpdateState {
        val ready = _state.value as? UpdateState.Ready ?: return _state.value
        val path = currentPath()
        if (path == InstallPath.NeedsPermission) {
            _state.value = ready.copy(path = path)
            return _state.value
        }
        val fail = { e: Throwable, final: Boolean ->
            // Nothing goes in, so nothing is to open Lounge over what is on the screen by then.
            dropReturn()
            noteFailure(ready.release, final)
            failed(e, ready.release).also { _state.value = it }
        }
        runCatching { verify(ready.file, ready.sha256, ready.release) }.onFailure { e ->
            Log.w(TAG, "updates: ${ready.file.name} failed its check: ${e.message}${e.cause?.let { c -> " ($c)" }.orEmpty()}")
            ready.file.delete()
            return fail(e, e is NotInstallable)
        }
        val profile = downloadedProfile(ready.release)
        // A TV that sleeps on Lounge wakes on it, also where another app is the home screen.
        val asleep = !screenOn()
        val backAsleep = !interactive && path != InstallPath.Confirm && ((asleep && onScreen) || ((asleep || screensaver) && asleepOnLounge))
        if (backAsleep) {
            returnAfterInstall()
            setReturnAlarm(RETURN_ALARM_MS)
        }
        val viaPower = throughPowerSetup(path, interactive, adbReady = (power.status.value as? PowerStatus.Ready)?.backend == "adb")
        _state.value = UpdateState.Installing(ready.release)
        endUnanswered()
        pendingInteractive = interactive
        pendingRelease = ready.release
        pendingFile = ready.file
        pendingHash = ready.sha256
        pendingProfile = false
        pendingSilent = path == InstallPath.Silent
        if (viaPower) {
            val r = attempt(ready) {
                val staged = stage(ready.file, ready.sha256, ready.release)
                val stagedProfile = profile?.let { (file, hash) -> runCatching { stageProfile(file, hash) }.getOrNull() }
                // Someone who has gone to another app since asking is left there.
                val reopen = if (backAsleep || (interactive && inForeground)) reopenCommand() else null
                try {
                    power.run(installAction(staged, ready.sha256, digest(ready.file, "SHA-1"), stagedProfile, reopen))
                } finally {
                    staged.delete()
                    stagedProfile?.let { File(it.source).delete() }
                }
            }
            if (r.isSuccess && r.getOrThrow().ok) {
                Log.i(TAG, "updates: installed ${ready.release.tag} through Power Setup")
                return _state.value
            }
            Log.w(TAG, "updates: Power Setup install failed: ${r.exceptionOrNull()?.message ?: r.getOrNull()?.output}")
            if (!canRequestInstalls()) return fail(UpdateProblem(context.getString(R.string.update_manager_power_setup_failed), settled = true), false)
        }
        attempt(ready) { commitSession(ready.release, ready.file, ready.sha256, silent = path == InstallPath.Silent, profile = profile) }
            .onFailure {
                Log.w(TAG, "updates: the session failed: $it")
                fail(it as? UpdateProblem ?: UpdateProblem(context.getString(R.string.update_manager_install_not_started)), false)
            }
        return _state.value
    }

    /**
     * Ends the install that has just begun if nothing comes of it, so it can be tried again. Power
     * Setup can report success without Android replacing the app, and Android can fail to answer.
     */
    private fun endUnanswered() {
        unfinished?.cancel()
        unfinished = asked.launch {
            delay(installTimeoutMs)
            val s = _state.value as? UpdateState.Installing ?: return@launch
            Log.w(TAG, "updates: the install of ${s.release.tag} never finished")
            noteFailure(s.release, final = false)
            _state.compareAndSet(s, failed(context.getString(R.string.update_manager_install_unfinished), whatNext(s.release), s.release, System.currentTimeMillis()))
        }
    }

    /**
     * Does the one thing the current state is waiting for, from a press in the UI. [scope] belongs
     * to the screen pressed on, and only the words said before Android's list of apps wait in it.
     */
    fun interact(activity: Activity, scope: CoroutineScope) {
        when (val s = _state.value) {
            is UpdateState.NeedsConfirmation -> {
                returnAfterInstall()
                // Whoever confirms here gets the dialog again if the install has to be repeated.
                pendingInteractive = true
                runCatching { activity.startActivity(s.confirm) }
            }
            is UpdateState.Ready -> if (currentPath() == InstallPath.NeedsPermission) {
                askForInstallPermission(activity, scope)
            } else {
                // A press on the phone may come while the TV is in another app, which is left in front.
                if (onScreen) returnAfterInstall()
                asked.launch { install(interactive = true) }
            }
            is UpdateState.Available -> {
                asked.launch {
                    download(s.release)
                    // Someone who has gone to another app, or who decides each step, finds the update waiting.
                    if (_mode.value == UpdateMode.Install && _state.value is UpdateState.Ready && onScreen) {
                        returnAfterInstall()
                        install(interactive = true)
                    }
                }
            }
            is UpdateState.Failed -> asked.launch { if (s.release != null) download(s.release) else check() }
            else -> Unit
        }
    }

    /**
     * Says what to do in Android's list of apps allowed to install, leaves the words up a moment,
     * then opens the list. When the TV has no such screen, says where else to allow it.
     */
    fun askForInstallPermission(activity: Activity, scope: CoroutineScope) {
        if (leavingForPermission) return
        leavingForPermission = true
        _hints.tryEmit(context.getString(R.string.update_manager_install_hint))
        scope.launch {
            try {
                delay(HINT_MS)
                if (!openInstallPermission(activity)) _hints.tryEmit(context.getString(R.string.update_manager_no_install_screen))
            } finally {
                leavingForPermission = false
            }
        }
    }

    /**
     * Android's "install unknown apps" switch for Lounge. TV settings show the whole list rather
     * than Lounge's own page; coming back with Lounge allowed carries on with the install. False
     * when the TV has no such screen.
     */
    private fun openInstallPermission(activity: Activity): Boolean {
        val intent = Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:${context.packageName}"))
        return runCatching { activity.startActivity(intent) }
            .onSuccess { awaitingPermission = true }
            .onFailure { Log.w(TAG, "updates: no unknown-sources screen") }
            .isSuccess
    }

    /** Lounge is what the person comes back to after this install, so it opens again once Android has replaced it. */
    private fun returnAfterInstall() {
        prefs.edit().putLong(KEY_RETURN, System.currentTimeMillis()).commit()
    }

    /** Some TVs tell an app that is not running nothing of its update. An alarm outlives the install and opens Lounge there. */
    private fun setReturnAlarm(afterMs: Long) {
        runCatching {
            val open = returnAlarm(context, PendingIntent.FLAG_UPDATE_CURRENT) ?: return
            context.getSystemService(AlarmManager::class.java)?.setAndAllowWhileIdle(AlarmManager.ELAPSED_REALTIME_WAKEUP, SystemClock.elapsedRealtime() + afterMs, open)
        }.onFailure { Log.w(TAG, "updates: no alarm to come back by: ${it.message}") }
    }

    /** Leaves the person where they are once the install is through. */
    private fun dropReturn() {
        prefs.edit().remove(KEY_RETURN).commit()
        dropReturnAlarm(context)
    }

    /** Whether Lounge opens again after any install: as the home screen, or through Power Setup. Elsewhere Android may keep it closed. */
    fun sureToReopen(): Boolean = currentPath() == InstallPath.PowerSetup || reopenIntent(context)?.hasCategory(Intent.CATEGORY_HOME) == true

    fun canRequestInstalls(): Boolean = context.packageManager.canRequestPackageInstalls()

    fun currentPath(): InstallPath = installPath(
        sdk = Build.VERSION.SDK_INT,
        // A block holds for the version it happened on; the next one may be allowed again.
        selfIsInstaller = selfIsInstaller() && prefs.getString(KEY_SILENT_BLOCKED_AT, null) != currentVersion,
        powerReady = power.status.value is PowerStatus.Ready,
        canRequestInstalls = canRequestInstalls(),
    )

    private fun selfIsInstaller(): Boolean = runCatching {
        if (Build.VERSION.SDK_INT >= 30) {
            context.packageManager.getInstallSourceInfo(context.packageName).installingPackageName == context.packageName
        } else {
            @Suppress("DEPRECATION")
            context.packageManager.getInstallerPackageName(context.packageName) == context.packageName
        }
    }.getOrDefault(false)

    /**
     * The release's APK when it is already here and matches its hash. The whole file is read for
     * that once and not again while it looks untouched, since an install reads it before trusting it.
     */
    private fun readyIfDownloaded(release: Release): UpdateState.Ready? {
        val file = fileFor(release)
        val hash = release.sha256 ?: savedHash(KEY_APK_HASH, release.apkName) ?: return null
        if (!file.exists() || file.length() != release.apkSize) return null
        val seen = "${file.name} ${file.length()} ${file.lastModified()} $hash"
        if (prefs.getString(KEY_APK_SEEN, null) != seen) {
            if (sha256(file) != hash) return null
            prefs.edit().putString(KEY_APK_SEEN, seen).apply()
        }
        return UpdateState.Ready(release, file, hash, currentPath())
    }

    /** The hash the download [name] was checked against, kept under [key] for releases that list it only in SHA256SUMS. */
    private fun savedHash(key: String, name: String): String? =
        prefs.getString(key, null)?.split(' ', limit = 2)?.takeIf { it.size == 2 && it[0] == name }?.get(1)

    /**
     * The downloaded profile to install with [release] and its hash, when the file still matches
     * and this Android has not refused one. Reads the whole file.
     */
    private fun downloadedProfile(release: Release): Pair<File, String>? {
        if (profilesRefused() || prefs.getString(KEY_PROFILE_SUSPECT, null) == release.tag) return null
        val profile = release.profileFor(Build.VERSION.SDK_INT) ?: return null
        val hash = profile.sha256 ?: savedHash(KEY_PROFILE_HASH, profile.name) ?: return null
        val file = File(downloadDir(), profile.name)
        val sound = runCatching { file.exists() && file.length() == profile.size && sha256(file) == hash && holdsOnlyAProfile(file) }.getOrDefault(false)
        return if (sound) file to hash else null
    }

    /** Whether this Android has refused a profile before. */
    private fun profilesRefused(): Boolean = prefs.getString(KEY_PROFILE_REFUSED, null) == Build.FINGERPRINT

    private fun fileFor(release: Release): File = File(downloadDir(), release.apkName)

    private fun sha256(file: File): String = digest(file, "SHA-256")

    private fun digest(file: File, algorithm: String): String {
        val digest = MessageDigest.getInstance(algorithm)
        file.inputStream().use { input ->
            val buf = ByteArray(64 * 1024)
            while (true) {
                val n = input.read(buf)
                if (n < 0) break
                digest.update(buf, 0, n)
            }
        }
        return digest.digest().toHex()
    }

    /**
     * Throws unless [file] still has [sha256] and is a Lounge APK signed like the installed one,
     * newer than it and the version [release] names.
     */
    private fun verify(file: File, sha256: String, release: Release) {
        if (onStorage(context.resources) { sha256(file) } != sha256) throw UpdateProblem(context.getString(R.string.update_manager_changed))
        checkPackage(file, release)
    }

    /** The file matches what was published, so anything wrong with it stays wrong for this release. */
    private fun checkPackage(file: File, release: Release) {
        val pm = context.packageManager
        val archive = archiveInfo(file) ?: throw NotInstallable(context.getString(R.string.update_manager_unreadable))
        if (archive.packageName != context.packageName) throw NotInstallable(context.getString(R.string.update_manager_not_lounge))
        @Suppress("DEPRECATION")
        val installedInfo = pm.getPackageInfo(context.packageName, PackageManager.GET_SIGNING_CERTIFICATES or PackageManager.GET_SIGNATURES)
        if (!signedLike(signers(installedInfo, withHistory = false), signers(archive, withHistory = true))) throw NotInstallable(context.getString(R.string.update_manager_other_signer))
        versionProblem(context.resources, release.version, archive.versionName, archive.longVersionCode, installedInfo.longVersionCode)?.let { throw NotInstallable(it) }
    }

    /** A release that can never install here, whatever is tried again. Its message says that Lounge waits for the next one. */
    private class NotInstallable(message: String) : UpdateProblem(message, settled = true)

    private var failures: Failures
        get() = Failures(prefs.getString(KEY_FAILED_TAG, null), prefs.getInt(KEY_FAILED_TRIES, 0))
        set(value) {
            prefs.edit().putString(KEY_FAILED_TAG, value.tag).putInt(KEY_FAILED_TRIES, value.tries).apply()
        }

    private fun noteFailure(release: Release?, final: Boolean) {
        if (release == null) return
        failures = failures.after(release.tag, final)
        // The next release starts a wait of its own.
        if (failures.gaveUpOn(release.tag)) prefs.edit().remove(KEY_WAITING_FROM).apply()
    }

    private fun gaveUpMessage(release: Release): String = context.getString(R.string.update_manager_gave_up, release.version.toString())

    private fun archiveInfo(file: File): PackageInfo? {
        // Signatures too: some versions only read an archive's certificates when asked for them.
        @Suppress("DEPRECATION")
        val flags = PackageManager.GET_SIGNING_CERTIFICATES or PackageManager.GET_SIGNATURES
        return if (Build.VERSION.SDK_INT >= 33) {
            context.packageManager.getPackageArchiveInfo(file.path, PackageManager.PackageInfoFlags.of(flags.toLong()))
        } else {
            @Suppress("DEPRECATION")
            context.packageManager.getPackageArchiveInfo(file.path, flags)
        }
    }

    /** SHA-256 digests of a package's signing certificates; with [withHistory], the ones it rotated from too. */
    private fun signers(info: PackageInfo, withHistory: Boolean): Set<String> {
        val signing = info.signingInfo
        val certificates: List<Signature> = when {
            signing == null -> @Suppress("DEPRECATION") info.signatures?.toList().orEmpty()
            signing.hasMultipleSigners() || !withHistory -> signing.apkContentsSigners?.toList().orEmpty()
            else -> signing.apkContentsSigners?.toList().orEmpty() + signing.signingCertificateHistory?.toList().orEmpty()
        }
        return certificates.map { MessageDigest.getInstance("SHA-256").digest(it.toByteArray()).toHex() }.toSet()
    }

    /** Private storage: nothing but Lounge can touch the APK between its checks. */
    private fun downloadDir(): File = File(context.noBackupFilesDir, "updates").apply { mkdirs() }

    /** Shared storage the shell user can read, used only for the moment of a Power Setup install. */
    private fun stagingDir(): File? = context.getExternalFilesDir(null)?.let { File(it, "updates") }

    /** Copies the APK where `pm` can read it and checks the copy, right before it is installed. */
    private fun stage(file: File, sha256: String, release: Release): File {
        val dir = stagingDir()?.apply { mkdirs() } ?: throw UpdateProblem(context.getString(R.string.update_manager_not_staged))
        val staged = File(dir, file.name)
        file.copyTo(staged, overwrite = true)
        try {
            verify(staged, sha256, release)
        } catch (e: Exception) {
            staged.delete()
            throw e
        }
        return staged
    }

    /** Copies the profile where `pm` can read it and checks the copy, like the APK beside it. */
    private fun stageProfile(file: File, sha256: String): StagedProfile {
        val dir = stagingDir()?.apply { mkdirs() } ?: throw IllegalStateException("There is no shared storage for Power Setup to read from")
        val staged = File(dir, file.name)
        file.copyTo(staged, overwrite = true)
        if (sha256(staged) != sha256) {
            staged.delete()
            throw IllegalStateException("The profile changed after it was checked")
        }
        return StagedProfile(staged.absolutePath, sha256, digest(staged, "SHA-1"), "pm install-create -r -i ${context.packageName}")
    }

    private fun installAction(file: File, sha256: String, sha1: String, profile: StagedProfile?, reopen: String?): PowerAction = PowerAction(
        "install_update",
        "Install an update",
        "Installs the downloaded Lounge update without a prompt.",
        installCommand(file.absolutePath, sha256, sha1, "pm install -r -i ${context.packageName}", profile = profile, reopen = reopen),
        timeoutMs = 5 * 60_000,
    )

    /**
     * The shell command that opens Lounge again once an update is in, or null when nothing can. It
     * names a category, not an activity, so it finds the entry in the version that has just gone in.
     */
    private fun reopenCommand(): String? = reopenIntent(context)?.categories?.firstOrNull()?.let { category ->
        "am start -a ${Intent.ACTION_MAIN} -c $category" + if (category == Intent.CATEGORY_HOME) "" else " -p ${shellQuote(context.packageName)}"
    }

    // ----- network -----

    /** The latest release and the text it was read from, which is kept for the next start. */
    private suspend fun fetchLatest(): Pair<Release?, String?> = withContext(Dispatchers.IO) {
        val conn = open("https://api.github.com/repos/$repo/releases/latest").apply {
            setRequestProperty("Accept", "application/vnd.github+json")
            setRequestProperty("X-GitHub-Api-Version", "2022-11-28")
        }
        try {
            when (conn.responseCode) {
                200 -> conn.inputStream.bufferedReader().readText().let { Release.parse(it) to it }
                404 -> null to null
                403, 429 -> throw UpdateProblem(context.getString(R.string.update_manager_rate_limited))
                else -> throw UpdateProblem(context.getString(R.string.update_manager_unexpected_answer)).also { Log.w(TAG, "updates: GitHub answered HTTP ${conn.responseCode}") }
            }
        } finally {
            conn.disconnect()
        }
    }

    /** The APK and the hash it was checked against. */
    private suspend fun fetchApk(release: Release): Pair<File, String> = withContext(Dispatchers.IO) {
        val target = fileFor(release)
        // What an earlier release left is in the way of this one. With no room even so, nothing
        // is asked for, and waiting for room costs no data.
        downloadDir().listFiles()?.filter { it != target }?.forEach { it.delete() }
        if (downloadDir().usableSpace < release.apkSize + ROOM_TO_SPARE) throw NoRoom(context.getString(R.string.update_manager_not_stored))
        val expected = release.sha256 ?: listedHash(release, release.apkName)
            ?: throw UpdateProblem(context.getString(R.string.update_manager_no_checksum), settled = true)
        var lastReported = 0f
        // A body that never ends must not fill the storage.
        fetchChecked(release.apkUrl, target, expected, limit = 2 * release.apkSize) { done, length ->
            val total = length.takeIf { it > 0 } ?: release.apkSize
            val p = if (total > 0) (done.toFloat() / total).coerceIn(0f, 1f) else 0f
            if (p - lastReported >= 0.02f) {
                lastReported = p
                _state.value = UpdateState.Downloading(release, p)
            }
        }
        downloadDir().listFiles()?.filter { it != target }?.forEach { it.delete() }
        prefs.edit().putString(KEY_APK_HASH, "${release.apkName} $expected").apply()
        target to expected
    }

    /** The profile this device would install with [release], fetched and checked like the APK. */
    private fun fetchProfile(release: Release) {
        if (profilesRefused()) return
        val profile = release.profileFor(Build.VERSION.SDK_INT) ?: return
        val expected = profile.sha256 ?: listedHash(release, profile.name)
            ?: throw IllegalStateException("the release has no checksum for ${profile.name}")
        fetchChecked(profile.url, File(downloadDir(), profile.name), expected, limit = Release.MAX_PROFILE_BYTES)
        prefs.edit().putString(KEY_PROFILE_HASH, "${profile.name} $expected").apply()
    }

    /** The hash the release's SHA256SUMS lists for [name]. */
    private fun listedHash(release: Release, name: String): String? = release.sumsUrl?.let { url ->
        open(url).run { try { Release.hashFromSums(inputStream.bufferedReader().readText(), name) } finally { disconnect() } }
    }

    /**
     * Downloads [url] to [target], which appears only once the whole body matched [expected]. A
     * body past [limit] bytes is given up on. [progress] hears the bytes so far and the length the
     * server named.
     */
    private fun fetchChecked(url: String, target: File, expected: String, limit: Long, progress: (done: Long, length: Long) -> Unit = { _, _ -> }) {
        val partial = File(target.path + ".part")
        val conn = open(url)
        try {
            if (conn.responseCode != 200) throw UpdateProblem(context.getString(R.string.update_manager_not_sent)).also { Log.w(TAG, "updates: the download answered HTTP ${conn.responseCode}") }
            val length = conn.contentLengthLong
            val digest = MessageDigest.getInstance("SHA-256")
            conn.inputStream.use { input ->
                onStorage(context.resources) { partial.outputStream() }.use { out ->
                    val buf = ByteArray(64 * 1024)
                    var done = 0L
                    while (true) {
                        val n = input.read(buf)
                        if (n < 0) break
                        if (done + n > limit) throw UpdateProblem(context.getString(R.string.update_manager_too_large))
                        onStorage(context.resources) { out.write(buf, 0, n) }
                        digest.update(buf, 0, n)
                        done += n
                        progress(done, length)
                    }
                }
            }
            if (digest.digest().toHex() != expected) throw UpdateProblem(context.getString(R.string.update_manager_checksum_mismatch))
            if (!partial.renameTo(target)) throw UpdateProblem(context.getString(R.string.update_manager_not_stored))
        } finally {
            partial.delete()
            conn.disconnect()
        }
    }

    private fun open(url: String): HttpURLConnection = (URL(url).openConnection() as HttpURLConnection).apply {
        connectTimeout = 15_000
        readTimeout = 30_000
        instanceFollowRedirects = true
        setRequestProperty("User-Agent", "Lounge/$currentVersion (Android ${Build.VERSION.RELEASE})")
    }

    // ----- Android's installer -----

    /**
     * Commits a session for the APK, with [profile] beside it when there is one. A session that
     * will not take the profile is dropped for one without it.
     */
    private fun commitSession(release: Release, file: File, sha256: String, silent: Boolean, profile: Pair<File, String>?) {
        if (profile != null) {
            try {
                return commit(release, file, sha256, silent, profile)
            } catch (e: ProfileNotTaken) {
                Log.w(TAG, "updates: the session did not take the profile: ${e.cause?.message}; installing without it")
            }
        }
        commit(release, file, sha256, silent, null)
    }

    /** The profile could not be put in the session, whatever else is true of the update. */
    private class ProfileNotTaken(cause: Throwable?) : IllegalStateException(cause)

    /** Streams the files into a session, hashing what is written, and commits only if each matches its hash. */
    private fun commit(release: Release, file: File, sha256: String, silent: Boolean, profile: Pair<File, String>?) {
        val installer = context.packageManager.packageInstaller
        installer.mySessions.forEach { runCatching { installer.abandonSession(it.sessionId) } }
        val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply {
            setAppPackageName(context.packageName)
            setSize(file.length() + (profile?.first?.length() ?: 0L))
            if (Build.VERSION.SDK_INT >= 31) {
                setRequireUserAction(if (silent) PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED else PackageInstaller.SessionParams.USER_ACTION_REQUIRED)
            }
            if (Build.VERSION.SDK_INT >= 33) setPackageSource(PackageInstaller.PACKAGE_SOURCE_OTHER)
        }
        val id = installer.createSession(params)
        activeSession = id
        try {
            installer.openSession(id).use { session ->
                if (write(session, "lounge.apk", file) != sha256) throw IllegalStateException("The update changed while it was being installed")
                if (profile != null) {
                    // Android pairs a profile with the APK of the same name.
                    val written = try {
                        write(session, "lounge.dm", profile.first)
                    } catch (e: Exception) {
                        throw ProfileNotTaken(e)
                    }
                    if (written != profile.second) throw ProfileNotTaken(IllegalStateException("it changed while it was being installed"))
                }
                val intent = Intent(context, InstallReceiver::class.java).setAction(ACTION_RESULT).putExtra(EXTRA_TAG, release.tag)
                val pending = PendingIntent.getBroadcast(context, id, intent, PendingIntent.FLAG_MUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
                pendingProfile = profile != null
                if (silent && pendingInteractive && onScreen) setReturnAlarm(RETURN_SOON_MS)
                session.commit(pending.intentSender)
            }
        } catch (e: Exception) {
            runCatching { installer.abandonSession(id) }
            throw e
        }
        Log.i(TAG, "updates: session $id committed for ${release.tag}${if (profile != null) " with its profile" else ""}")
    }

    /** Streams [file] into [session] as [name] and returns the SHA-256 of what was written. */
    private fun write(session: PackageInstaller.Session, name: String, file: File): String {
        val digest = MessageDigest.getInstance("SHA-256")
        session.openWrite(name, 0, file.length()).use { out ->
            file.inputStream().use { input ->
                val buf = ByteArray(64 * 1024)
                while (true) {
                    val n = input.read(buf)
                    if (n < 0) break
                    out.write(buf, 0, n)
                    digest.update(buf, 0, n)
                }
            }
            session.fsync(out)
        }
        return digest.digest().toHex()
    }

    @Volatile private var workScope: CoroutineScope? = null
    @Volatile private var awaitingPermission = false
    @Volatile private var leavingForPermission = false
    @Volatile private var pendingInteractive = false
    /** The release the last session was committed for. */
    @Volatile private var pendingRelease: Release? = null
    @Volatile private var pendingFile: File? = null
    @Volatile private var pendingHash: String? = null
    /** Whether the session being answered carried a profile. */
    @Volatile private var pendingProfile = false
    @Volatile private var pendingSilent = false
    @Volatile private var activeSession = -1

    /** Android's answer for a session; one from an earlier process is not ours to act on. */
    internal fun onInstallResult(sessionId: Int, status: Int, message: String?, confirm: Intent?) {
        if (sessionId != activeSession) {
            Log.i(TAG, "updates: ignoring status $status for session $sessionId")
            return
        }
        val release = _state.value.release
        when (status) {
            PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                // Nothing goes in until the person has answered.
                dropReturnAlarm(context)
                val file = pendingFile
                if (release != null && confirm != null && file != null) {
                    confirm.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                    _state.value = UpdateState.NeedsConfirmation(release, file, confirm)
                    if (pendingInteractive && onScreen) _confirmRequests.tryEmit(confirm)
                }
                // The session is still open: whoever asked for it is asked again if it has to be retried.
                return
            }
            PackageInstaller.STATUS_SUCCESS -> Log.i(TAG, "updates: installed")
            else -> {
                val failed = pendingRelease
                val file = pendingFile
                val hash = pendingHash
                val scope = workScope
                // A device can refuse a profile and fail the whole install with it, so the update
                // goes in once more without one.
                val blame = profileBlame(pendingProfile, status, message)
                if (blame != ProfileBlame.None && failed != null && file != null && hash != null && scope != null) {
                    Log.w(TAG, "updates: install status $status with the profile: $message; installing without it")
                    // Written through before the next install can end this process.
                    prefs.edit().putString(KEY_PROFILE_SUSPECT, failed.tag).putBoolean(KEY_PROFILE_NAMED, blame == ProfileBlame.Named).commit()
                    val interactive = pendingInteractive
                    // Android asks the person about a quiet install that follows another too closely.
                    val wait = if (pendingSilent) SILENT_AGAIN_MS else 0L
                    scope.launch(Dispatchers.IO) {
                        delay(wait)
                        work.withLock {
                            // Only if nothing else has taken this update on in the meantime.
                            val now = _state.value
                            val untouched = activeSession == sessionId && now.release?.tag == failed.tag && (now is UpdateState.Installing || now is UpdateState.NeedsConfirmation)
                            if (!untouched) return@withLock
                            _state.value = UpdateState.Ready(failed, file, hash, currentPath())
                            // A quiet install still waits for its moment; a later pass takes it then.
                            if (interactive || mayInstallNow(currentPath())) installLocked(interactive)
                        }
                    }
                    return
                }
                // An install that fails with no profile in it clears the suspicion of one. A cancel says nothing either way.
                if (!pendingProfile && status != PackageInstaller.STATUS_FAILURE_ABORTED) prefs.edit().remove(KEY_PROFILE_SUSPECT).remove(KEY_PROFILE_NAMED).apply()
                Log.w(TAG, "updates: install status $status: $message")
                val final = installNeverWorks(status)
                // Android having no room for it says nothing of the release, so it is tried again while that lasts.
                if (status != PackageInstaller.STATUS_FAILURE_STORAGE) noteFailure(release, final)
                // Only Android refusing a quiet install says quiet installs do not work here; storage or a cancel does not.
                if (pendingSilent && status == PackageInstaller.STATUS_FAILURE_BLOCKED) prefs.edit().putString(KEY_SILENT_BLOCKED_AT, currentVersion).apply()
                // Cancelled or refused: a later quiet update must not pull Lounge to the front.
                dropReturn()
                _state.value = failed(installProblem(context.resources, status), release)
            }
        }
        pendingInteractive = false
    }

    companion object {
        internal const val TAG = "Lounge"
        internal const val ACTION_RESULT = "tv.lounge.update.RESULT"
        internal const val EXTRA_TAG = "tag"
        internal const val PREFS = "updates"
        internal const val KEY_RETURN = "return_after_install"
        /** How long after a person starts an install Lounge still opens itself when it lands. */
        internal const val RETURN_WITHIN_MS = 10 * 60_000L
        /** When the alarm opens Lounge after a quiet install starts: later than Android needs to put it in. */
        private const val RETURN_ALARM_MS = 60_000L
        /** The same with someone waiting in front of the TV, from when Android has the update. */
        private const val RETURN_SOON_MS = 25_000L
        /** On what the alarm opens. Lounge already in front takes it for no press of Home. */
        const val EXTRA_AFTER_UPDATE = "after_update"
        /** A screensaver heard of this soon after Lounge left the screen is what took it off. */
        private const val JUST_LEFT_MS = 5_000L
        private const val KEY_MODE = "mode"
        /** Whether to check by itself, read where there is no [KEY_MODE]. */
        private const val KEY_AUTO = "auto"
        private const val KEY_LAST_CHECK = "last_check"
        private const val KEY_SEEN_VERSION = "seen_version"
        private const val KEY_CAME_AS_UPDATE = "came_as_update"
        private const val KEY_RELEASE_JSON = "release_json"
        private const val KEY_SILENT_BLOCKED_AT = "silent_blocked_at"
        private const val KEY_APK_HASH = "apk_hash"
        private const val KEY_APK_SEEN = "apk_seen"
        private const val KEY_PROFILE_HASH = "profile_hash"
        /** The release being installed again without its profile, to learn whether the profile was why it failed. */
        private const val KEY_PROFILE_SUSPECT = "profile_suspect"
        /** Whether Android named the profile when that release failed with it. */
        private const val KEY_PROFILE_NAMED = "profile_named"
        /** The Android build that refused a profile; a system update may accept one again. */
        private const val KEY_PROFILE_REFUSED = "profile_refused"
        private const val KEY_FAILED_TAG = "failed_tag"
        private const val KEY_FAILED_TRIES = "failed_tries"
        /** Since when an update has waited to replace the version named by [KEY_WAITING_ON]. */
        private const val KEY_WAITING_FROM = "waiting_from"
        private const val KEY_WAITING_ON = "waiting_on"
        private const val FIRST_DELAY_MS = 45_000L
        /** How long a mode is left before the background pass acts on it. */
        private const val MODE_SETTLES_MS = 10_000L
        private const val TICK_MS = 15 * 60_000L
        private const val CHECK_EVERY_MS = 12 * 3_600_000L
        private const val RETRY_AFTER_MS = 3_600_000L

        /** A look this long overdue is taken whatever Android says of the network, so a TV that reports none wrongly still finds its updates. */
        private const val CHECK_OVERDUE_MS = 36 * 3_600_000L
        /** How long the pass for the home's return waits, for a network that has only just come up. */
        private const val RETURN_DELAY_MS = 10_000L

        /**
         * Whether the background pass looks for a release now: the last look is old enough, and
         * there is a network to look over or the look is long overdue.
         */
        internal fun checkDue(now: Long, lastAttemptMs: Long, online: Boolean): Boolean {
            val since = now - lastAttemptMs
            return since > CHECK_EVERY_MS && (online || since > CHECK_OVERDUE_MS)
        }

        /** Whether a failed attempt is made again now: after an hour, or at once when it failed for want of a network and there is one. */
        internal fun retryDue(now: Long, failedAtMs: Long, online: Boolean, failedOffline: Boolean): Boolean =
            online && (failedOffline || now - failedAtMs > RETRY_AFTER_MS)
        private const val INSTALL_TIMEOUT_MS = 10 * 60_000L
        /** What the storage must have free beyond the file's own size before it is downloaded. */
        private const val ROOM_TO_SPARE = 8L * 1024 * 1024
        /** How often, and how far apart, a waiting update is looked at once the screen has gone off. */
        private const val SCREEN_OFF_LOOKS = 20
        private const val SCREEN_OFF_LOOK_MS = 1_000L
        /** How long the TV is kept awake for that, with time for a second install without the profile. */
        private const val KEPT_AWAKE_MS = 2 * 60_000L
        /** How long the words stay up before Android's screen covers them. */
        private const val HINT_MS = 1_500L
        /** How long after one quiet install Android lets the next go in unasked, with some to spare. */
        private const val SILENT_AGAIN_MS = 40_000L

        /** The one manager in the process, for the install receiver. */
        @Volatile internal var current: UpdateManager? = null

        internal fun shellQuote(value: String): String = "'" + value.replace("'", "'\\''") + "'"

        /**
         * Copies the staged APK into the shell user's own directory and checks that copy before
         * [install] reads it: on Android 10 and earlier other apps can write to shared storage, but
         * not there, and the copy is the shell user's alone. A toybox without sha256sum checks [sha1]
         * instead. With a [profile] that passes the same check the two go in through one session,
         * else the APK goes in alone, and [reopen] runs once an install has gone in.
         */
        internal fun installCommand(source: String, sha256: String, sha1: String, install: String, copy: String = "/data/local/tmp/lounge-update.apk", profile: StagedProfile? = null, reopen: String? = null): String {
            val t = shellQuote(copy)
            val reopened = listOfNotNull(reopen?.let { "if [ \"\$r\" = 0 ]; then $it >/dev/null 2>&1; fi" })
            val checked = listOf(
                // Installing stops Lounge and with it the connection running this, so the script ignores what that sends and carries on.
                "trap '' HUP PIPE TERM",
                "umask 077",
                "rm -f $t",
                "cp ${shellQuote(source)} $t || exit 1",
                "if command -v sha256sum >/dev/null; then set -- \$(sha256sum $t); want=${shellQuote(sha256)}; else set -- \$(sha1sum $t); want=${shellQuote(sha1)}; fi",
                "if [ \"\$1\" != \"\$want\" ]; then rm -f $t; echo 'The update changed before it was installed'; exit 1; fi",
            )
            if (profile == null) return (checked + listOf("$install $t; r=\$?", "rm -f $t") + reopened + "exit \$r").joinToString("\n")
            val p = shellQuote(profile.copy)
            return (checked + listOf(
                "r=1",
                "rm -f $p",
                "if cp ${shellQuote(profile.source)} $p; then",
                "if command -v sha256sum >/dev/null; then set -- \$(sha256sum $p); want=${shellQuote(profile.sha256)}; else set -- \$(sha1sum $p); want=${shellQuote(profile.sha1)}; fi",
                "if [ \"\$1\" = \"\$want\" ]; then",
                // The session's number is what stands between the brackets of pm's answer.
                "s=\$(${profile.session}); s=\${s##*\\[}; s=\${s%%\\]*}",
                "if pm install-write \"\$s\" lounge.apk $t >/dev/null && pm install-write \"\$s\" lounge.dm $p >/dev/null && pm install-commit \"\$s\" >/dev/null; then r=0; else pm install-abandon \"\$s\" >/dev/null 2>&1; fi",
                "fi",
                "fi",
                "if [ \"\$r\" != 0 ]; then $install $t; r=\$?; fi",
                "rm -f $t $p",
            ) + reopened + "exit \$r").joinToString("\n")
        }

        /** Whether an update signed by [update] may replace an app signed by [installed]: every current signer must be among them. */
        internal fun signedLike(installed: Set<String>, update: Set<String>): Boolean =
            installed.isNotEmpty() && update.containsAll(installed)

        private fun ByteArray.toHex(): String = joinToString("") { "%02x".format(it) }
    }
}

/** A failure whose message is a sentence for the screen. [settled] when it also says what happens next. */
internal open class UpdateProblem(message: String, val settled: Boolean = false) : IllegalStateException(message)

/** The TV's storage having no room to begin a download, which says nothing of the release. */
internal class NoRoom(message: String) : UpdateProblem(message)

/** Runs a read or write of the TV's own storage, so a failure there is not blamed on the network. */
internal inline fun <T> onStorage(resources: Resources, block: () -> T): T = try {
    block()
} catch (e: java.io.IOException) {
    throw UpdateProblem(resources.getString(R.string.update_manager_not_stored)).apply { initCause(e) }
}

/** What went wrong, as a sentence, and whether it already says what happens next. The raw reason goes to the log. */
internal fun failureCause(resources: Resources, e: Throwable): Pair<String, Boolean> = when (e) {
    is UpdateProblem -> e.message.orEmpty() to e.settled
    is java.net.UnknownHostException, is java.net.ConnectException, is java.net.NoRouteToHostException ->
        resources.getString(R.string.update_manager_unreachable) to false
    is java.net.SocketTimeoutException -> resources.getString(R.string.update_manager_timed_out) to false
    is javax.net.ssl.SSLException -> resources.getString(R.string.update_manager_not_secure) to false
    is java.io.IOException -> resources.getString(R.string.update_manager_dropped) to false
    else -> resources.getString(R.string.update_manager_did_not_go_through) to false
}

/** Whether Android's answer to an install means this release can never install here. */
internal fun installNeverWorks(status: Int): Boolean =
    status == PackageInstaller.STATUS_FAILURE_INCOMPATIBLE || status == PackageInstaller.STATUS_FAILURE_CONFLICT || status == PackageInstaller.STATUS_FAILURE_INVALID

/** Android's refusal of an install, in words; only a refusal that could go better is followed by what happens next. */
internal fun installProblem(resources: Resources, status: Int): UpdateProblem = when {
    status == PackageInstaller.STATUS_FAILURE_ABORTED -> UpdateProblem(resources.getString(R.string.update_manager_install_cancelled), settled = true)
    status == PackageInstaller.STATUS_FAILURE_BLOCKED -> UpdateProblem(resources.getString(R.string.update_manager_install_blocked), settled = true)
    status == PackageInstaller.STATUS_FAILURE_STORAGE -> UpdateProblem(resources.getString(R.string.update_manager_install_no_space), settled = true)
    status == PackageInstaller.STATUS_FAILURE_INCOMPATIBLE -> UpdateProblem(resources.getString(R.string.update_manager_install_incompatible), settled = true)
    installNeverWorks(status) -> UpdateProblem(resources.getString(R.string.update_manager_install_refused), settled = true)
    else -> UpdateProblem(resources.getString(R.string.update_manager_install_failed))
}

/** Android's answer to an install session. */
class InstallReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != UpdateManager.ACTION_RESULT) return
        val sessionId = intent.getIntExtra(PackageInstaller.EXTRA_SESSION_ID, -1)
        val status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)
        val message = intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE)
        @Suppress("DEPRECATION")
        val confirm = intent.getParcelableExtra<Intent>(Intent.EXTRA_INTENT)
        UpdateManager.current?.onInstallResult(sessionId, status, message, confirm)
    }
}

/**
 * Android replaced Lounge with an update. When the person started it from Lounge, open Lounge again
 * rather than leaving them in whatever app was behind it: as the home screen where it is one.
 */
class UpdatedReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != Intent.ACTION_MY_PACKAGE_REPLACED) return
        val prefs = context.getSharedPreferences(UpdateManager.PREFS, Context.MODE_PRIVATE)
        val askedAt = prefs.getLong(UpdateManager.KEY_RETURN, 0L)
        prefs.edit().remove(UpdateManager.KEY_RETURN).apply()
        dropReturnAlarm(context)
        if (System.currentTimeMillis() - askedAt > UpdateManager.RETURN_WITHIN_MS) return
        val open = reopenIntent(context) ?: return
        runCatching { context.startActivity(open.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
            .onFailure { Log.w(UpdateManager.TAG, "updates: could not reopen Lounge: ${it.message}") }
    }
}

/** What the alarm after an install opens, made as [flag] says, or null when there is nothing to open. */
private fun returnAlarm(context: Context, flag: Int): PendingIntent? =
    reopenIntent(context)?.let { PendingIntent.getActivity(context, 0, it.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK).putExtra(UpdateManager.EXTRA_AFTER_UPDATE, true), flag or PendingIntent.FLAG_IMMUTABLE) }

internal fun dropReturnAlarm(context: Context) {
    runCatching {
        val open = returnAlarm(context, PendingIntent.FLAG_NO_CREATE) ?: return
        context.getSystemService(AlarmManager::class.java)?.cancel(open)
        open.cancel()
    }
}

/** What opens Lounge again: the home screen when Lounge is the home app, otherwise its own entry. */
fun reopenIntent(context: Context): Intent? {
    val pm = context.packageManager
    val home = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_HOME)
    val isHome = pm.resolveActivity(home, PackageManager.MATCH_DEFAULT_ONLY)?.activityInfo?.packageName == context.packageName
    return if (isHome) home else pm.getLeanbackLaunchIntentForPackage(context.packageName) ?: pm.getLaunchIntentForPackage(context.packageName)
}

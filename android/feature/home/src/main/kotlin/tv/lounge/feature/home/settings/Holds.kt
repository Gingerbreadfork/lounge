package tv.lounge.feature.home.settings

import android.app.AppOpsManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.provider.Settings
import androidx.annotation.StringRes
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import tv.lounge.core.CoreClient
import tv.lounge.core.HomeSnapshot
import tv.lounge.design.LoungeIcons
import tv.lounge.design.LoungeTheme
import tv.lounge.design.R as DesignR
import tv.lounge.platform.HomeButton
import tv.lounge.platform.HomeRun
import tv.lounge.platform.Holds
import tv.lounge.platform.HoldsFound
import tv.lounge.platform.Lost
import tv.lounge.platform.Prefs
import tv.lounge.platform.RemoteButtonKeys
import tv.lounge.platform.Repair
import tv.lounge.platform.ServiceRestart
import tv.lounge.power.PowerSetup
import tv.lounge.power.PowerStatus
import tv.lounge.feature.home.R
import tv.lounge.feature.home.about.shown
import tv.lounge.feature.home.isDefaultHome
import tv.lounge.feature.home.sheets.SheetRow
import tv.lounge.feature.home.sheets.WHOLE

/** What the last check found, for the Access page and its repairs. */
@Immutable
data class HoldsReport(
    val lost: List<Lost> = emptyList(),
    /** The home screens Power Setup switched off that are on again, by package and by name. */
    val homesBackOn: Set<String> = emptySet(),
    val homesBackOnNames: List<String> = emptyList(),
    /** Button presses is on in Android's settings, so it only has to be started again. */
    val buttonsListed: Boolean = false,
    /** Power Setup gave Lounge leave to write Android's settings itself. */
    val canWriteSettings: Boolean = false,
)

/**
 * Checks that what Lounge was set up to hold on this TV still holds: the home screen, the other
 * home screens Power Setup switched off, Button presses and Power Setup. It raises a notice on the
 * home for what was lost and starts Button presses again by itself where that is safe.
 */
class HoldWatch(
    private val context: Context,
    private val prefs: Prefs,
    private val power: PowerSetup,
    /** Whether Lounge started as it should, as the key service asks before it takes Home. */
    private val working: () -> Boolean = { true },
    private val core: () -> CoreClient?,
) {
    private val lock = Mutex()
    /** Outlives whoever asked, so a repair once begun is finished. */
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val restart = ServiceRestart(scope, busy = { RemoteButtonKeys.restarting = it }) { component ->
        prefs.setRestarting(component, bootCount())
    }

    private fun bootCount(): Long? = runCatching { Settings.Global.getLong(context.contentResolver, Settings.Global.BOOT_COUNT) }.getOrNull()
    private val _report = MutableStateFlow(HoldsReport())
    val report: StateFlow<HoldsReport> = _report.asStateFlow()
    @Volatile private var mendedAt: Long? = null

    /** Checks once the key service has had time to start, which just after the TV is switched on takes longer. */
    suspend fun checkWhenSettled() {
        delay(maxOf(SETTLE_MS, JUST_STARTED_MS - android.os.SystemClock.elapsedRealtime()))
        check()
    }

    /** Checks now, starting Button presses again first where that is safe. Reads settings and the package list, so it runs off the main thread. */
    suspend fun check() = withContext(Dispatchers.IO) {
        lock.withLock {
            var found = read()
            val now = android.os.SystemClock.elapsedRealtime()
            val mayMend = mendedAt.let { it == null || now - it > MEND_AGAIN_MS }
            if (mayMend && found.lost.any { Holds.mendsItself(it, found.canWriteSettings) }) {
                mendedAt = now
                android.util.Log.i("Lounge", "holds: Button presses is on but not running, so it is started again")
                if (restartButtonPresses()) awaitRunning()
                found = read()
            }
            // A notice the person dismissed makes the TV as it is now their choice.
            val dismissed = prefs.lostNotice()?.takeIf { (key, round) -> core()?.let { runCatching { it.noticeDismissed(Holds.noticeId(key, round)) }.getOrNull() } == true }
            val accepted = dismissed?.let { (key, _) -> found.lost.firstOrNull { it.key == key } }
            if (accepted != null) {
                prefs.acceptLost(accepted, found.homesBackOn)
                found = read()
            }
            _report.value = found
            val noticed = Holds.noticed(found.lost)?.key
            val round = prefs.lostRound(noticed)
            core()?.let { runCatching { it.setLostNotice(noticed, round) } }
        }
    }

    private suspend fun read(): HoldsReport {
        val ui = prefs.all.first()
        val isHome = isDefaultHome(context)
        val known = RemoteButtonKeys.loungeIsHome.value
        RemoteButtonKeys.noteHome(isHome)
        val needed = needed(ui, isHome)
        // The service asks for keys or stops a moment after it hears which home answers Home.
        if (known != isHome && RemoteButtonKeys.on.value) withTimeoutOrNull(FILTER_SETTLE_MS) { RemoteButtonKeys.filtering.first { it == needed } }
        val homesOn = runCatching { power.homesOn() }.getOrDefault(emptySet())
        val kids = core()?.snapshots?.value?.kids == true
        var powerReady = power.status.value is PowerStatus.Ready
        val expected = prefs.noteHolds(isHome, powerReady)
        // Only a feature in use that needs Power Setup makes it worth asking the TV again.
        if (expected.power && kids && !powerReady) powerReady = runCatching { power.refresh() }.getOrNull() is PowerStatus.Ready
        val listed = buttonPressesListed(context)
        val found = HoldsFound(isHome, homesOn, listed, running(needed), needed, powerReady, kids)
        val backOn = Holds.homesBackOn(expected, found)
        return HoldsReport(
            lost = Holds.lost(expected, found),
            homesBackOn = backOn,
            homesBackOnNames = backOn.map { pkg -> appLabel(pkg) },
            buttonsListed = listed,
            canWriteSettings = canWriteSettings,
        )
    }

    /** Whether the key service has a job for the keys now, as it decides that itself. */
    private fun needed(ui: Prefs.UiPrefs, isHome: Boolean?): Boolean =
        HomeButton.wantsKeys(ui.remoteButtons.isNotEmpty(), listening = false, homeSwitch = ui.homeButton, loungeIsHome = isHome, working = working())

    /** Whether Android has the key service running and, while it has a job, taking keys. */
    private fun running(needed: Boolean): Boolean = RemoteButtonKeys.on.value && (RemoteButtonKeys.filtering.value || !needed)

    /** Waits a while for the key service to be running as [running] reads it. */
    private suspend fun awaitRunning() {
        val needed = needed(prefs.all.first(), RemoteButtonKeys.loungeIsHome.value)
        withTimeoutOrNull(RESTART_SETTLE_MS) {
            combine(RemoteButtonKeys.on, RemoteButtonKeys.filtering) { on, filtering -> on && (filtering || !needed) }.first { it }
        }
    }

    private fun appLabel(pkg: String): String = runCatching {
        context.packageManager.getApplicationLabel(context.packageManager.getApplicationInfo(pkg, 0)).toString()
    }.getOrDefault(pkg)

    /** Whether Power Setup gave Lounge leave to write Android's settings itself. */
    val canWriteSettings: Boolean get() = context.checkSelfPermission(WRITE_SECURE_SETTINGS) == PackageManager.PERMISSION_GRANTED

    /**
     * Starts Button presses again with the leave Power Setup gave, for a press on its own row,
     * whether or not anything needs it now, and returns whether Android has it running after.
     */
    suspend fun startButtonPresses(): Boolean = withContext(Dispatchers.IO) {
        val on = restartButtonPresses() && withTimeoutOrNull(RESTART_SETTLE_MS) { RemoteButtonKeys.on.first { it } } != null
        check()
        on
    }

    /**
     * Puts [lost] right as [Holds.repair] says, for a press on the Access page, and returns whether
     * it holds again. A repair by hand is the page's own and returns false here.
     */
    suspend fun mend(lost: Lost): Boolean = withContext(Dispatchers.IO) {
        val last = report.value
        val home = lost == Lost.Home || lost == Lost.HomeBackOn
        val ran = when (Holds.repair(lost, power.status.value is PowerStatus.Ready, last.canWriteSettings)) {
            Repair.PowerSetup -> power.finish {
                runCatching { if (home) power.runAll(power.takeHome(last.homesBackOn)).ok else power.run(power.remoteButtons).ok }.getOrDefault(false)
            }
            Repair.OwnSetting -> restartButtonPresses()
            Repair.ByHand -> false
        }
        if (ran && !home) awaitRunning()
        check()
        ran && report.value.lost.none { it.key == lost.key }
    }

    /**
     * Notes the other home screens Power Setup switches off or back on, from how its actions went,
     * so a home switched back on by an update is told apart from one given back on purpose.
     */
    suspend fun followPowerSetup() {
        power.ran.collect { id ->
            when (val run = Holds.homeRun(id)) {
                is HomeRun.Off -> prefs.noteHomesOff(setOf(run.packageName), emptySet())
                is HomeRun.On -> prefs.noteHomesOff(emptySet(), setOf(run.packageName))
                // Each time, however often it ran before, so a home given back and taken again is noted again.
                HomeRun.Taken -> prefs.noteHomeTaken()
                null -> Unit
            }
        }
    }

    /** Checks again when the notice leaves the home, as it does when dismissed on the TV or the phone. */
    suspend fun followNotice(snapshots: Flow<HomeSnapshot>) {
        snapshots.map { snap -> snap.kids to snap.rows.any { it.id.startsWith(NOTICE) } }
            .distinctUntilChanged()
            .collect { (kids, shown) -> if (!kids && !shown && report.value.lost.isNotEmpty()) check() }
    }

    /**
     * Finishes a restart of Button presses that the process ending cut short, putting it back in
     * Android's list, when it is plainly Lounge's own: noted in this run of the TV and with the
     * person still expecting the service. Otherwise the note is dropped and the check asks.
     */
    suspend fun finishCutRestart() = withContext(Dispatchers.IO) {
        val (component, boot) = prefs.restarting() ?: return@withContext
        if (Holds.finishesRestart(boot, bootCount(), prefs.holdsExpected.first().buttons)) {
            android.util.Log.i("Lounge", "holds: a restart of Button presses was cut short, so it is put back")
            val resolver = context.contentResolver
            val key = Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES
            runCatching { Settings.Secure.putString(resolver, key, Holds.servicesWith(Settings.Secure.getString(resolver, key), component)) }
                .onFailure { android.util.Log.w("Lounge", "holds: Button presses was not put back", it) }
        }
        prefs.setRestarting(null)
    }

    /** Starts Button presses again with the leave Power Setup gives, by writing Android's list without it and then with it. */
    private suspend fun restartButtonPresses(): Boolean {
        val resolver = context.contentResolver
        val key = Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES
        val forms = buttonPressesNames(context)
        val mine = forms.firstOrNull { Holds.listed(Settings.Secure.getString(resolver, key), it) } ?: forms.first()
        val listed = restart.restart(mine, read = { Settings.Secure.getString(resolver, key) }, write = { Settings.Secure.putString(resolver, key, it) })
        if (!listed) android.util.Log.w("Lounge", "holds: the accessibility setting was not written")
        if (listed) runCatching { Settings.Secure.putString(resolver, Settings.Secure.ACCESSIBILITY_ENABLED, "1") }
        return listed
    }

    companion object {
        /** How long Android is given to start the key service, after a start or a wake. */
        const val SETTLE_MS = 8_000L
        /** How long Android is given to start the key service after Lounge writes it back into the list, which a TCL TV takes the longest over. */
        const val RESTART_SETTLE_MS = 20_000L
        /** Lounge starts Button presses by itself at most this often, so a TV that never starts it is not written to again and again. */
        private const val MEND_AGAIN_MS = 10 * 60_000L
        /** How long after the TV is switched on Android may still be starting accessibility services. */
        private const val JUST_STARTED_MS = 2 * 60_000L
        private const val WRITE_SECURE_SETTINGS = "android.permission.WRITE_SECURE_SETTINGS"
        private const val NOTICE = "notice:lost:"
        /** How long the key service is given to ask for keys, or stop, once it hears which home answers Home. */
        private const val FILTER_SETTLE_MS = 1_500L
    }
}

/** The check of what Lounge holds, where the home provides one. */
val LocalHoldWatch = staticCompositionLocalOf<HoldWatch?> { null }

/** The names Android may list the key service under in its settings, the long form first. */
internal fun buttonPressesNames(context: Context): List<String> =
    ComponentName(context.packageName, "tv.lounge.launcher.RemoteButtonService").let { listOf(it.flattenToString(), it.flattenToShortString()) }

/** Whether Button presses is on in Android's Accessibility settings, running or not. */
internal fun buttonPressesListed(context: Context): Boolean {
    val list = runCatching { Settings.Secure.getString(context.contentResolver, Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES) }.getOrNull()
    return buttonPressesNames(context).any { Holds.listed(list, it) }
}

/**
 * Whether Android may grey out Lounge's switch under Accessibility until "Allow restricted
 * settings" is chosen on Lounge's page, as it does from Android 13 for an app installed from a
 * file. Where that cannot be read, it may.
 */
internal fun restrictedSettingsMayApply(context: Context): Boolean {
    if (android.os.Build.VERSION.SDK_INT < 33) return false
    val mode = runCatching {
        context.getSystemService(AppOpsManager::class.java)?.unsafeCheckOpNoThrow("android:access_restricted_settings", android.os.Process.myUid(), context.packageName)
    }.getOrNull()
    return mode != AppOpsManager.MODE_ALLOWED
}

/**
 * Says what to do on Android's Accessibility page, then opens it with nothing under it, so Back
 * from there leads to Lounge. [listed] when Button presses is on there already and only needs
 * turning off and on. Returns false on a TV with no such page; [onFailed] runs if it would not open.
 */
internal fun leaveForAccessibility(context: Context, scope: CoroutineScope, listed: Boolean, say: (String) -> Unit, onFailed: () -> Unit): Boolean {
    val screen = Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK)
    if (runCatching { screen.resolveActivity(context.packageManager) }.getOrNull() == null) return false
    say(
        context.getString(
            when {
                listed -> R.string.remote_buttons_access_hint_again
                restrictedSettingsMayApply(context) -> R.string.remote_buttons_access_hint_restricted
                else -> R.string.remote_buttons_access_hint
            },
        ),
    )
    scope.launch {
        delay(1_500)
        runCatching { context.startActivity(screen) }.onFailure { onFailed() }
    }
    return true
}

/**
 * On a TV with a screen for choosing the home, says what to choose there and opens it a moment
 * later. Returns false where there is none, for the guide to the other ways instead.
 */
internal fun leaveForHomeChoice(context: Context, scope: CoroutineScope, say: (String) -> Unit): Boolean {
    val screen = Intent(Settings.ACTION_HOME_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    if (runCatching { screen.resolveActivity(context.packageManager) }.getOrNull() == null) return false
    say(context.getString(R.string.holds_home_choose))
    scope.launch {
        delay(1_500)
        runCatching { context.startActivity(screen) }
    }
    return true
}

/** What the Access page says of a loss: what happened, then what OK does about it. */
@Composable
private fun lostWords(lost: Lost, report: HoldsReport, repair: Repair): String {
    val happened = when (lost) {
        Lost.Home -> stringResource(R.string.holds_home_lost)
        Lost.HomeBackOn -> {
            val names = report.homesBackOnNames.reduceOrNull { listed, name -> stringResource(R.string.sheets_home_names_and, listed, name) }.orEmpty()
            stringResource(R.string.holds_home_back_on, names)
        }
        Lost.ButtonsStalled -> stringResource(R.string.holds_buttons_stalled)
        Lost.ButtonsOff -> stringResource(R.string.holds_buttons_off)
        Lost.PowerSetup -> stringResource(R.string.holds_power_lost)
    }
    @StringRes val next = when {
        repair == Repair.PowerSetup -> R.string.holds_ok_power_setup_mends
        repair == Repair.OwnSetting -> R.string.holds_ok_mends
        lost == Lost.PowerSetup || lost == Lost.HomeBackOn -> R.string.holds_ok_power_setup
        lost == Lost.Home -> R.string.holds_ok_shows_how
        report.buttonsListed -> R.string.holds_ok_accessibility_again
        else -> R.string.holds_ok_accessibility
    }
    return stringResource(R.string.holds_two_sentences, happened, stringResource(next))
}

/**
 * The rows of the Access page for what Lounge holds on this TV: the default home screen, Button
 * presses and Power Setup. Each says in plain words when what was set up has been lost, and OK
 * on it is the one press that puts it right, or that shows how where Lounge cannot.
 */
@Composable
internal fun HoldRows(
    isDefaultHome: Boolean,
    powerStatus: PowerStatus,
    onRecheckHome: () -> Unit,
    onPowerSetup: () -> Unit,
    say: (String) -> Unit,
    homeFocus: FocusRequester?,
    buttonsFocus: FocusRequester?,
    powerFocus: FocusRequester?,
) {
    val colors = LoungeTheme.colors
    val context = LocalContext.current
    val resources = LocalResources.current
    val scope = rememberCoroutineScope()
    val watch = LocalHoldWatch.current
    val report = watch?.report?.collectAsStateWithLifecycle()?.value ?: HoldsReport()
    val buttonsOn by RemoteButtonKeys.on.collectAsStateWithLifecycle()
    val openButtons = LocalOpenRemoteButtons.current
    val powerReady = powerStatus is PowerStatus.Ready
    var mending by remember { mutableStateOf<Lost?>(null) }
    LaunchedEffect(watch) { watch?.check() }

    fun repairOf(lost: Lost) = Holds.repair(lost, powerReady, report.canWriteSettings)

    fun repair(lost: Lost) {
        if (mending != null || watch == null) return
        if (repairOf(lost) != Repair.ByHand) {
            mending = lost
            scope.launch {
                val held = watch.mend(lost)
                mending = null
                say(
                    resources.getString(
                        when {
                            lost == Lost.HomeBackOn && held -> R.string.holds_home_back_off
                            lost == Lost.HomeBackOn -> R.string.holds_home_back_not_off
                            lost == Lost.Home && held -> R.string.holds_home_mended
                            lost == Lost.Home -> R.string.holds_home_not_mended
                            held -> R.string.holds_buttons_mended
                            else -> R.string.holds_buttons_not_mended
                        },
                    ),
                )
            }
            return
        }
        when {
            lost == Lost.PowerSetup || lost == Lost.HomeBackOn -> onPowerSetup()
            lost == Lost.Home -> if (!leaveForHomeChoice(context, scope, say)) onRecheckHome()
            else -> {
                val noScreen = {
                    say(resources.getString(R.string.remote_buttons_access_no_screen))
                    onPowerSetup()
                }
                if (!leaveForAccessibility(context, scope, report.buttonsListed, say, noScreen)) noScreen()
            }
        }
    }

    val working = stringResource(R.string.power_action_running)
    val homeLost = report.lost.firstOrNull { it == Lost.Home || it == Lost.HomeBackOn }
    SheetRow(
        icon = SettingsGlyphs.Home,
        title = stringResource(R.string.sheets_default_home_title),
        subtitle = homeLost?.let { lostWords(it, report, repairOf(it)) } ?: stringResource(R.string.sheets_default_home_subtitle),
        subtitleLines = if (homeLost != null) WHOLE else 3,
        value = when {
            mending != null && mending == homeLost -> working
            homeLost != null -> stringResource(R.string.holds_value_changed)
            isDefaultHome -> "Lounge"
            else -> stringResource(R.string.sheets_default_home_set_up)
        },
        accent = when {
            homeLost != null -> colors.ember
            isDefaultHome -> colors.signal
            else -> colors.dust
        },
        onClick = { if (homeLost != null) repair(homeLost) else onRecheckHome() },
        focusRequester = homeFocus,
    )
    val buttonsLost = report.lost.firstOrNull { it == Lost.ButtonsStalled || it == Lost.ButtonsOff }
    SheetRow(
        icon = SettingsGlyphs.Remote,
        title = stringResource(R.string.remote_buttons_access),
        subtitle = buttonsLost?.let { lostWords(it, report, repairOf(it)) } ?: stringResource(R.string.holds_buttons_about),
        subtitleLines = WHOLE,
        value = when {
            mending != null && mending == buttonsLost -> working
            buttonsLost != null -> stringResource(R.string.holds_value_stopped)
            buttonsOn -> stringResource(DesignR.string.common_on)
            else -> stringResource(R.string.sheets_not_allowed)
        },
        accent = when {
            buttonsLost != null -> colors.ember
            buttonsOn -> colors.signal
            else -> colors.dust
        },
        onClick = { if (buttonsLost != null) repair(buttonsLost) else openButtons() },
        focusRequester = buttonsFocus,
    )
    val powerLost = report.lost.firstOrNull { it == Lost.PowerSetup }
    SheetRow(
        icon = LoungeIcons.Power,
        title = stringResource(DesignR.string.common_power_setup),
        subtitle = powerLost?.let { lostWords(it, report, repairOf(it)) } ?: stringResource(R.string.sheets_power_subtitle),
        subtitleLines = if (powerLost != null) WHOLE else 3,
        value = stringResource(
            when (powerStatus) {
                is PowerStatus.Ready -> R.string.sheets_power_connected
                PowerStatus.WaitingForApproval -> R.string.sheets_power_waiting
                else -> R.string.sheets_power_not_connected
            },
        ),
        accent = when {
            powerReady -> colors.signal
            powerLost != null -> colors.ember
            else -> colors.dust
        },
        onClick = onPowerSetup,
        focusRequester = powerFocus,
    )
}

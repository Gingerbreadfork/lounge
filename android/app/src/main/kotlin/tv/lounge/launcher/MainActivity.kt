package tv.lounge.launcher

import android.content.Intent
import android.content.pm.PackageManager
import android.os.Bundle
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.addCallback
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.repeatOnLifecycle
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.cancelChildren
import kotlinx.coroutines.FlowPreview
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.flow.debounce
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.map
import tv.lounge.collector.inputs.InputsCollector
import tv.lounge.collector.media.MediaSessionsCollector
import tv.lounge.collector.media.NotificationFeed
import tv.lounge.collector.media.settle
import tv.lounge.collector.tvprovider.TvProviderCollector
import tv.lounge.core.Permissions
import tv.lounge.platform.UiCommand
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.ui.Modifier
import tv.lounge.design.LocalUiSounds
import tv.lounge.design.UiSounds
import androidx.core.view.WindowCompat
import androidx.lifecycle.lifecycleScope
import dagger.hilt.android.AndroidEntryPoint
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import tv.lounge.collector.apps.AppsCollector
import tv.lounge.core.CoreClient
import tv.lounge.core.CoreException
import tv.lounge.design.LoungeTheme
import tv.lounge.design.LoungeThemeVariant
import tv.lounge.design.LoungeVisuals
import tv.lounge.design.colors
import tv.lounge.design.systemReducedMotion
import tv.lounge.design.toArgbInt
import tv.lounge.feature.home.HomeScreen
import tv.lounge.feature.home.ownColors
import tv.lounge.feature.home.palette
import tv.lounge.feature.home.plugins.mayReachHome
import tv.lounge.feature.home.visualsFor
import tv.lounge.feature.home.OtherHome
import tv.lounge.feature.home.RecoveryReason
import tv.lounge.feature.home.RecoveryScreen
import tv.lounge.platform.AllAppsAsk
import tv.lounge.platform.AndroidPlatform
import tv.lounge.platform.DeviceTierDetector
import tv.lounge.platform.ListenAsk
import tv.lounge.platform.LiteOfferWatch
import tv.lounge.platform.Prefs
import tv.lounge.update.UpdateManager
import java.util.TimeZone
import javax.inject.Inject

@OptIn(FlowPreview::class, ExperimentalCoroutinesApi::class)
@AndroidEntryPoint
class MainActivity : ComponentActivity() {

    /** Unset while the recovery screen stands in for the home. */
    private lateinit var core: CoreClient
    @Inject lateinit var power: tv.lounge.power.PowerSetup
    @Inject lateinit var updates: tv.lounge.update.UpdateManager
    @Inject lateinit var apps: AppsCollector
    @Inject lateinit var tvProvider: TvProviderCollector
    @Inject lateinit var media: MediaSessionsCollector
    @Inject lateinit var inputs: InputsCollector
    @Inject lateinit var platform: AndroidPlatform
    @Inject lateinit var prefs: Prefs
    private var uiSounds: UiSounds? = null
    private val spoken = tv.lounge.design.SpokenResources(this)

    /** In the chosen language; [tv.lounge.design.InLanguage] has the screen read them again when it changes. */
    override fun getResources(): android.content.res.Resources = spoken.over(super.getResources())
    private val soundsState = mutableStateOf<UiSounds?>(null)

    /** This window's content while it is on screen, for a pop-up from the home. */
    private val homeWindow: () -> android.view.ViewGroup? = { if (started && !isDestroyed) findViewById(android.R.id.content) else null }

    private val accessRequest = registerForActivityResult(ActivityResultContracts.RequestPermission()) { pushPermissions() }

    /** The languages the apps were last named in. */
    private var namedIn: android.os.LocaleList? = null

    override fun onConfigurationChanged(newConfig: android.content.res.Configuration) {
        super.onConfigurationChanged(newConfig)
        // An app is named in the TV's language when it is collected, so a new language names them again.
        if (namedIn != null && newConfig.locales != namedIn) {
            namedIn = newConfig.locales
            collectAppsNow()
        }
    }

    override fun onDestroy() {
        if (isCurrent()) {
            leaveAlerts()
            platform.inFront = { false }
            platform.onScreen = { false }
            current = null
        }
        uiSounds?.release()
        uiSounds = null
        super.onDestroy()
    }

    /** Whether this is the home in use, and not one that a newer start has taken over from. */
    private fun isCurrent() = current?.get() === this

    /**
     * Android gives the Home button's start a task of its own, so pressing Home after opening
     * Lounge from its icon makes a second home. The newer one takes over and the older one closes.
     */
    private fun takeOver() {
        val earlier = current?.get()
        current = java.lang.ref.WeakReference(this)
        if (earlier == null || earlier === this || earlier.isDestroyed) return
        android.util.Log.i("Lounge", "a newer home takes over from the one before it")
        earlier.giveWay()
    }

    /** Stops listening and frees what is drawn at once, since Android may take a while to destroy it. */
    private fun giveWay() {
        lifecycleScope.coroutineContext.cancelChildren()
        leaveAlerts()
        setContentView(android.view.View(this))
        finishAndRemoveTask()
    }

    private fun leaveAlerts() {
        (application as LoungeApplication).alerts.let { alerts ->
            alerts.homeGone()
            (application as LoungeApplication).lastMinute.homeGone()
            if (alerts.homeWindow === homeWindow) alerts.homeWindow = { null }
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        val t0 = android.os.SystemClock.uptimeMillis()
        activityStartedAt = t0
        super.onCreate(savedInstanceState)
        // The TV's own languages, whatever Lounge itself is set to speak.
        namedIn = baseContext.resources.configuration.locales
        takeOver()
        android.util.Log.i("Lounge", "startup: activity onCreate +${t0 - LoungeApplication.startedAt} ms after process start")
        window.decorView.post { android.util.Log.i("Lounge", "startup: first frame posted +${android.os.SystemClock.uptimeMillis() - t0} ms after activity start") }
        WindowCompat.setDecorFitsSystemWindows(window, false)
        window.addFlags(WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS)
        // A home screen never finishes on Back; the UI decides what Back means.
        onBackPressedDispatcher.addCallback(this) { }

        tv.lounge.feature.home.startupReference = { activityStartedAt }
        // The preferences read at process start, so the first frame is already in the chosen
        // theme and the window behind it matches.
        val app = application as LoungeApplication
        val startPrefs = app.startPrefs ?: Prefs.UiPrefs()
        val velvet = startPrefs.palette().velvet
        window.setBackgroundDrawable(android.graphics.drawable.ColorDrawable(velvet.toArgbInt()))
        // The core opens on its own thread from process start and is usually ready by now. While a
        // long migration holds it up, the velvet shows and the main thread stays free for input.
        fun show(opened: CoreClient?) = if (opened != null) showHome(opened, startPrefs) else showRecovery(app, startPrefs)
        if (app.coreSettled) {
            show(app.awaitCoreOrNull())
        } else {
            setContent { Box(Modifier.fillMaxSize().background(velvet)) }
            lifecycleScope.launch { show(withContext(Dispatchers.IO) { app.awaitCoreOrNull() }) }
        }
    }

    /** Shows the home on [opened] and starts everything that feeds it. */
    private fun showHome(opened: CoreClient, startPrefs: Prefs.UiPrefs) {
        core = opened
        val app = application as LoungeApplication
        val tier = DeviceTierDetector.detect(this)
        liteOffer = LiteOfferWatch(applicationContext, prefs, autoLite = visualsFor(tier, null).lite, LoungeApplication.startedAt) { core }
        setContent {
            val uiPrefs by prefs.all.collectAsState(initial = startPrefs)
            val reduced = uiPrefs.reducedMotion ?: systemReducedMotion()
            val visuals = visualsFor(tier, uiPrefs.liteMode, uiPrefs.liteKeeps)
            tv.lounge.design.InLanguage(uiPrefs.language) {
                LoungeTheme(
                    variant = LoungeThemeVariant.valueOf(uiPrefs.theme.name),
                    own = uiPrefs.ownColors(),
                    reducedMotion = reduced,
                    visuals = visuals,
                    textScale = uiPrefs.textSize.scale,
                ) {
                    CompositionLocalProvider(
                        LocalUiSounds provides soundsState.value,
                        tv.lounge.feature.home.LocalLargeTiles provides uiPrefs.largeTiles,
                        tv.lounge.feature.home.LocalHolidayMarks provides uiPrefs.holidayMarks,
                        tv.lounge.feature.home.settings.LocalHoldWatch provides app.holds,
                    ) {
                        HomeScreen(core = core, platform = platform, prefs = prefs, uiPrefs = uiPrefs, power = power, updates = updates, notifications = NotificationFeed)
                    }
                }
            }
        }

        android.util.Log.i("Lounge", "startup: setContent returned +${android.os.SystemClock.uptimeMillis() - activityStartedAt} ms after activity start")

        // Sound decoding and re-indexing wait for the persisted snapshot to draw; the collectors
        // then start one at a time. A first run with nothing persisted starts them at once.
        afterFirstFrames(1) {
            uiSounds = UiSounds(this).also { soundsState.value = it }
        }
        // Started by a remote button, the home does the button's job once it is there to.
        doButtonJob(intent)
        val fresh = core.snapshots.value.rows.isEmpty()
        afterFirstFrames(2) {
            homeDrawn = true
            pushPermissions()
            lifecycleScope.launch(Dispatchers.IO) { guarded("inputs") { core.ingestInputs(inputs.snapshot()) } }
            if (fresh) {
                collectAppsNow()
                installBundledPlugins()
            } else {
                lifecycleScope.launch {
                    delay(1_000)
                    collectAppsNow()
                    delay(2_500)
                    installBundledPlugins()
                }
            }
        }
        lifecycleScope.launch(Dispatchers.IO) {
            repeatOnLifecycle(Lifecycle.State.STARTED) {
                // HDMI-CEC devices that flap report a burst of changes; one scan answers them all.
                inputs.changes().debounce(500).collect { guarded("inputs") { core.ingestInputs(inputs.snapshot()) } }
            }
        }
        lifecycleScope.launch {
            apps.packageChanges().collectLatest { collectAppsNow() }
        }
        // Phone apps come and go as soon as the setting changes, on the TV or from a restored backup.
        lifecycleScope.launch {
            prefs.showMobileApps.distinctUntilChanged().drop(1).collect { collectAppsNow() }
        }
        // Collections run one at a time, and requests made while one runs fold into a single rerun.
        lifecycleScope.launch(Dispatchers.IO) {
            for (request in appCollects) {
                guarded("apps") {
                    val includeMobile = prefs.showMobileApps.first()
                    core.ingestApps(apps.snapshot(includeMobileApps = includeMobile))
                    val usage = apps.usage()
                    if (usage.isNotEmpty()) core.reportUsage(usage)
                }
            }
        }
        lifecycleScope.launch(Dispatchers.IO) {
            val enabledChannels = core.snapshots.map {
                runCatching { core.availableChannels().filter { it.enabled }.map { it.id }.toSet() }
                    .onFailure { android.util.Log.w("Lounge", "collecting TV channels failed", it) }
                    .getOrNull()
            }.filterNotNull().distinctUntilChanged()
            val requests = combine(tvCollects.receiveAsFlow(), enabledChannels) { _, enabled -> enabled }
            tvProvider.snapshots(requests).collect { records -> guarded("TV listings") { core.ingestPrograms(records) } }
        }
        // The phone's d-pad, Back and Menu need Lounge in front or Power Setup, and the platform
        // refuses them with the reason when neither is there.
        platform.inFront = { lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED) }
        platform.onScreen = { started }
        // Without leave to draw over other apps, a pop-up from the home shows in this window while it is on screen.
        (application as LoungeApplication).alerts.homeWindow = homeWindow
        lifecycleScope.launch {
            platform.commands.collect { cmd ->
                when (cmd) {
                    is UiCommand.RequestPermission -> requestAccess(cmd.name)
                    // Phone keys reach Lounge's own window while it is in front. One that arrives as
                    // Lounge is left goes to the app in front, as the platform sends the rest.
                    is UiCommand.Key -> if (lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)) {
                        val now = android.os.SystemClock.uptimeMillis()
                        dispatchKeyEvent(android.view.KeyEvent(now, now, android.view.KeyEvent.ACTION_DOWN, cmd.keyCode, 0))
                        dispatchKeyEvent(android.view.KeyEvent(now, now, android.view.KeyEvent.ACTION_UP, cmd.keyCode, 0))
                    } else {
                        platform.pressForOtherApps(cmd.keyCode)
                    }
                    UiCommand.InstallUpdate -> updates.interact(this@MainActivity, lifecycleScope)
                    else -> Unit
                }
            }
        }
        lifecycleScope.launch {
            updates.confirmRequests.collect { intent -> runCatching { startActivity(intent) } }
        }
        lifecycleScope.launch { app.phone.open(core) }
        lifecycleScope.launch {
            var before: Permissions? = null
            permissions.filterNotNull().collect { now ->
                core.setPermissions(now)
                // An access granted while Lounge runs fills its part of the home at once.
                // TV listings refresh when the permission-driven observer subscribes below.
                if (before?.usage == false && now.usage) collectAppsNow()
                before = now
            }
        }
        lifecycleScope.launch {
            power.accessGranted.collect { pushPermissions() }
        }
        // Each watcher registers only while its access is granted, so it starts again when that access changes.
        lifecycleScope.launch {
            repeatOnLifecycle(Lifecycle.State.STARTED) {
                // Players report position and buffering constantly; the home takes the latest twice a second at most.
                permissions.filterNotNull().map { it.notifications }.distinctUntilChanged()
                    .flatMapLatest { media.sessions() }
                    .settle(500).collect { guarded("now playing") { core.ingestSessions(it) } }
            }
        }
        // The TV provider is watched in front or not, which only notes what changed. The listings
        // are read once the home is on screen, and then only if something changed or they are old.
        lifecycleScope.launch {
            permissions.filterNotNull().map { it.tvListings }.distinctUntilChanged()
                .flatMapLatest { tvProvider.changes() }
                .collect { tvChanges.value += 1 }
        }
        lifecycleScope.launch {
            repeatOnLifecycle(Lifecycle.State.STARTED) {
                tvChanges.debounce(1500).collect { change ->
                    val now = android.os.SystemClock.elapsedRealtime()
                    if (change != tvChangeRead || now - tvReadAt > TV_LISTINGS_KEPT_MS) {
                        tvChangeRead = change
                        tvReadAt = now
                        collectTvNow()
                    }
                }
            }
        }
        // Setting Lite mode either way answers its offer, so the notice is taken down at once.
        lifecycleScope.launch { prefs.liteMode.distinctUntilChanged().collect { liteOffer?.check() } }
        // A core that arrived after Lounge came to the front missed its resume.
        if (lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)) resumeHome()
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus) power.noteWindowFocused()
    }

    /**
     * Home pressed while Lounge is in front, or on the way back to it: close what is open and show
     * the Stage. A remote button given one of Lounge's screens arrives here too.
     */
    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        when (intent.action) {
            Intent.ACTION_MAIN -> if (!intent.getBooleanExtra(UpdateManager.EXTRA_AFTER_UPDATE, false)) platform.goHome()
            else -> doButtonJob(intent)
        }
    }

    /** Hands the home the job a remote button sent [intent] for, if the button did ask. */
    private fun doButtonJob(intent: Intent?) {
        val now = android.os.SystemClock.elapsedRealtime()
        when (intent?.action) {
            ACTION_LISTEN -> if (ListenAsk.take(now)) platform.fromButton(UiCommand.Listen)
            ACTION_ALL_APPS -> if (AllAppsAsk.take(now)) platform.fromButton(UiCommand.AllAppsFromButton)
        }
    }

    private fun afterFirstFrames(frames: Int, block: () -> Unit) {
        val choreographer = android.view.Choreographer.getInstance()
        var left = frames
        lateinit var callback: android.view.Choreographer.FrameCallback
        callback = android.view.Choreographer.FrameCallback {
            if (isDestroyed) return@FrameCallback
            left--
            if (left <= 0) block() else choreographer.postFrameCallback(callback)
        }
        choreographer.postFrameCallback(callback)
    }

    /** Settings and the setup steps say where they are going before they ask; this only opens it. */
    private fun requestAccess(name: String) {
        when (name) {
            "tv_listings" -> accessRequest.launch("android.permission.READ_TV_LISTINGS")
            "home_network" -> accessRequest.launch(tv.lounge.power.ACCESS_LOCAL_NETWORK)
            "notifications" -> openSettings(android.provider.Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS)
            "usage" -> openSettings(android.provider.Settings.ACTION_USAGE_ACCESS_SETTINGS)
        }
    }

    /** Opens a system screen, or Lounge's own page in the TV's settings when there is no such screen. False when neither opens. */
    private fun openSettings(action: String): Boolean {
        val intent = android.content.Intent(action).addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK)
        val details = Intent(android.provider.Settings.ACTION_APPLICATION_DETAILS_SETTINGS, android.net.Uri.fromParts("package", packageName, null)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        val opened = intent.resolveActivity(packageManager) != null && runCatching { startActivity(intent) }.isSuccess
        if (opened) return true
        android.util.Log.w("Lounge", "no screen for $action")
        return action != android.provider.Settings.ACTION_SETTINGS && runCatching { startActivity(details) }.isSuccess
    }

    /** What the recovery screen shows for [reason], in the words of a report, which is read by whoever mends Lounge. */
    private fun reportWords(reason: RecoveryReason): String = when (reason) {
        RecoveryReason.Crashed -> "closed by itself at its last starts"
        RecoveryReason.Storage -> "its saved layout and settings did not open"
        RecoveryReason.StorageFull -> "the storage is full"
        RecoveryReason.Other -> "the core did not load"
    }

    /** Stands in for the home when the core will not open: try again, start fresh, or leave for another home. */
    private fun showRecovery(app: LoungeApplication, startPrefs: Prefs.UiPrefs) {
        val problem = mutableStateOf(app.coreError)
        val otherHomes = otherHomes()
        // An install started from this screen may need Android's own dialog.
        lifecycleScope.launch {
            updates.confirmRequests.collect { intent -> runCatching { startActivity(intent) } }
        }
        setContent {
            tv.lounge.design.InLanguage(startPrefs.language) {
                LoungeTheme(
                    variant = LoungeThemeVariant.valueOf(startPrefs.theme.name),
                    own = startPrefs.ownColors(),
                    reducedMotion = startPrefs.reducedMotion ?: systemReducedMotion(),
                    visuals = LoungeVisuals.Lite,
                ) {
                    val error = problem.value
                    val reason = when {
                        filesDir.usableSpace < LOW_STORAGE_BYTES || error is CoreException.DiskFull -> RecoveryReason.StorageFull
                        error == null && app.heldBack -> RecoveryReason.Crashed
                        error is CoreException.Storage -> RecoveryReason.Storage
                        else -> RecoveryReason.Other
                    }
                    RecoveryScreen(
                        reason = reason,
                        report = androidx.compose.runtime.remember(error, reason) {
                            suspend {
                                withContext(Dispatchers.IO) {
                                    runCatching {
                                        val lines = tv.lounge.platform.StartReport.lines(applicationContext, reportWords(reason), error)
                                        tv.lounge.platform.StartReport.link(updates.repo, "Lounge ${updates.currentVersion} couldn't start", lines)
                                    }.getOrNull()
                                }
                            }
                        },
                        otherHomes = otherHomes,
                        updates = updates,
                        onTryAgain = { fresh ->
                            val failed = withContext(Dispatchers.IO) { app.reopenCore(fresh) }
                            if (failed == null) recreate() else problem.value = failed
                        },
                        onOpenSettings = { openSettings(android.provider.Settings.ACTION_SETTINGS) },
                        onOtherHome = ::openOtherHome,
                    )
                }
            }
        }
    }

    /**
     * Home screens other than this one that are switched on, or whose whole app is switched off,
     * leaving out the system's stand-in homes.
     */
    private fun otherHomes(): List<OtherHome> {
        val intent = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_HOME)
        val query = { flags: Int -> runCatching { packageManager.queryIntentActivities(intent, flags) }.getOrDefault(emptyList()) }
        val enabled = query(0).map { it.activityInfo.packageName }.toSet()
        return query(PackageManager.MATCH_DISABLED_COMPONENTS)
            .filter { it.priority >= 0 && it.activityInfo.packageName != packageName }
            .filter { it.activityInfo.packageName in enabled || !it.activityInfo.applicationInfo.enabled }
            .distinctBy { it.activityInfo.packageName }
            .map { OtherHome(it.activityInfo.packageName, it.loadLabel(packageManager).toString(), it.activityInfo.packageName in enabled) }
    }

    private fun openOtherHome(home: OtherHome): Boolean {
        val intent = if (home.enabled) {
            Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_HOME).setPackage(home.packageName)
        } else {
            // Android's page for the app has the button that turns it back on.
            Intent(android.provider.Settings.ACTION_APPLICATION_DETAILS_SETTINGS, android.net.Uri.fromParts("package", home.packageName, null))
        }
        return runCatching { startActivity(intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
            .onFailure { android.util.Log.w("Lounge", "could not open ${home.packageName}", it) }
            .isSuccess
    }

    /** The first-party plugins ship in the APK; (re)install them once per APK build, and after settings were lost. */
    private fun installBundledPlugins() {
        lifecycleScope.launch(Dispatchers.IO) {
            val stamp = runCatching { packageManager.getPackageInfo(packageName, 0).lastUpdateTime }.getOrDefault(0L)
            if (prefs.bundledPluginsStamp.first() == stamp && core.plugins().isNotEmpty() && !core.settingsLost()) return@launch
            // Before the update changes anything.
            core.keepBackup()
            val began = android.os.SystemClock.uptimeMillis()
            val names = runCatching { assets.list("plugins")?.toList().orEmpty() }.getOrDefault(emptyList())
            val dir = java.io.File(cacheDir, "bundled-plugins").apply { mkdirs() }
            var ok = true
            for (name in names.filter { it.endsWith(".lgp") }) {
                val out = java.io.File(dir, name)
                val copied = runCatching { assets.open("plugins/$name").use { input -> out.outputStream().use { input.copyTo(it) } } }
                    .onFailure { ok = false; android.util.Log.w("Lounge", "copy $name", it) }
                    .isSuccess
                if (!copied) continue
                core.installPlugin(out.absolutePath, builtIn = true)
                    .onFailure { ok = false; android.util.Log.w("Lounge", "install $name: ${it.message}") }
            }
            android.util.Log.i("Lounge", "bundled plugins: ${names.size} handed to the core in ${android.os.SystemClock.uptimeMillis() - began} ms")
            core.bundledPluginsReady()
            if (ok) prefs.setBundledPluginsStamp(stamp)
        }
    }

    /** Lounge's optional accesses as last read, null until the first read. The core and the watchers follow it. */
    private val permissions = MutableStateFlow<Permissions?>(null)

    private fun pushPermissions() {
        permissions.value = Permissions(tvListings = tvProvider.hasPermission(), notifications = media.isEnabled(), usage = apps.hasUsageAccess())
        val open = tv.lounge.power.homeNetworkOpen(this)
        if (open && homeNetworkWasOpen == false) refreshHomePlugins()
        homeNetworkWasOpen = open
    }

    private var homeNetworkWasOpen: Boolean? = null

    /** What the plugins could not reach while the home network was shut to Lounge is fetched now. */
    private fun refreshHomePlugins() {
        lifecycleScope.launch(Dispatchers.IO) {
            core.plugins().filter { it.enabled && it.mayReachHome() }.forEach { core.refreshPlugin(it.id) }
        }
    }

    private val tvCollects = Channel<Unit>(Channel.CONFLATED)
    /** Counts the changes the TV provider has reported, and which count the listings were last read at, and when. */
    private val tvChanges = MutableStateFlow(0L)
    private var tvChangeRead = -1L
    private var tvReadAt = 0L
    private val appCollects = Channel<Unit>(Channel.CONFLATED)

    /** Whether the window is on the screen. The core's threads read it. */
    @Volatile private var started = false
    /** Whether the home itself has been on screen, not only the wait for the core or the recovery screen. */
    private var homeDrawn = false

    private fun collectTvNow() {
        if (!tvProvider.hasPermission()) return
        tvCollects.trySend(Unit)
    }

    private var resumedBefore = false
    private var holdsCheck: kotlinx.coroutines.Job? = null
    private var liteOffer: LiteOfferWatch? = null

    companion object {
        /** The home in use. Read and set on the main thread. */
        private var current: java.lang.ref.WeakReference<MainActivity>? = null
        /** Whether the home is what the person has in front of them. */
        val homeInFront: Boolean get() = current?.get()?.let { it.homeDrawn && it.lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED) } == true
        /** When the current activity instance started; the home screen logs its first composition against it. */
        @Volatile var activityStartedAt: Long = 0L
        /** Sent by a remote button given to Ask AI: come to the front and listen. */
        const val ACTION_LISTEN = "tv.lounge.action.LISTEN"
        /** Sent by a remote button given to All apps: come to the front and show them. */
        const val ACTION_ALL_APPS = "tv.lounge.action.ALL_APPS"
        /** With less free space than this, the recovery screen says the storage is full. */
        private const val LOW_STORAGE_BYTES = 32L * 1024 * 1024
        /** Listings older than this are read again when the home comes back, changed or not. */
        private const val TV_LISTINGS_KEPT_MS = 15 * 60_000L
    }

    override fun dispatchKeyEvent(event: android.view.KeyEvent): Boolean {
        if (event.action == android.view.KeyEvent.ACTION_DOWN) {
            (application as? LoungeApplication)?.someoneAtTheTv()
            liteOffer?.keyPressed()
        }
        // In the sleep timer's last minute any key asks for more time and does nothing else.
        if ((application as? LoungeApplication)?.lastMinute?.onKey(event) == true) return true
        return super.dispatchKeyEvent(event)
    }

    override fun onResume() {
        super.onResume()
        // Neither the recovery screen nor the wait for the core counts as the home being in front,
        // so a quiet update can still install. An install the recovery screen sent off to
        // Android's list of apps allowed to install carries on from here.
        if (::core.isInitialized) resumeHome() else updates.backFromAndroid()
    }

    override fun onPause() {
        super.onPause()
        liteOffer?.away()
    }

    private fun resumeHome() {
        (application as LoungeApplication).lastMinute.again()
        liteOffer?.front(window)
        core.setScreenState(true)
        updates.noteForeground(true)
        core.setUtcOffsetMinutes(TimeZone.getDefault().getOffset(System.currentTimeMillis()) / 60_000)
        if (resumedBefore) {
            pushPermissions()
            // Back from another app, which may have been the TV's own settings, what Lounge holds is checked again.
            holdsCheck?.cancel()
            holdsCheck = lifecycleScope.launch { (application as LoungeApplication).holds.checkWhenSettled() }
        }
        resumedBefore = true
        lifecycleScope.launch(Dispatchers.IO) {
            guarded("app usage") {
                val usage = apps.usage()
                if (usage.isNotEmpty()) core.reportUsage(usage)
            }
        }
    }

    override fun onStart() {
        super.onStart()
        started = true
        updates.noteOnScreen(true)
        (application as LoungeApplication).pictureRelease.home(true)
        (application as LoungeApplication).homeLeft.back()
    }

    override fun onStop() {
        super.onStop()
        started = false
        // A home that gave way stops after the newer one is on the screen, and has nothing to report.
        if (!isCurrent()) return
        updates.noteOnScreen(false)
        (application as LoungeApplication).pictureRelease.home(false)
        if (homeDrawn) (application as LoungeApplication).homeLeft.left()
        if (!::core.isInitialized) return
        core.setScreenState(false)
        updates.noteForeground(false)
    }

    private fun collectAppsNow() {
        appCollects.trySend(Unit)
    }

    /**
     * One pass of a collector, kept from ending its loop: a storage error, a binder that died or
     * a banner too large to draw on an armv7 TV costs that pass, not the home screen.
     */
    private suspend fun guarded(what: String, block: suspend () -> Unit) {
        try {
            block()
        } catch (e: kotlinx.coroutines.CancellationException) {
            throw e
        } catch (t: Throwable) {
            android.util.Log.w("Lounge", "collecting $what failed", t)
        }
    }
}

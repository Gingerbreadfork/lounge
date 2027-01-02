package tv.lounge.launcher

import android.app.Application
import coil3.ImageLoader
import coil3.SingletonImageLoader
import coil3.memory.MemoryCache
import coil3.request.ImageResult
import coil3.request.allowHardware
import coil3.request.transitionFactory
import coil3.svg.SvgDecoder
import coil3.transition.CrossfadeTransition
import coil3.transition.Transition
import coil3.transition.TransitionTarget
import dagger.hilt.android.HiltAndroidApp
import tv.lounge.collector.media.settle
import tv.lounge.core.Core
import tv.lounge.core.CoreClient
import tv.lounge.core.CoreConfig
import tv.lounge.core.DeviceTier
import tv.lounge.core.setStorageAside
import tv.lounge.design.GlowMasks
import tv.lounge.design.LoungeFonts
import tv.lounge.design.LoungeVisuals
import tv.lounge.design.SpillMask
import tv.lounge.design.colors
import kotlinx.coroutines.flow.debounce
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.dropWhile
import kotlinx.coroutines.flow.emitAll
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import tv.lounge.platform.AndroidPlatform
import tv.lounge.platform.DeviceTierDetector
import tv.lounge.platform.PanelSize
import tv.lounge.platform.Prefs
import tv.lounge.platform.StartGuard
import tv.lounge.feature.home.notifications.tellsLastMinute
import tv.lounge.feature.home.palette
import tv.lounge.feature.home.settings.soundChoice
import tv.lounge.feature.home.visualsFor

@HiltAndroidApp
@OptIn(kotlinx.coroutines.FlowPreview::class)
class LoungeApplication : Application(), SingletonImageLoader.Factory, tv.lounge.power.PowerSetupOwner {

    lateinit var platform: AndroidPlatform
        private set
    private val coreReady = java.util.concurrent.CountDownLatch(1)
    override val power: tv.lounge.power.PowerSetup by lazy { tv.lounge.power.PowerSetup(this) }

    /** The colours of the theme chosen now, for what is drawn outside the screens. */
    private fun themeColors(): tv.lounge.design.LoungeColors = theme ?: startPrefs?.palette() ?: tv.lounge.design.LoungeColors.Dusk

    /** Pop-ups from the home, in the theme chosen now. */
    val alerts: tv.lounge.feature.home.notifications.AlertPopups by lazy {
        tv.lounge.feature.home.notifications.AlertPopups(this, sounds = { sounds }, colors = ::themeColors)
    }
    /** What a paired phone needs of the TV, from the start of the process. */
    internal val phone: PhoneLink by lazy { PhoneLink(this, platform, prefs, power) { lastMinute } }
    /** The card that says the sleep timer is about to turn the TV off. */
    val lastMinute: tv.lounge.feature.home.notifications.LastMinuteCard by lazy {
        tv.lounge.feature.home.notifications.LastMinuteCard(this, alerts, ::themeColors) { power.sleepTimer.set(MORE_MINUTES) }
    }
    /** The colours of the theme as last saved, once the preferences have been read. */
    @Volatile private var theme: tv.lounge.design.LoungeColors? = null
    /** The sounds as last saved, which a pop-up's chime obeys, or null until the preferences have been read. */
    @Volatile private var sounds: tv.lounge.design.SoundChoice? = null
    val tier: DeviceTier by lazy { DeviceTierDetector.detect(this) }
    /** The visuals as the preferences last chose them, null until they are read. What the pictures do follows them. */
    @Volatile private var visuals: LoungeVisuals? = null
    private val appScope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.SupervisorJob() + kotlinx.coroutines.Dispatchers.Default)
    /** This build as Android installed it, or null if it would not say. */
    private val installed by lazy { runCatching { packageManager.getPackageInfo(packageName, 0) }.getOrNull() }
    val updates: tv.lounge.update.UpdateManager by lazy {
        tv.lounge.update.UpdateManager(this, power, installed?.versionName ?: "0.0.0") {
            tv.lounge.update.TvNow(playing = playing, screensaver = saver.tvsUp && !AmbientDreamService.isShown, working = core != null)
        }
    }
    /** Whether an app's media session says it is playing, as last heard. */
    @Volatile private var playing = false
    private val startGuard by lazy {
        StartGuard(
            file = StartGuard.file(this),
            build = installed?.lastUpdateTime ?: 0L,
            boot = android.provider.Settings.Global.getLong(contentResolver, android.provider.Settings.Global.BOOT_COUNT, 0L),
            // Android says how a process ended from version 11.
            crashedSince = if (saysHowEnded) { since -> tv.lounge.platform.LastExit.crashedSince(this, since) } else null,
        )
    }
    private val saysHowEnded = android.os.Build.VERSION.SDK_INT >= 30
    /** Told when the home is left and is back, for the guard to tell a crash from Android wanting the memory. */
    val homeLeft by lazy { tv.lounge.platform.HomeLeft(appScope, startGuard) }
    /** The core once it has opened, at the start or on a later try. */
    private val opening = kotlinx.coroutines.CompletableDeferred<CoreClient>()
    /** Whether the core was left closed at this start, because the starts before it all ended early. */
    @Volatile var heldBack = false
        private set
    @Volatile private var core: CoreClient? = null
    /** Why the core did not open, while it has not. */
    @Volatile var coreError: Throwable? = null
        private set
    private val workingNow = kotlinx.coroutines.flow.MutableStateFlow(true)

    /** Whether Lounge started as it should: not held back after crashing at every start, and with its core open or still opening. */
    val working: kotlinx.coroutines.flow.StateFlow<Boolean> = workingNow

    private fun noteWorking() {
        workingNow.value = !heldBack && coreError == null
    }
    val prefs: Prefs by lazy { Prefs(this) }
    /** The media sessions, for the home, the screensaver and the watch that runs behind every app. */
    val media: tv.lounge.collector.media.MediaSessionsCollector by lazy { tv.lounge.collector.media.MediaSessionsCollector(this) }
    /** Whether what Lounge was set up to hold on this TV still holds. */
    val holds: tv.lounge.feature.home.settings.HoldWatch by lazy { tv.lounge.feature.home.settings.HoldWatch(this, prefs, power, working = { working.value }) { core } }
    /** The preferences as they were at process start, once read; the first frame is drawn in that theme. */
    @Volatile var startPrefs: Prefs.UiPrefs? = null
        private set
    /** The preferences as they are now, or null until they have been read. */
    @Volatile var nowPrefs: Prefs.UiPrefs? = null
        private set
    private val spoken = tv.lounge.design.SpokenResources(this)
    /**
     * Whether someone is at the TV: awake, off the screensaver, and seen since the start by the
     * screen coming on, the screensaver ending, a key, something playing or the system saying so.
     */
    private val watching = kotlinx.coroutines.flow.MutableStateFlow(false)
    /** The screensaver, from its broadcasts since the start and from Lounge's own. */
    val saver by lazy {
        tv.lounge.platform.ScreensaverWatch { showing ->
            tellDevice(getSystemService(android.os.PowerManager::class.java).isInteractive)
            updates.noteScreensaver(showing)
        }
    }
    /** Whether the TV is awake and whether its screensaver is up, in the order the core is told of them. */
    private val deviceReports = kotlinx.coroutines.channels.Channel<Pair<Boolean, Boolean>>(kotlinx.coroutines.channels.Channel.UNLIMITED)

    /** In the chosen language, so text read through the application follows the choice too. */
    override fun getResources(): android.content.res.Resources = spoken.over(super.getResources())

    override fun onCreate() {
        startedAt = android.os.SystemClock.uptimeMillis()
        // Counted first, so a start that ends anywhere after this line is one the guard knows of.
        val mayOpen = startGuard.begin()
        noteCrashes()
        super.onCreate()
        platform = AndroidPlatform(this)
        platform.showAlert = { alert -> alerts.show(alert) }
        // Open the core and warm the fonts on their own threads now, so the first composition finds
        // both ready. A build whose last starts all ended early is left closed, and the recovery
        // screen and the updater run without it.
        if (mayOpen) {
            Thread({
                try {
                    core = opened().also { opening.complete(it) }
                    // A key may have reached Lounge before the core was there to be told.
                    if (watching.value) runCatching { core?.someoneWatching() }
                } catch (t: Throwable) {
                    android.util.Log.e("Lounge", "core failed to open", t)
                    coreError = t
                    noteWorking()
                } finally {
                    coreReady.countDown()
                }
            }, "lounge-open").start()
            settleSoon()
        } else {
            android.util.Log.w("Lounge", "startup: the last starts ended early, so the core is left closed")
            heldBack = true
            noteWorking()
            coreReady.countDown()
        }
        // Neither thread is needed to start, so a failure in one is logged rather than ending the process.
        Thread({
            // A sleep timer set before the process ended carries on.
            runCatching { power.sleepTimer.restore() }
            startPrefs = runCatching { kotlinx.coroutines.runBlocking { prefs.firstFrame.first() } }
                .onFailure { android.util.Log.w("Lounge", "startup: preferences unreadable", it) }
                .getOrNull()
                ?.also { tv.lounge.design.Language.choose(it.language) }
            val start = startPrefs
            looks(visualsFor(tier, start?.liteMode, start?.liteKeeps.orEmpty()))
        }, "lounge-prefs").start()
        Thread({
            runCatching {
                val t0 = android.os.SystemClock.uptimeMillis()
                LoungeFonts.warmUp(this)
                SpillMask.warmUp()
                GlowMasks.warmUp(resources.displayMetrics.widthPixels / 1920f)
                android.util.Log.i("Lounge", "startup: fonts and masks warm in ${android.os.SystemClock.uptimeMillis() - t0} ms")
            }.onFailure { android.util.Log.w("Lounge", "startup: warm-up failed", it) }
        }, "lounge-warmup").start()
        // Power Setup's state is unknown until checked, and updates and the phone's remote both use it.
        appScope.launch { runCatching { power.refresh() } }
        // A paired phone is answered whichever app is in front, and when no home screen has been drawn.
        phone.start(appScope)
        appScope.launch { phone.serve(opening.await()) }
        // A daylight-saving change sends no broadcast, so the offset is looked at again now and then.
        appScope.launch {
            var sent = utcOffsetMinutes()
            var sentNext = nextUtcOffset()
            while (true) {
                kotlinx.coroutines.delay(5 * 60_000L)
                val now = utcOffsetMinutes()
                val next = nextUtcOffset()
                val c = core
                if (c != null && now != sent) {
                    runCatching { c.setUtcOffsetMinutes(now) }
                    sent = now
                }
                if (c != null && next != sentNext) {
                    runCatching { c.setNextUtcOffset(next.first, next.second) }
                    sentNext = next
                }
            }
        }
        // The core keeps what the Stage shows out of Continue watching, so it is told when the home has no Stage.
        appScope.launch {
            val opened = opening.await()
            prefs.all.map { it.showStage }.distinctUntilChanged().collect { shown ->
                kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { runCatching { opened.command(tv.lounge.core.LayoutCommand.SetStageShown(shown)) } }
            }
        }
        // The core draws the TV controls tile and the Stage's card, so it is told when they are turned off.
        appScope.launch {
            val opened = opening.await()
            prefs.all.map { it.showTvControls }.distinctUntilChanged().collect { shown ->
                kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { runCatching { opened.command(tv.lounge.core.LayoutCommand.SetTvControlsShown(shown)) } }
            }
        }
        // Kids mode holds other apps closed whichever app is on the screen.
        appScope.launch {
            val opened = opening.await()
            tv.lounge.feature.home.kids.KidsLock(this@LoungeApplication, power, prefs).follow(opened.snapshots, watching) { opened.kidsStatus().apps }
        }
        // A few minutes before Kids mode's time ends the child is told, whichever app is on the screen.
        appScope.launch {
            val opened = opening.await()
            tv.lounge.feature.home.kids.warnKids(this@LoungeApplication, alerts, opened.snapshots)
        }
        // In the sleep timer's last minute a card says so, over whichever app is on the screen.
        appScope.launch {
            val kids = kotlinx.coroutines.flow.flow {
                emit(false)
                emitAll(opening.await().snapshots.map { it.kids })
            }
            kotlinx.coroutines.flow.combine(power.sleepTimer.lastMinute, saver.showing, kids, alerts.showing, ::tellsLastMinute)
                .distinctUntilChanged()
                .dropWhile { !it }
                .collect { told -> kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.Main) { lastMinute.want(told) } }
        }
        // What Lounge holds is checked once the start has settled, never on the way to the first
        // frame, and again whenever Button presses starts or stops or Power Setup changes something.
        appScope.launch {
            prefs.moveThisTvState()
            holds.finishCutRestart()
            val opened = opening.await()
            launch { holds.followPowerSetup() }
            launch { holds.followNotice(opened.snapshots) }
            holds.checkWhenSettled()
            kotlinx.coroutines.flow.combine(tv.lounge.platform.RemoteButtonKeys.on, power.applied) { on, applied -> on to applied }
                .drop(1)
                .debounce(HOLDS_AGAIN_MS)
                .collect { holds.check() }
        }
        // A TV often wakes before its network does, and what failed for want of one is tried again when it comes.
        appScope.launch {
            val opened = opening.await()
            val networks = getSystemService(android.net.ConnectivityManager::class.java) ?: return@launch
            runCatching { networks.registerDefaultNetworkCallback(NetworkBack(appScope) { runCatching { opened.networkBack() } }) }
        }
        // The core is told when the TV wakes, sleeps or shows its screensaver, for the home to be told in turn.
        appScope.launch {
            val opened = opening.await()
            val power = getSystemService(android.os.PowerManager::class.java)
            // Told in order on a thread of their own, since the core may write down Kids mode's time.
            deviceReports.trySend(power.isInteractive to saver.showing.value)
            launch(kotlinx.coroutines.Dispatchers.IO) { for ((awake, showing) in deviceReports) runCatching { opened.setDeviceState(awake, showing) } }
            val changes = android.content.IntentFilter().apply {
                addAction(android.content.Intent.ACTION_SCREEN_ON)
                addAction(android.content.Intent.ACTION_SCREEN_OFF)
                addAction(android.content.Intent.ACTION_DREAMING_STARTED)
                addAction(android.content.Intent.ACTION_DREAMING_STOPPED)
            }
            val receiver = object : android.content.BroadcastReceiver() {
                override fun onReceive(context: android.content.Context, intent: android.content.Intent) {
                    when (intent.action) {
                        android.content.Intent.ACTION_DREAMING_STARTED -> saver.tvs(true)
                        android.content.Intent.ACTION_DREAMING_STOPPED -> saver.tvs(false)
                        android.content.Intent.ACTION_SCREEN_OFF -> {
                            saver.screenOff()
                            tellDevice(awake = false)
                            updates.noteScreenOff()
                        }
                        android.content.Intent.ACTION_SCREEN_ON -> {
                            tellDevice(power.isInteractive)
                            updates.noteScreenOn()
                            // An update may have run while the TV slept, so what Lounge holds is checked once it has woken.
                            appScope.launch { holds.checkWhenSettled() }
                        }
                    }
                }
            }
            androidx.core.content.ContextCompat.registerReceiver(this@LoungeApplication, receiver, changes, androidx.core.content.ContextCompat.RECEIVER_NOT_EXPORTED)
        }
        // After a start with Kids mode keeping time, Power Setup is asked once whether the TV is
        // awake, which is a sign of someone watching when Lounge was started again behind an app.
        appScope.launch {
            val opened = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { awaitCoreOrNull() } ?: return@launch
            val kids = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { opened.kidsStatus() }
            if (!kids.on || kids.dailyMinutes == null) return@launch
            kotlinx.coroutines.withTimeoutOrNull(2 * 60_000L) { power.status.first { it is tv.lounge.power.PowerStatus.Ready } } ?: return@launch
            if (!saver.showing.value && kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { tv.lounge.feature.home.kids.kidsAwake(power) } == true) someoneAtTheTv()
        }
        // What is playing is followed whichever app is in front, since a film plays in its own app.
        appScope.launch {
            val opened = opening.await()
            // The phone's play and pause for one app work with no home screen drawn.
            platform.mediaSender = media::send
            var following: kotlinx.coroutines.Job? = null
            var allowed = false
            // Notification access can be given or taken at any time, and the watch starts over with it.
            while (true) {
                val now = media.isEnabled()
                if (now != allowed || following == null) {
                    following?.cancel()
                    following = launch {
                        // Players report their state often; the core needs only where it settles.
                        media.sessions(withArt = false).settle(500).collect { sessions ->
                            opened.tellSessions(sessions)
                            playing = sessions.any { it.status == tv.lounge.core.PlaybackStatus.PLAYING }
                            // Something playing is a sign of someone watching, unless it plays under the screensaver.
                            if (playing && !saver.showing.value) someoneAtTheTv()
                        }
                    }
                    allowed = now
                }
                kotlinx.coroutines.delay(30_000)
            }
        }
        // Text and pop-ups drawn outside the screen follow a change of language or theme as well.
        appScope.launch {
            prefs.all.collect {
                nowPrefs = it
                tv.lounge.design.Language.choose(it.language)
                launch { runCatching { tv.lounge.feature.home.apps.warmNameOrder(resources) } }
                theme = it.palette()
                sounds = it.soundChoice()
                looks(visualsFor(tier, it.liteMode, it.liteKeeps))
            }
        }
        // A held start looks for a release on the updater's first pass: a newer build is the likeliest way out.
        updates.start(appScope, lookNow = heldBack)
        android.util.Log.i("Lounge", "startup: application onCreate took ${android.os.SystemClock.uptimeMillis() - startedAt} ms")
    }

    /** The key service was turned off on purpose, in Android's settings or in Lounge, so its being off is no news. */
    fun buttonsTurnedOff() {
        appScope.launch { prefs.setRemoteButtonsExpected(false) }
    }

    /**
     * Something shows a person at the TV: a key reaching Lounge, something playing off the
     * screensaver, or the system saying the TV is awake. Kids mode's count and its closing of apps
     * at a rest wait for this, or for the screen or the screensaver, after a start.
     */
    fun someoneAtTheTv() {
        if (watching.value || !getSystemService(android.os.PowerManager::class.java).isInteractive) return
        watching.value = true
        core?.let { runCatching { it.someoneWatching() } }
    }

    /** Notes whether someone may be watching and has the core told what the TV is doing. */
    private fun tellDevice(awake: Boolean) {
        val showing = saver.showing.value
        watching.value = awake && !showing
        deviceReports.trySend(awake to showing)
    }

    /** The core if it has opened, without waiting for it. */
    val coreOrNull: CoreClient? get() = core

    /** Whether the core has opened, or failed to, so [awaitCoreOrNull] returns at once. */
    val coreSettled: Boolean get() = coreReady.count == 0L

    /** The core, opened at process start, or null if it failed to open; blocks only if the caller got here first. */
    fun awaitCoreOrNull(): CoreClient? {
        val t0 = android.os.SystemClock.uptimeMillis()
        coreReady.await()
        val waited = android.os.SystemClock.uptimeMillis() - t0
        if (waited > 1) android.util.Log.i("Lounge", "startup: waited ${waited} ms for the core")
        return core
    }

    /**
     * Opens the core again after it failed to, first setting its database aside when [fresh].
     * Returns the error if it still fails. Blocks, so call it off the main thread.
     */
    @Synchronized
    fun reopenCore(fresh: Boolean): Throwable? {
        if (core != null) return null
        return try {
            // With no file to move, opening again is still worth trying.
            if (fresh) runCatching { setStorageAside(filesDir.absolutePath) }.onFailure { android.util.Log.w("Lounge", "set the database aside", it) }
            core = opened().also { opening.complete(it) }
            coreError = null
            if (heldBack) {
                heldBack = false
                startGuard.triedAgain()
                settleSoon()
            }
            noteWorking()
            null
        } catch (t: Throwable) {
            android.util.Log.e("Lounge", "core failed to open again", t)
            coreError = t
            noteWorking()
            t
        }
    }

    /** The core, opened and told what plugins ask for at their first refresh, which can be before the home is drawn. */
    private fun opened(): CoreClient = CoreClient(Core.open(coreConfig(), platform)).also {
        it.setClock24h(android.text.format.DateFormat.is24HourFormat(this))
        nextUtcOffset().let { (atMs, minutes) -> it.setNextUtcOffset(atMs, minutes) }
    }

    /**
     * Has an error nobody caught kept for a report before Android ends the process for it, and
     * told to the guard where Android will not say afterwards how the process ended.
     */
    private fun noteCrashes() {
        val android = Thread.getDefaultUncaughtExceptionHandler()
        Thread.setDefaultUncaughtExceptionHandler { thread, error ->
            if (!saysHowEnded) runCatching { startGuard.crashed() }
            runCatching { tv.lounge.platform.StartReport.noteCrash(this, thread, error) }
            android?.uncaughtException(thread, error)
        }
    }

    /** Counts this start as a good one once it has lasted long enough. */
    private fun settleSoon() {
        appScope.launch {
            kotlinx.coroutines.delay(StartGuard.SETTLED_AFTER_MS)
            startGuard.settled()
        }
    }

    private fun coreConfig(): CoreConfig {
        val panel = PanelSize.of(this)
        return CoreConfig(
            dataDir = filesDir.absolutePath,
            cacheDir = cacheDir.absolutePath,
            tier = tier,
            utcOffsetMinutes = utcOffsetMinutes(),
            hasTvControls = power.hasTvControls,
            deviceName = android.os.Build.MODEL,
            screenWidth = panel.width.coerceAtLeast(0).toUInt(),
            screenHeight = panel.height.coerceAtLeast(0).toUInt(),
        )
    }

    private fun utcOffsetMinutes(): Int = java.util.TimeZone.getDefault().getOffset(System.currentTimeMillis()) / 60_000

    /** When the clock next changes for daylight saving and its minutes from UTC from then, or a time of zero where it never does. */
    private fun nextUtcOffset(): Pair<Long, Int> {
        val change = java.time.ZoneId.systemDefault().rules.nextTransition(java.time.Instant.now()) ?: return 0L to 0
        return change.instant.toEpochMilli() to change.offsetAfter.totalSeconds / 60
    }

    companion object {
        @Volatile var startedAt: Long = android.os.SystemClock.uptimeMillis()
        /** How long a burst of changes to Button presses or Power Setup is let settle before what Lounge holds is checked again. */
        private const val HOLDS_AGAIN_MS = 3_000L
        /** How long the pictures are kept once nothing of Lounge is in sight, long enough for an app opened by mistake. */
        private const val PICTURES_KEPT_MS = 30_000L
        /** What a key in the sleep timer's last minute gives it. */
        private const val MORE_MINUTES = 15
    }

    /** The image loader once Coil has asked for it. */
    private var imageLoader: ImageLoader? = null
    /** Guards the loader and its cache size alone, so building the loader never waits on the core. */
    private val pictureLock = Any()

    /** Lets go of cached pictures a while after the home and the screensaver are both out of sight. The cache's size stays as [looks] set it. */
    val pictureRelease = tv.lounge.platform.PictureRelease(PICTURES_KEPT_MS) {
        val held = synchronized(pictureLock) {
            val cache = imageLoader?.memoryCache ?: return@synchronized false
            // Trimmed into the weak cache, so a picture the home still draws can be found again by its key.
            (cache.size > 0).also { cache.trimToSize(0) }
        }
        // Graphics memory returns only once the bitmaps are collected, which a hidden process may not do for a long while.
        if (held) appScope.launch { Runtime.getRuntime().gc() }
    }

    /** Takes up [chosen] visuals and resizes the picture cache to them. */
    private fun looks(chosen: LoungeVisuals) = synchronized(pictureLock) {
        visuals = chosen
        // A smaller cache lets go of pictures not on screen; those on screen keep their own hold.
        val cache = imageLoader?.memoryCache ?: return@synchronized
        val bytes = cacheBytes(chosen)
        if (cache.maxSize != bytes) cache.maxSize = bytes
    }

    private fun cacheBytes(v: LoungeVisuals): Long = v.pictureCacheMb * 1024L * 1024L

    override fun newImageLoader(context: coil3.PlatformContext): ImageLoader = synchronized(pictureLock) {
        // Files on disk are already pre-scaled; the cache only needs what is on screen plus the row
        // being prefetched. Hardware bitmaps live in graphics memory, not the Java heap.
        val budgetBytes = cacheBytes(visuals ?: visualsFor(tier, null))
        // Every image is a local file the core already wrote, so there is nothing to disk-cache.
        ImageLoader.Builder(context)
            // A plugin's own symbols may be SVGs, drawn at whatever size they are asked for.
            .components { add(SvgDecoder.Factory()) }
            .memoryCache { MemoryCache.Builder().maxSizeBytes(budgetBytes).build() }
            .diskCache(null)
            .allowHardware(true)
            .transitionFactory(PictureFade { (visuals ?: visualsFor(tier, null)).pictureFadeIn })
            .build()
            .also { imageLoader = it }
    }

    /** Fades a picture in as it arrives, unless [fadeIn] says it shows at once. Asked at each picture, so a change applies to the next. */
    private class PictureFade(private val fadeIn: () -> Boolean) : Transition.Factory {
        private val fade = CrossfadeTransition.Factory(180)

        override fun create(target: TransitionTarget, result: ImageResult): Transition =
            if (fadeIn()) fade.create(target, result) else Transition.Factory.NONE.create(target, result)
    }
}

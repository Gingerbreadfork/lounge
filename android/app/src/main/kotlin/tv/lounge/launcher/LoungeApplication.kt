package tv.lounge.launcher

import android.app.Application
import coil3.ImageLoader
import coil3.SingletonImageLoader
import coil3.memory.MemoryCache
import coil3.request.allowHardware
import coil3.request.crossfade
import dagger.hilt.android.HiltAndroidApp
import tv.lounge.core.Core
import tv.lounge.core.CoreClient
import tv.lounge.core.CoreConfig
import tv.lounge.core.DeviceTier
import tv.lounge.core.setStorageAside
import tv.lounge.design.GlowMasks
import tv.lounge.design.LoungeFonts
import tv.lounge.design.LoungeThemeVariant
import tv.lounge.design.SpillMask
import tv.lounge.design.colors
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import tv.lounge.platform.AndroidPlatform
import tv.lounge.platform.DeviceTierDetector
import tv.lounge.platform.PanelSize
import tv.lounge.platform.Prefs

@HiltAndroidApp
class LoungeApplication : Application(), SingletonImageLoader.Factory, tv.lounge.power.PowerSetupOwner {

    lateinit var platform: AndroidPlatform
        private set
    private val coreReady = java.util.concurrent.CountDownLatch(1)
    override val power: tv.lounge.power.PowerSetup by lazy { tv.lounge.power.PowerSetup(this) }
    /** Pop-ups from the home, in the theme chosen now. */
    val alerts: tv.lounge.feature.home.AlertPopups by lazy {
        tv.lounge.feature.home.AlertPopups(this) {
            val chosen = (theme ?: startPrefs?.theme ?: Prefs.Theme.Dusk).name
            runCatching { LoungeThemeVariant.valueOf(chosen) }.getOrDefault(LoungeThemeVariant.Dusk).colors()
        }
    }
    /** The theme as last saved, once the preferences have been read. */
    @Volatile private var theme: Prefs.Theme? = null
    private val appScope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.SupervisorJob() + kotlinx.coroutines.Dispatchers.Default)
    val updates: tv.lounge.update.UpdateManager by lazy {
        val version = runCatching { packageManager.getPackageInfo(packageName, 0).versionName }.getOrNull() ?: "0.0.0"
        tv.lounge.update.UpdateManager(this, power, version)
    }
    @Volatile private var core: CoreClient? = null
    /** Why the core did not open, while it has not. */
    @Volatile var coreError: Throwable? = null
        private set
    val prefs: Prefs by lazy { Prefs(this) }
    /** The preferences as they were at process start, once read; the first frame is drawn in that theme. */
    @Volatile var startPrefs: Prefs.UiPrefs? = null
        private set
    private val spoken = tv.lounge.design.SpokenResources(this)

    /** In the chosen language, so text read through the application follows the choice too. */
    override fun getResources(): android.content.res.Resources = spoken.over(super.getResources())

    override fun onCreate() {
        startedAt = android.os.SystemClock.uptimeMillis()
        super.onCreate()
        platform = AndroidPlatform(this)
        platform.showAlert = { alert -> alerts.show(alert) }
        // Open the core and warm the fonts on their own threads now, so the first composition finds
        // both ready.
        Thread({
            try {
                val opened = CoreClient(Core.open(coreConfig(), platform))
                // Plugins ask for these at their first refresh, which can be before the home is drawn.
                opened.setClock24h(android.text.format.DateFormat.is24HourFormat(this))
                nextUtcOffset().let { (atMs, minutes) -> opened.setNextUtcOffset(atMs, minutes) }
                core = opened
            } catch (t: Throwable) {
                android.util.Log.e("Lounge", "core failed to open", t)
                coreError = t
            } finally {
                coreReady.countDown()
            }
        }, "lounge-open").start()
        // Neither thread is needed to start, so a failure in one is logged rather than ending the process.
        Thread({
            // A sleep timer set before the process ended carries on.
            runCatching { power.sleepTimer.restore() }
            startPrefs = runCatching { kotlinx.coroutines.runBlocking { prefs.all.first() } }
                .onFailure { android.util.Log.w("Lounge", "startup: preferences unreadable", it) }
                .getOrNull()
                ?.also { tv.lounge.design.Language.choose(it.language) }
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
            val opened = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { awaitCoreOrNull() } ?: return@launch
            prefs.all.map { it.showStage }.distinctUntilChanged().collect { shown ->
                kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { runCatching { opened.command(tv.lounge.core.LayoutCommand.SetStageShown(shown)) } }
            }
        }
        // Kids mode holds other apps closed whichever app is on the screen.
        appScope.launch {
            val opened = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { awaitCoreOrNull() } ?: return@launch
            tv.lounge.feature.home.KidsLock(this@LoungeApplication, power, prefs).follow(opened.snapshots)
        }
        // The core is told when the TV wakes, sleeps or shows its screensaver, for the home to be told in turn.
        appScope.launch {
            val opened = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { awaitCoreOrNull() } ?: return@launch
            val power = getSystemService(android.os.PowerManager::class.java)
            var screensaver = false
            opened.setDeviceState(power.isInteractive, screensaver)
            val changes = android.content.IntentFilter().apply {
                addAction(android.content.Intent.ACTION_SCREEN_ON)
                addAction(android.content.Intent.ACTION_SCREEN_OFF)
                addAction(android.content.Intent.ACTION_DREAMING_STARTED)
                addAction(android.content.Intent.ACTION_DREAMING_STOPPED)
            }
            val receiver = object : android.content.BroadcastReceiver() {
                override fun onReceive(context: android.content.Context, intent: android.content.Intent) {
                    when (intent.action) {
                        android.content.Intent.ACTION_DREAMING_STARTED -> screensaver = true
                        android.content.Intent.ACTION_DREAMING_STOPPED, android.content.Intent.ACTION_SCREEN_OFF -> screensaver = false
                    }
                    opened.setDeviceState(intent.action != android.content.Intent.ACTION_SCREEN_OFF && power.isInteractive, screensaver)
                }
            }
            androidx.core.content.ContextCompat.registerReceiver(this@LoungeApplication, receiver, changes, androidx.core.content.ContextCompat.RECEIVER_NOT_EXPORTED)
        }
        // What is playing is followed whichever app is in front, since a film plays in its own app.
        appScope.launch {
            val opened = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { awaitCoreOrNull() } ?: return@launch
            val media = tv.lounge.collector.media.MediaSessionsCollector(this@LoungeApplication)
            var watching: kotlinx.coroutines.Job? = null
            var allowed = false
            // Notification access can be given or taken at any time, and the watch starts over with it.
            while (true) {
                val now = media.isEnabled()
                if (now != allowed || watching == null) {
                    watching?.cancel()
                    watching = launch { media.sessions(withArt = false).conflate().collect { opened.tellSessions(it) } }
                    allowed = now
                }
                kotlinx.coroutines.delay(30_000)
            }
        }
        // Text and pop-ups drawn outside the screen follow a change of language or theme as well.
        appScope.launch {
            prefs.all.collect {
                tv.lounge.design.Language.choose(it.language)
                theme = it.theme
            }
        }
        updates.start(appScope)
        android.util.Log.i("Lounge", "startup: application onCreate took ${android.os.SystemClock.uptimeMillis() - startedAt} ms")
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
            core = CoreClient(Core.open(coreConfig(), platform))
            coreError = null
            null
        } catch (t: Throwable) {
            android.util.Log.e("Lounge", "core failed to open again", t)
            coreError = t
            t
        }
    }

    private fun coreConfig(): CoreConfig {
        val panel = PanelSize.of(this)
        return CoreConfig(
            dataDir = filesDir.absolutePath,
            cacheDir = cacheDir.absolutePath,
            tier = DeviceTierDetector.detect(this),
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
    }

    override fun newImageLoader(context: coil3.PlatformContext): ImageLoader {
        // Files on disk are already pre-scaled; the cache only needs what is on screen plus the row
        // being prefetched. Hardware bitmaps live in graphics memory, not the Java heap.
        val budgetBytes = when (DeviceTierDetector.detect(this)) {
            DeviceTier.A -> 40L
            DeviceTier.B -> 28L
            DeviceTier.C -> 14L
        } * 1024 * 1024
        // Every image is a local file the core already wrote, so there is nothing to disk-cache.
        return ImageLoader.Builder(context)
            .memoryCache { MemoryCache.Builder().maxSizeBytes(budgetBytes).build() }
            .diskCache(null)
            .allowHardware(true)
            .crossfade(180)
            .build()
    }
}

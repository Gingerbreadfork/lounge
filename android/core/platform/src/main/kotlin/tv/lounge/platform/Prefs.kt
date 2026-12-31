package tv.lounge.platform

import android.content.Context
import androidx.datastore.core.DataStore
import androidx.datastore.core.handlers.ReplaceFileCorruptionHandler
import androidx.datastore.preferences.core.PreferenceDataStoreFactory
import androidx.datastore.preferences.core.MutablePreferences
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.booleanPreferencesKey
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.emptyPreferences
import androidx.datastore.preferences.core.intPreferencesKey
import androidx.datastore.preferences.core.longPreferencesKey
import androidx.datastore.preferences.core.stringPreferencesKey
import androidx.datastore.preferences.core.stringSetPreferencesKey
import androidx.datastore.preferences.preferencesDataStore
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.catch
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import java.io.IOException

// A corrupt file starts over with the defaults instead of failing every read.
private val Context.dataStore: DataStore<Preferences> by preferencesDataStore(
    name = "lounge",
    corruptionHandler = ReplaceFileCorruptionHandler { emptyPreferences() },
)

/** What describes this TV alone, such as what Lounge was set up to hold on it. Kept out of Android's backup, so it never reaches another TV. */
private val thisTvStores = java.util.concurrent.ConcurrentHashMap<String, DataStore<Preferences>>()

/** One store for each file, as DataStore allows no more. */
private fun Context.thisTv(): DataStore<Preferences> {
    val file = java.io.File(applicationContext.noBackupFilesDir, "this_tv.preferences_pb")
    return thisTvStores.computeIfAbsent(file.absolutePath) {
        PreferenceDataStoreFactory.create(corruptionHandler = ReplaceFileCorruptionHandler { emptyPreferences() }) { file }
    }
}

/**
 * Whether Lounge has replaced an earlier copy of itself on this TV. A fresh install may have its
 * settings from another TV's backup. Taken as so when Android will not say, since then nothing is lost.
 */
private fun Context.updatedInPlace(): Boolean =
    runCatching { packageManager.getPackageInfo(packageName, 0) }.getOrNull()?.let { it.firstInstallTime != it.lastUpdateTime } ?: true

/** Whether notifications show. Until it is chosen they show only on a TV still in setup, which is about to be asked. */
internal fun notificationsShown(chosen: Boolean?, setupDone: Boolean): Boolean = chosen ?: !setupDone

/**
 * What to store for a TV that finished setup with nothing chosen: off where notification
 * access was already given, on where it is still to be asked for. Null where there is nothing
 * to settle.
 */
internal fun settledNotifications(chosen: Boolean?, setupDone: Boolean, accessGiven: Boolean): Boolean? =
    if (chosen == null && setupDone) !accessGiven else null

/** UI-only preferences. Durable data lives in the core. */
class Prefs internal constructor(
    context: Context,
    private val store: DataStore<Preferences>,
    private val tvStore: DataStore<Preferences> = context.thisTv(),
    updatedInPlace: () -> Boolean = { context.updatedInPlace() },
) {
    constructor(context: Context) : this(context, context.dataStore)

    private val updatedInPlace by lazy(updatedInPlace)

    /** The stored preferences, or the defaults while the file cannot be read. */
    private val data: Flow<Preferences> = store.data.catch { e ->
        if (e is IOException) {
            android.util.Log.w("Lounge", "preferences unreadable, using the defaults", e)
            emit(emptyPreferences())
        } else {
            throw e
        }
    }

    /** Saves something the person chose and says whether it was saved. A TV that cannot save tells them so. */
    private suspend fun choose(into: DataStore<Preferences> = store, change: (MutablePreferences) -> Unit): Boolean =
        note(into, change).also { if (!it) _unsaved.tryEmit(Unit) }

    /** Saves something Lounge notes for itself and says whether it was saved. A TV that cannot save carries on. */
    private suspend fun note(into: DataStore<Preferences> = store, change: (MutablePreferences) -> Unit): Boolean = try {
        if (into === tvStore) editTv(change) else into.edit { change(it) }
        true
    } catch (e: IOException) {
        android.util.Log.w("Lounge", "the TV could not save its settings", e)
        false
    }

    /**
     * This TV's own state, or nothing while its file cannot be read. Until [moveThisTvState] has run
     * it reads as it will once that has, so nothing waits for the move or depends on it.
     */
    private val tvData: Flow<Preferences> = combine(
        data,
        tvStore.data.catch { e ->
            if (e is IOException) {
                android.util.Log.w("Lounge", "this TV's state unreadable, starting from nothing", e)
                emit(emptyPreferences())
            } else {
                throw e
            }
        },
    ) { shared, tv -> if (tv[ADOPTED] == true) tv else tv.toMutablePreferences().also { adopt(it, shared) } }.distinctUntilChanged()

    /** Changes this TV's own state, after taking over what an older Lounge kept of it in the [store]. */
    private suspend fun editTv(change: (MutablePreferences) -> Unit) {
        val shared = if (tvStore.data.first()[ADOPTED] == true) emptyPreferences() else store.data.first()
        tvStore.edit {
            adopt(it, shared)
            change(it)
        }
    }

    /** Puts in [tv], once, what an older Lounge kept of this TV in [shared], unless a backup of another TV brought it there. */
    private fun adopt(tv: MutablePreferences, shared: Preferences) {
        if (tv[ADOPTED] == true) return
        // A Lounge that left its mark here ran on this TV, whatever Android says of the install.
        val ranHere = tv[MOVED] == true
        if (ranHere || updatedInPlace) {
            // The one with that mark had already decided on what it kept of the key service.
            for (key in THIS_TV) if (!ranHere || key != REMOTE_BUTTONS_EXPECTED) tv.take(key, shared)
        }
        tv[ADOPTED] = true
    }

    private fun <T> MutablePreferences.take(key: Preferences.Key<T>, from: Preferences) {
        if (key !in this) from[key]?.let { this[key] = it }
    }

    enum class Theme { Dusk, House, Hearth, Opera, Marquee, GreenRoom, Moonlight, Graphite, Cabaret, Aquarium, Absinthe, Ultraviolet, Blackout, HighContrast }

    /**
     * A theme of the person's own: the name they gave it and its [room], the walls and the lamp it
     * is made of, in the word the design reads a room from.
     */
    data class OwnTheme(val id: String, val name: String, val room: String) {
        companion object {
            /** How many themes of their own a person may keep. */
            const val MOST = 8
            const val MAX_NAME = 32
            private val ID = Regex("[a-z0-9]{1,8}")
            private val ROOM = Regex("[A-Za-z]{1,16}(\\.[A-Za-z]{1,16}){4}((\\.[0-9]{1,3}){4})?")

            /**
             * A name as it is kept: on one line, without spaces at its ends, and no longer than fits
             * a row. It is cut between whole characters, and half of a character is left out.
             */
            fun named(name: String): String {
                val whole = name.codePoints().toArray().filter { !Character.isISOControl(it) && it !in Character.MIN_SURROGATE.code..Character.MAX_SURROGATE.code }
                fun text(points: List<Int>) = buildString { points.forEach(::appendCodePoint) }
                return text(text(whole).trim().codePoints().toArray().take(MAX_NAME)).trim()
            }

            /** The themes as one text, a line each. */
            fun encode(themes: List<OwnTheme>): String = themes.joinToString("\n") { "${it.id}\t${it.room}\t${named(it.name)}" }

            /** The themes [text] holds, or null when any line of it is not one. An empty text holds none. */
            fun decodeStrict(text: String): List<OwnTheme>? {
                val lines = text.split('\n').filter { it.isNotEmpty() }
                if (lines.size > MOST) return null
                val themes = lines.map { line ->
                    val parts = line.split('\t', limit = 3)
                    if (parts.size != 3 || !ID.matches(parts[0]) || !ROOM.matches(parts[1]) || named(parts[2]).isEmpty()) return null
                    OwnTheme(parts[0], named(parts[2]), parts[1])
                }
                return themes.takeIf { all -> all.map { it.id }.toSet().size == all.size }
            }

            fun decode(text: String?): List<OwnTheme> = text?.let(::decodeStrict).orEmpty()

            /** An id none of [themes] has, or null when there is no room for another theme. */
            fun freeId(themes: List<OwnTheme>): String? = (1..MOST).map { it.toString() }.firstOrNull { id -> themes.none { it.id == id } }
        }
    }

    /** How long OK is held before it opens a tile's options. Normal follows the TV's own time. */
    enum class HoldTime(val ms: Long?) { Short(300L), Normal(null), Long(900L) }

    /** How large the home's words are drawn, as a multiple of their designed size. */
    enum class TextSize(val scale: Float) { Normal(1f), Large(1.15f), Largest(1.3f) }

    /** Each thing Lite mode leaves out that a person may keep, by the name a backup and a paired phone know it by. */
    enum class LiteKeep(val key: String) {
        MovingLight("lite_keeps_moving_light"),
        TileLight("lite_keeps_tile_light"),
        Fades("lite_keeps_fades"),
        ScreensaverMotion("lite_keeps_screensaver_motion"),
        NowPlayingBars("lite_keeps_now_playing_bars"),
        EveryRow("lite_keeps_every_row"),
        ;

        internal val pref = booleanPreferencesKey(key)
    }

    /** How loud Lounge's own sounds are, as a gain on each sound's own level. */
    enum class SoundVolume(val gain: Float) { Quiet(0.16f), Medium(0.4f), Full(1f) }

    /** Each of Lounge's sounds, which may be switched off, by the name a backup and a paired phone know it by. */
    enum class Sound(val key: String) {
        Moving("sounds_moving"),
        Opening("sounds_opening"),
        GoingBack("sounds_going_back"),
        PopUps("sounds_pop_ups"),
        ;

        internal val pref = booleanPreferencesKey(key)
    }

    /** Every UI preference at once, so the screen recomposes once per change rather than once per key. */
    data class UiPrefs(
        val theme: Theme = Theme.Dusk,
        /** The themes of the person's own, in the order they were made. */
        val ownThemes: List<OwnTheme> = emptyList(),
        /** The one of [ownThemes] in use, in place of [theme]. */
        val ownTheme: OwnTheme? = null,
        /** The id of the one of [ownThemes] that Ask AI made and the person has not changed since. */
        val askTheme: String? = null,
        /** Whether Lounge's sounds play, or null for the same as the TV's own system sounds. */
        val sounds: Boolean? = true,
        val soundsVolume: SoundVolume = SoundVolume.Full,
        /** The sounds the person switched off. */
        val soundsOff: Set<Sound> = emptySet(),
        val liteMode: Boolean? = null,
        /** What Lite mode leaves out that the person has kept. */
        val liteKeeps: Set<LiteKeep> = emptySet(),
        val reducedMotion: Boolean? = null,
        val showMobileApps: Boolean = false,
        val onboardingDone: Boolean = false,
        /** The setup step reached, so setup left unfinished comes back where it was. */
        val onboardingStep: Int = 0,
        val companionEnabled: Boolean = false,
        /** The home's background: "still" for the light field, or the id of an abstract scene drawn live. */
        val backdrop: String = STILL_BACKDROP,
        /** How the All apps screen is sorted: "az", "opened" or "installed". */
        val allAppsSort: String = SORT_AZ,
        /** Whether apps' notifications are read and shown in the top bar. */
        val notifications: Boolean = true,
        /** The tag of the language chosen over the TV's own, or null to follow the TV. */
        val language: String? = null,
        /** How many more times the home says that holding OK on a tile opens its options. */
        val holdHintsLeft: Int = HOLD_HINTS,
        /** Whether the hint about holding OK may show at all. */
        val holdHints: Boolean = true,
        /** Whether the Stage sits at the top of the home. Without it the home opens on the rows. */
        val showStage: Boolean = true,
        /** Whether the home shows its ways into TV controls, on a TV that has them. */
        val showTvControls: Boolean = true,
        /** Whether the top bar shows the time. */
        val showClock: Boolean = true,
        /** Whether the mark dresses for a holiday on its day. */
        val holidayMarks: Boolean = true,
        val holdTime: HoldTime = HoldTime.Normal,
        val textSize: TextSize = TextSize.Normal,
        /** Whether each row's tiles are drawn a size up. */
        val largeTiles: Boolean = false,
        /** What opens when the TV starts or wakes on the home: a tile's action and its title, or null for the home. */
        val startAction: String? = null,
        val startTitle: String? = null,
        /** The remote buttons given new jobs. */
        val remoteButtons: List<RemoteButton> = emptyList(),
        /** Whether the key service was running when last heard of and has not been turned off by the person since. */
        val remoteButtonsExpected: Boolean = false,
        /** Whether the key service takes the Home button and opens Lounge, on a TV where Lounge is not the home screen. */
        val homeButton: Boolean = false,
        /** Whether a press of Home has reached the key service since the switch was turned on, so it is known to work on this TV. */
        val homeButtonSeen: Boolean = false,
        /** Whether Ask AI may switch the things plugins bring, such as lamps. */
        val askSwitches: Boolean = false,
        /** Whether Ask AI may use the TV's power, inputs and sleep timer. */
        val askTv: Boolean = false,
        /** Whether Ask AI reads its answers out. */
        val askAloud: Boolean = false,
        /** How many more times Ask AI's panel shows questions to try. */
        val askExamplesLeft: Int = ASK_EXAMPLES,
        /** The version whose notes in What's new were last opened, or empty for none. */
        val notesSeen: String = "",
        /** Whether Kids mode may be holding apps closed. Null when nothing is on record, so it is not known. */
        val kidsHeld: Boolean? = null,
        /** The apps Kids mode itself holds closed, by package, so only those are let go again. */
        val kidsHeldApps: Set<String> = emptySet(),
        /** False until the store and this TV's own state have both been read. */
        val loaded: Boolean = false,
    )

    val all: Flow<UiPrefs> = combine(data, tvData) { p, tv -> uiPrefs(p, tv) }

    /**
     * The look the first frame is drawn with, read from the one file alone so the first frame never
     * waits on this TV's own state. That is not known yet, so these are not [UiPrefs.loaded].
     */
    val firstFrame: Flow<UiPrefs> = data.map { uiPrefs(it, emptyPreferences()).copy(loaded = false) }

    private fun uiPrefs(p: Preferences, tv: Preferences): UiPrefs =
        UiPrefs(
            theme = runCatching { Theme.valueOf(p[THEME] ?: Theme.Dusk.name) }.getOrDefault(Theme.Dusk),
            ownThemes = OwnTheme.decode(p[OWN_THEMES]),
            ownTheme = p[OWN_THEME]?.let { id -> OwnTheme.decode(p[OWN_THEMES]).firstOrNull { it.id == id } },
            askTheme = p[ASK_THEME]?.takeIf { id -> OwnTheme.decode(p[OWN_THEMES]).any { it.id == id } },
            sounds = soundsIn(p),
            soundsVolume = named(p[SOUNDS_VOLUME], SoundVolume.Full),
            soundsOff = Sound.entries.filterTo(HashSet()) { p[it.pref] == false },
            liteMode = p[LITE_MODE],
            liteKeeps = LiteKeep.entries.filterTo(HashSet()) { p[it.pref] == true },
            reducedMotion = p[REDUCED_MOTION],
            showMobileApps = p[SHOW_MOBILE_APPS] ?: false,
            onboardingDone = tv[ONBOARDING_DONE] ?: false,
            onboardingStep = tv[ONBOARDING_STEP] ?: 0,
            companionEnabled = tv[COMPANION_ENABLED] ?: false,
            backdrop = p[BACKDROP] ?: STILL_BACKDROP,
            allAppsSort = p[ALL_APPS_SORT] ?: SORT_AZ,
            notifications = notificationsShown(p[NOTIFICATIONS], tv[ONBOARDING_DONE] ?: false),
            language = p[LANGUAGE],
            holdHintsLeft = p[HOLD_HINTS_LEFT] ?: HOLD_HINTS,
            holdHints = p[HOLD_HINTS_ON] ?: true,
            showStage = p[SHOW_STAGE] ?: true,
            showTvControls = p[SHOW_TV_CONTROLS] ?: true,
            showClock = p[SHOW_CLOCK] ?: true,
            holidayMarks = p[HOLIDAY_MARKS] ?: true,
            holdTime = named(p[HOLD_TIME], HoldTime.Normal),
            textSize = named(p[TEXT_SIZE], TextSize.Normal),
            largeTiles = p[LARGE_TILES] ?: false,
            startAction = tv[START_ACTION],
            startTitle = tv[START_TITLE],
            remoteButtons = RemoteButtons.decode(tv[REMOTE_BUTTONS]),
            remoteButtonsExpected = tv[REMOTE_BUTTONS_EXPECTED] ?: false,
            homeButton = tv[HOME_BUTTON] ?: false,
            homeButtonSeen = HomeButton.stillSeen(tv[HOME_BUTTON_SEEN] ?: false, tv[HOME_BUTTON_SEEN_ON], android.os.Build.FINGERPRINT.orEmpty()),
            askSwitches = tv[ASK_SWITCHES] ?: false,
            askTv = tv[ASK_TV] ?: false,
            askAloud = p[ASK_ALOUD] ?: false,
            askExamplesLeft = p[ASK_EXAMPLES_LEFT] ?: ASK_EXAMPLES,
            notesSeen = p[NOTES_SEEN].orEmpty(),
            kidsHeld = tv[KIDS_HELD],
            kidsHeldApps = tv[KIDS_HELD_APPS].orEmpty(),
            loaded = true,
        )

    val theme: Flow<Theme> = data.map { p ->
        runCatching { Theme.valueOf(p[THEME] ?: Theme.Dusk.name) }.getOrDefault(Theme.Dusk)
    }
    val sounds: Flow<Boolean?> = data.map { soundsIn(it) }
    val liteMode: Flow<Boolean?> = data.map { it[LITE_MODE] }
    val onboardingDone: Flow<Boolean> = tvData.map { it[ONBOARDING_DONE] ?: false }
    val reducedMotionOverride: Flow<Boolean?> = data.map { it[REDUCED_MOTION] }
    val showMobileApps: Flow<Boolean> = data.map { it[SHOW_MOBILE_APPS] ?: false }

    val companionEnabled: Flow<Boolean> = tvData.map { it[COMPANION_ENABLED] ?: false }

    /** How the home treats apps' notifications. */
    data class NotificationPrefs(
        val shown: Boolean = true,
        /** Packages whose notifications are left out. */
        val hiddenApps: Set<String> = emptySet(),
        /** When the panel was last looked at; a notification posted later is new. */
        val seenAt: Long = 0L,
    )

    val notifications: Flow<NotificationPrefs> = combine(data, tvData) { p, tv ->
        NotificationPrefs(notificationsShown(p[NOTIFICATIONS], tv[ONBOARDING_DONE] ?: false), p[NOTIFICATIONS_HIDDEN] ?: emptySet(), tv[NOTIFICATIONS_SEEN_AT] ?: 0L)
    }
    suspend fun setNotifications(on: Boolean) { choose { it[NOTIFICATIONS] = on } }

    /**
     * Settles notifications on a TV that finished setup before Lounge could show them, once.
     * With notification access already given, it was given for Now playing alone, so they stay
     * off until the person turns them on. Returns whether that is so, for the person to be told.
     */
    suspend fun settleNotifications(accessGiven: Boolean): Boolean {
        var toTell = false
        val setupDone = tvData.first()[ONBOARDING_DONE] ?: false
        try {
            store.edit { p ->
                val settled = settledNotifications(p[NOTIFICATIONS], setupDone, accessGiven) ?: return@edit
                p[NOTIFICATIONS] = settled
                toTell = !settled
            }
        } catch (e: IOException) {
            // Run at every start, so a TV that cannot save is left unsettled, with them off, until it can.
            android.util.Log.w("Lounge", "the notifications setting was not settled", e)
            return false
        }
        return toTell
    }

    /** Marks setup finished. Its steps name what notification access covers, so notifications are on from here unless already chosen. */
    suspend fun finishSetup() {
        // Setup is marked last, so the power going between the two only brings its last step back.
        val chosen = note { p -> if (p[NOTIFICATIONS] == null) p[NOTIFICATIONS] = true }
        val done = note(tvStore) { it[ONBOARDING_DONE] = true }
        if (!chosen || !done) _unsaved.tryEmit(Unit)
    }
    suspend fun setNotificationsHidden(packageName: String, hidden: Boolean) {
        choose { p ->
            val now = p[NOTIFICATIONS_HIDDEN] ?: emptySet()
            p[NOTIFICATIONS_HIDDEN] = if (hidden) now + packageName else now - packageName
        }
    }
    /** Made by the home itself as the panel opens and closes, so a TV that cannot save carries on. */
    suspend fun setNotificationsSeenAt(at: Long) {
        try {
            editTv { it[NOTIFICATIONS_SEEN_AT] = at }
        } catch (e: IOException) {
            android.util.Log.w("Lounge", "when the notifications were seen was not saved", e)
        }
    }

    /** The system screensaver component that was set before Lounge took over, to give back. */
    val previousScreensaver: Flow<String?> = tvData.map { it[PREVIOUS_SCREENSAVER] }

    /** The screensaver's style: "pictures", or the id of an abstract scene. */
    val ambientStyle: Flow<String> = data.map { it[AMBIENT_STYLE] ?: PICTURES }
    suspend fun setAmbientStyle(id: String) { choose { it[AMBIENT_STYLE] = id } }
    suspend fun setBackdrop(id: String) { choose { it[BACKDROP] = id } }
    suspend fun setAllAppsSort(sort: String) { choose { it[ALL_APPS_SORT] = sort } }
    suspend fun setPreviousScreensaver(component: String?) {
        note(tvStore) { if (component.isNullOrBlank()) it.remove(PREVIOUS_SCREENSAVER) else it[PREVIOUS_SCREENSAVER] = component }
    }

    /** The screensaver's enabled flag before Lounge took over: "1", "0", "null" for unset, or null when unknown. */
    val previousScreensaverEnabled: Flow<String?> = tvData.map { it[PREVIOUS_SCREENSAVER_ENABLED] }
    suspend fun setPreviousScreensaverEnabled(value: String?) {
        note(tvStore) { if (value == null) it.remove(PREVIOUS_SCREENSAVER_ENABLED) else it[PREVIOUS_SCREENSAVER_ENABLED] = value }
    }
    /** Turns the hint about holding OK off, or on again with every showing still owed. False when that was not saved. */
    suspend fun setHoldHints(on: Boolean): Boolean = choose {
        it[HOLD_HINTS_ON] = on
        if (on) it.remove(HOLD_HINTS_LEFT)
    }

    /** One fewer hint about holding OK is owed, or none once the person has done it. */
    suspend fun useHoldHint(learned: Boolean = false) {
        try {
            store.edit { it[HOLD_HINTS_LEFT] = if (learned) 0 else ((it[HOLD_HINTS_LEFT] ?: HOLD_HINTS) - 1).coerceAtLeast(0) }
        } catch (e: IOException) {
            android.util.Log.w("Lounge", "the hint about holding OK was not counted", e)
        }
    }

    suspend fun setShowStage(on: Boolean) { choose { it[SHOW_STAGE] = on } }
    suspend fun setShowTvControls(on: Boolean) { choose { it[SHOW_TV_CONTROLS] = on } }
    suspend fun setShowClock(on: Boolean) { choose { it[SHOW_CLOCK] = on } }
    suspend fun setHolidayMarks(on: Boolean) { choose { it[HOLIDAY_MARKS] = on } }
    suspend fun setHoldTime(time: HoldTime) { choose { it[HOLD_TIME] = time.name } }
    suspend fun setTextSize(size: TextSize) { choose { it[TEXT_SIZE] = size.name } }
    suspend fun setLargeTiles(on: Boolean) { choose { it[LARGE_TILES] = on } }

    /** Chooses what opens when the TV starts, by a tile's action and title; null opens the home. */
    suspend fun setStartWith(action: String?, title: String?) {
        choose(tvStore) {
            if (action == null) {
                it.remove(START_ACTION)
                it.remove(START_TITLE)
            } else {
                it[START_ACTION] = action
                it[START_TITLE] = title.orEmpty()
            }
        }
    }

    /** The remote buttons given new jobs, for the key service, which runs with no screen. */
    val remoteButtons: Flow<List<RemoteButton>> = tvData.map { RemoteButtons.decode(it[REMOTE_BUTTONS]) }

    /** Gives a remote button a new job, in place of any it had. */
    suspend fun setRemoteButton(button: RemoteButton) {
        choose(tvStore) { it[REMOTE_BUTTONS] = RemoteButtons.encode(RemoteButtons.with(RemoteButtons.decode(it[REMOTE_BUTTONS]), button)) }
    }

    /** Gives a remote button its own job back. */
    suspend fun clearRemoteButton(key: RemoteKey) {
        choose(tvStore) {
            val left = RemoteButtons.without(RemoteButtons.decode(it[REMOTE_BUTTONS]), key)
            if (left.isEmpty()) it.remove(REMOTE_BUTTONS) else it[REMOTE_BUTTONS] = RemoteButtons.encode(left)
        }
    }

    /** Notes whether the key service is expected to be running: yes once Android starts it, no once the person turns it off. */
    suspend fun setRemoteButtonsExpected(expected: Boolean) {
        try {
            editTv { if ((it[REMOTE_BUTTONS_EXPECTED] ?: false) != expected) it[REMOTE_BUTTONS_EXPECTED] = expected }
        } catch (e: IOException) {
            android.util.Log.w("Lounge", "whether the key service runs was not saved", e)
        }
    }

    /**
     * Moves what an older Lounge kept of this TV out of the file Android backs up and into this TV's
     * own store. The old copies are taken out only once the new ones are saved, and at every start,
     * so one cut short, or a backup put back later, leaves none behind.
     */
    suspend fun moveThisTvState() {
        try {
            editTv { }
            if (store.data.first().let { p -> THIS_TV.any { it in p } }) store.edit { p -> THIS_TV.forEach { p.remove(it) } }
        } catch (e: IOException) {
            android.util.Log.w("Lounge", "this TV's state was not moved", e)
        }
    }

    /** Whether the key service takes the Home button, for the service, which runs with no screen. */
    val homeButton: Flow<Boolean> = tvData.map { it[HOME_BUTTON] ?: false }

    /** Whether a press of Home has reached the key service since the switch was turned on, on the TV's software as it is now. */
    val homeButtonSeen: Flow<Boolean> = tvData.map { HomeButton.stillSeen(it[HOME_BUTTON_SEEN] ?: false, it[HOME_BUTTON_SEEN_ON], android.os.Build.FINGERPRINT.orEmpty()) }

    /** Turns the Home switch on or off. Either way it is not known to work on this TV until a press of Home reaches the key service. */
    suspend fun setHomeButton(on: Boolean) {
        choose(tvStore) {
            it[HOME_BUTTON] = on
            it.remove(HOME_BUTTON_SEEN)
            it.remove(HOME_BUTTON_SEEN_ON)
        }
    }

    /** Notes that a press of Home reached the key service with the switch on. */
    suspend fun setHomeButtonSeen() {
        try {
            editTv {
                if (it[HOME_BUTTON] == true) {
                    it[HOME_BUTTON_SEEN] = true
                    it[HOME_BUTTON_SEEN_ON] = android.os.Build.FINGERPRINT.orEmpty()
                }
            }
        } catch (e: IOException) {
            android.util.Log.w("Lounge", "a press of Home reaching Lounge was not saved", e)
        }
    }

    private fun expectedIn(tv: Preferences) =
        HoldsExpected(tv[HOME_EXPECTED] ?: false, tv[HOMES_OFF_EXPECTED].orEmpty(), tv[REMOTE_BUTTONS_EXPECTED] ?: false, tv[POWER_EXPECTED] ?: false, tv[HOME_GIVEN_BACK] ?: false)

    private fun MutablePreferences.keep(before: HoldsExpected, after: HoldsExpected) {
        if (after.home != before.home) this[HOME_EXPECTED] = after.home
        if (after.homesOff != before.homesOff) this[HOMES_OFF_EXPECTED] = after.homesOff
        if (after.buttons != before.buttons) this[REMOTE_BUTTONS_EXPECTED] = after.buttons
        if (after.power != before.power) this[POWER_EXPECTED] = after.power
        if (after.givenBack != before.givenBack) this[HOME_GIVEN_BACK] = after.givenBack
    }

    /** What Lounge was set up to hold on this TV, as noted when each was granted. */
    val holdsExpected: Flow<HoldsExpected> = tvData.map { expectedIn(it) }

    /** Notes what a check found that is now expected to hold, as [Holds.noted] says, and returns all that is expected. */
    suspend fun noteHolds(isHome: Boolean, powerReady: Boolean): HoldsExpected = changeExpected { Holds.noted(it, isHome, powerReady) }

    /** Takes the TV as it is after [lost] as the person's choice, once they dismissed its notice, as [Holds.accepted] says. */
    suspend fun acceptLost(lost: Lost, backOn: Set<String>): HoldsExpected = changeExpected { Holds.accepted(it, lost, backOn) }

    private suspend fun changeExpected(change: (HoldsExpected) -> HoldsExpected): HoldsExpected {
        var expected = HoldsExpected()
        try {
            editTv { p ->
                val before = expectedIn(p)
                expected = change(before)
                p.keep(before, expected)
            }
        } catch (e: IOException) {
            android.util.Log.w("Lounge", "what Lounge holds was not saved", e)
            expected = holdsExpected.first()
        }
        return expected
    }

    /** Power Setup was forgotten on purpose, so its being gone is no news. */
    suspend fun forgetPowerExpected() {
        try {
            editTv { it.remove(POWER_EXPECTED) }
        } catch (e: IOException) {
            android.util.Log.w("Lounge", "Power Setup being forgotten was not saved", e)
        }
    }

    /** Notes the other home screens Power Setup just switched off, or back on. Switching one back on gives the home back. */
    suspend fun noteHomesOff(off: Set<String>, on: Set<String>) {
        try {
            editTv { p ->
                p[HOMES_OFF_EXPECTED] = p[HOMES_OFF_EXPECTED].orEmpty() + off - on
                if (on.isNotEmpty()) {
                    p[HOME_EXPECTED] = false
                    p[HOME_GIVEN_BACK] = true
                }
            }
        } catch (e: IOException) {
            android.util.Log.w("Lounge", "the home screens switched off were not saved", e)
        }
    }

    /** Power Setup made Lounge the home again, so it is noted as the home from now on. */
    suspend fun noteHomeTaken() {
        try {
            editTv { it.remove(HOME_GIVEN_BACK) }
        } catch (e: IOException) {
            android.util.Log.w("Lounge", "the home being taken again was not saved", e)
        }
    }

    /** The key service Lounge is part way through starting again, by name, with the TV's start it was noted in, or null for none. */
    suspend fun restarting(): Pair<String, Long?>? = tvData.first().let { p -> p[RESTARTING]?.let { it to p[RESTARTING_BOOT] } }

    /** Notes the key service Lounge is about to take out of Android's list and put back, in the TV's start [boot], or null once it is back. */
    suspend fun setRestarting(component: String?, boot: Long? = null) {
        try {
            editTv {
                if (component == null) {
                    it.remove(RESTARTING)
                    it.remove(RESTARTING_BOOT)
                } else {
                    it[RESTARTING] = component
                    if (boot == null) it.remove(RESTARTING_BOOT) else it[RESTARTING_BOOT] = boot
                }
            }
        } catch (e: IOException) {
            android.util.Log.w("Lounge", "a restart of the key service was not noted", e)
        }
    }

    /** The loss the home's notice last spoke of and its round, or null when it spoke of none. */
    suspend fun lostNotice(): Pair<String, Int>? = tvData.first().let { p ->
        val round = p[LOST_ROUND] ?: return@let null
        p[LOST_KEY]?.takeIf { it.isNotEmpty() }?.let { it to round }
    }

    /** The round of the notice for [key] lost, or for nothing lost, kept for the next check as [Holds.round] counts them. */
    suspend fun lostRound(key: String?): Int {
        var round = 0
        try {
            editTv { p ->
                round = Holds.round(p[LOST_KEY].orEmpty(), p[LOST_ROUND], key) { Holds.freshRound(System.currentTimeMillis()) }
                p[LOST_ROUND] = round
                p[LOST_KEY] = key.orEmpty()
            }
        } catch (e: IOException) {
            android.util.Log.w("Lounge", "the notice of what was lost was not saved", e)
        }
        return round
    }

    /** The days of frames counted on this TV for [LiteOffer] in [epoch], as [LiteOffer.epoch] names it. */
    suspend fun liteDays(epoch: String): List<LiteOffer.Day> = tvData.first().let { LiteOffer.kept(LiteOffer.read(it[LITE_DAYS]), it[LITE_EPOCH], epoch) }

    /** Adds [frames] counted, [slow] of them slow, to the day [today], starting afresh in a new [epoch]. */
    suspend fun addLiteFrames(today: Long, frames: Int, slow: Int, epoch: String) {
        try {
            editTv { p ->
                val days = LiteOffer.kept(LiteOffer.read(p[LITE_DAYS]), p[LITE_EPOCH], epoch)
                p[LITE_DAYS] = LiteOffer.written(LiteOffer.added(days, today, frames, slow))
                p[LITE_EPOCH] = epoch
            }
        } catch (e: IOException) {
            android.util.Log.w("Lounge", "the frames counted were not saved", e)
        }
    }

    /** When this TV was first seen running the system [fingerprint], noting [nowMs] for one not seen before. */
    suspend fun liteSystemSeen(fingerprint: String, nowMs: Long): Long {
        var seen = nowMs
        try {
            editTv { p ->
                seen = LiteOffer.firstSeen(p[LITE_SYSTEM], p[LITE_SYSTEM_SEEN], fingerprint, nowMs)
                p[LITE_SYSTEM] = fingerprint
                p[LITE_SYSTEM_SEEN] = seen
            }
        } catch (e: IOException) {
            android.util.Log.w("Lounge", "the system's start was not noted", e)
        }
        return seen
    }

    /** Whether the person has answered the offer of Lite mode on this TV. */
    suspend fun liteOfferAnswered(): Boolean = tvData.first()[LITE_ANSWERED] ?: false

    /** Notes that the offer of Lite mode is answered, and lets go of the days kept for it. */
    suspend fun setLiteOfferAnswered() {
        try {
            editTv {
                it[LITE_ANSWERED] = true
                it.remove(LITE_DAYS)
                it.remove(LITE_EPOCH)
            }
        } catch (e: IOException) {
            android.util.Log.w("Lounge", "the answer to the offer of Lite mode was not saved", e)
        }
    }

    suspend fun setAskSwitches(on: Boolean) { choose(tvStore) { it[ASK_SWITCHES] = on } }
    suspend fun setAskTv(on: Boolean) { choose(tvStore) { it[ASK_TV] = on } }
    suspend fun setAskAloud(on: Boolean) { choose { it[ASK_ALOUD] = on } }

    /** Counts one showing of Ask AI's questions to try. */
    suspend fun useAskExample() {
        note { p ->
            val left = p[ASK_EXAMPLES_LEFT] ?: ASK_EXAMPLES
            if (left > 0) p[ASK_EXAMPLES_LEFT] = left - 1
        }
    }

    /** Remembers whether Kids mode may be holding apps closed. False when that was not saved. */
    suspend fun setKidsHeld(held: Boolean): Boolean = note(tvStore) {
        it[KIDS_HELD] = held
        if (!held) it.remove(KIDS_HELD_APPS)
    }

    /** Adds [packages] to the apps Kids mode holds closed. False when that was not saved. */
    suspend fun addKidsHeld(packages: Collection<String>): Boolean = note(tvStore) { it[KIDS_HELD_APPS] = it[KIDS_HELD_APPS].orEmpty() + packages }

    /** Remembers that the notes of [version] have been opened. */
    suspend fun setNotesSeen(version: String) { note { it[NOTES_SEEN] = version } }

    suspend fun setCompanionEnabled(on: Boolean) { choose(tvStore) { it[COMPANION_ENABLED] = on } }

    /** The APK update time the bundled plugins were last installed from; they re-install after an update. */
    val bundledPluginsStamp: Flow<Long> = tvData.map { it[BUNDLED_PLUGINS_STAMP] ?: 0L }
    suspend fun setBundledPluginsStamp(stamp: Long) { note(tvStore) { it[BUNDLED_PLUGINS_STAMP] = stamp } }

    suspend fun setShowMobileApps(on: Boolean) { choose { it[SHOW_MOBILE_APPS] = on } }
    /** Puts one of the built-in themes in use. */
    suspend fun setTheme(theme: Theme) {
        choose {
            it[THEME] = theme.name
            it.remove(OWN_THEME)
        }
    }

    /** Puts the person's own theme with this id in use, when there is one. */
    suspend fun useOwnTheme(id: String) { choose { p -> if (OwnTheme.decode(p[OWN_THEMES]).any { it.id == id }) p[OWN_THEME] = id } }

    /**
     * Keeps a new theme of the person's own, and with [use] puts it in use. False when it could not
     * be saved, its id is taken or there is no room for another. With [byAsk] it is noted as the
     * one Ask AI made, which Ask AI may change again.
     */
    suspend fun addOwnTheme(theme: OwnTheme, use: Boolean = false, byAsk: Boolean = false): Boolean {
        var kept = false
        val saved = choose { p ->
            val themes = OwnTheme.decode(p[OWN_THEMES])
            val next = themes + theme.copy(name = OwnTheme.named(theme.name))
            kept = themes.none { it.id == theme.id } && OwnTheme.decodeStrict(OwnTheme.encode(next)) != null
            if (kept) {
                p[OWN_THEMES] = OwnTheme.encode(next)
                if (use) p[OWN_THEME] = theme.id
                if (byAsk) p[ASK_THEME] = theme.id
            }
        }
        return saved && kept
    }

    /**
     * Changes the person's own theme with this id as [change] says. The change is made to the theme
     * as it is kept at that moment, so two changes one after the other both hold. False when there
     * is no such theme, or the change could not be saved. A name left empty keeps the old one. A
     * theme Ask AI made is the person's own from their first change to it, unless Ask AI makes
     * the change, which [byAsk] says.
     */
    suspend fun changeOwnTheme(id: String, byAsk: Boolean = false, change: (OwnTheme) -> OwnTheme): Boolean {
        var kept = false
        val saved = choose { p ->
            val themes = OwnTheme.decode(p[OWN_THEMES])
            val next = themes.map { theme ->
                if (theme.id != id) return@map theme
                val changed = change(theme)
                changed.copy(id = id, name = OwnTheme.named(changed.name).ifEmpty { theme.name })
            }
            kept = themes.any { it.id == id } && OwnTheme.decodeStrict(OwnTheme.encode(next)) != null
            if (kept) {
                p[OWN_THEMES] = OwnTheme.encode(next)
                if (!byAsk && p[ASK_THEME] == id) p.remove(ASK_THEME)
            }
        }
        return saved && kept
    }

    /**
     * Forgets the person's own theme with this id, and says whether that was saved. The built-in
     * theme last chosen takes its place if it was in use.
     */
    suspend fun deleteOwnTheme(id: String): Boolean = choose { p ->
        p[OWN_THEMES] = OwnTheme.encode(OwnTheme.decode(p[OWN_THEMES]).filter { it.id != id })
        if (p[OWN_THEME] == id) p.remove(OWN_THEME)
        if (p[ASK_THEME] == id) p.remove(ASK_THEME)
    }
    /** Chooses a language over the TV's own by its tag; null follows the TV again. */
    suspend fun setLanguage(tag: String?) { choose { if (tag == null) it.remove(LANGUAGE) else it[LANGUAGE] = tag } }
    /** Turns the sounds on or off, or with null has them follow the TV's own system sounds. */
    suspend fun setSounds(on: Boolean?) {
        choose {
            if (on == null) {
                it[SOUNDS_FOLLOW_TV] = true
            } else {
                it.remove(SOUNDS_FOLLOW_TV)
                it[SOUNDS] = on
            }
        }
    }
    suspend fun setSoundsVolume(volume: SoundVolume) { choose { it[SOUNDS_VOLUME] = volume.name } }
    suspend fun setSound(sound: Sound, on: Boolean) { choose { it[sound.pref] = on } }
    /** Sets Lite mode, null for Automatic. Setting it either way answers the offer of Lite mode, noted at once. False when it was not saved. */
    suspend fun setLiteMode(on: Boolean?): Boolean {
        if (on != null) setLiteOfferAnswered()
        return choose { if (on == null) it.remove(LITE_MODE) else it[LITE_MODE] = on }
    }
    /** Keeps [keep] in Lite mode, or leaves it out again. */
    suspend fun setLiteKeep(keep: LiteKeep, kept: Boolean) { choose { it[keep.pref] = kept } }
    suspend fun setOnboardingDone(done: Boolean) { choose(tvStore) { it[ONBOARDING_DONE] = done } }
    suspend fun setOnboardingStep(step: Int) { note(tvStore) { it[ONBOARDING_STEP] = step } }
    suspend fun setReducedMotion(on: Boolean?) { choose { if (on == null) it.remove(REDUCED_MOTION) else it[REDUCED_MOTION] = on } }

    /**
     * The settings a backup carries, by name: how the home looks, sounds and is laid out. What
     * belongs to this TV alone stays behind, such as its setup, its phone and its screensaver.
     */
    suspend fun exported(): Map<String, String> {
        val p = data.first()
        val setupDone = tvData.first()[ONBOARDING_DONE] ?: false
        val ownThemes = OwnTheme.decode(p[OWN_THEMES])
        return mapOf(
            // One of the person's own themes in use is named by its id, after a mark no built-in theme has.
            THEME.name to (
                ownThemes.firstOrNull { it.id == p[OWN_THEME] }?.let { OWN_THEME_MARK + it.id }
                    ?: runCatching { Theme.valueOf(p[THEME] ?: Theme.Dusk.name) }.getOrDefault(Theme.Dusk).name
                ),
            OWN_THEMES.name to OwnTheme.encode(ownThemes),
            SOUNDS.name to (soundsIn(p)?.toString() ?: AUTOMATIC),
            SOUNDS_VOLUME.name to named(p[SOUNDS_VOLUME], SoundVolume.Full).name,
            LITE_MODE.name to (p[LITE_MODE]?.toString() ?: AUTOMATIC),
            REDUCED_MOTION.name to (p[REDUCED_MOTION]?.toString() ?: AUTOMATIC),
        ) + LiteKeep.entries.associate { it.key to (p[it.pref] ?: false).toString() } +
            Sound.entries.associate { it.key to (p[it.pref] ?: true).toString() } + mapOf(
            SHOW_MOBILE_APPS.name to (p[SHOW_MOBILE_APPS] ?: false).toString(),
            HOLD_HINTS_ON.name to (p[HOLD_HINTS_ON] ?: true).toString(),
            SHOW_STAGE.name to (p[SHOW_STAGE] ?: true).toString(),
            SHOW_TV_CONTROLS.name to (p[SHOW_TV_CONTROLS] ?: true).toString(),
            SHOW_CLOCK.name to (p[SHOW_CLOCK] ?: true).toString(),
            HOLIDAY_MARKS.name to (p[HOLIDAY_MARKS] ?: true).toString(),
            HOLD_TIME.name to named(p[HOLD_TIME], HoldTime.Normal).name,
            TEXT_SIZE.name to named(p[TEXT_SIZE], TextSize.Normal).name,
            LARGE_TILES.name to (p[LARGE_TILES] ?: false).toString(),
            BACKDROP.name to (p[BACKDROP] ?: STILL_BACKDROP),
            AMBIENT_STYLE.name to (p[AMBIENT_STYLE] ?: PICTURES),
            ALL_APPS_SORT.name to (p[ALL_APPS_SORT] ?: SORT_AZ),
            NOTIFICATIONS.name to notificationsShown(p[NOTIFICATIONS], setupDone).toString(),
            NOTIFICATIONS_HIDDEN.name to (p[NOTIFICATIONS_HIDDEN] ?: emptySet()).sorted().joinToString(","),
        )
    }

    /**
     * Sets each setting in [values] that [exported] names and whose value reads as one of its
     * own. Anything else in [values] is passed over, and a setting it leaves out stays as it is.
     */
    suspend fun restore(values: Map<String, String>) {
        store.edit { p ->
            // The person's own themes come first, since the theme in use may be one of them. A file
            // with none leaves the TV's own as they are.
            values[OWN_THEMES.name]?.let(OwnTheme::decodeStrict)?.takeIf { it.isNotEmpty() }?.let { themes ->
                p[OWN_THEMES] = OwnTheme.encode(themes)
                if (themes.none { it.id == p[OWN_THEME] }) p.remove(OWN_THEME)
                // The themes of a file are the person's, whatever id Ask AI's one had here.
                p.remove(ASK_THEME)
            }
            values[THEME.name]?.let { name ->
                val own = name.removePrefix(OWN_THEME_MARK).takeIf { name.startsWith(OWN_THEME_MARK) }
                when {
                    own != null -> if (OwnTheme.decode(p[OWN_THEMES]).any { it.id == own }) p[OWN_THEME] = own
                    Theme.entries.any { it.name == name } -> {
                        p[THEME] = name
                        p.remove(OWN_THEME)
                    }
                }
            }
            values[SOUNDS.name]?.let { value ->
                if (value == AUTOMATIC) {
                    p[SOUNDS_FOLLOW_TV] = true
                } else {
                    value.toBooleanStrictOrNull()?.let {
                        p.remove(SOUNDS_FOLLOW_TV)
                        p[SOUNDS] = it
                    }
                }
            }
            values[SOUNDS_VOLUME.name]?.takeIf { name -> SoundVolume.entries.any { it.name == name } }?.let { p[SOUNDS_VOLUME] = it }
            for (sound in Sound.entries) values[sound.key]?.toBooleanStrictOrNull()?.let { p[sound.pref] = it }
            values[SHOW_MOBILE_APPS.name]?.toBooleanStrictOrNull()?.let { p[SHOW_MOBILE_APPS] = it }
            values[HOLD_HINTS_ON.name]?.toBooleanStrictOrNull()?.let { p[HOLD_HINTS_ON] = it }
            values[SHOW_STAGE.name]?.toBooleanStrictOrNull()?.let { p[SHOW_STAGE] = it }
            values[SHOW_TV_CONTROLS.name]?.toBooleanStrictOrNull()?.let { p[SHOW_TV_CONTROLS] = it }
            values[SHOW_CLOCK.name]?.toBooleanStrictOrNull()?.let { p[SHOW_CLOCK] = it }
            values[HOLIDAY_MARKS.name]?.toBooleanStrictOrNull()?.let { p[HOLIDAY_MARKS] = it }
            for (keep in LiteKeep.entries) values[keep.key]?.toBooleanStrictOrNull()?.let { p[keep.pref] = it }
            values[LARGE_TILES.name]?.toBooleanStrictOrNull()?.let { p[LARGE_TILES] = it }
            values[HOLD_TIME.name]?.takeIf { name -> HoldTime.entries.any { it.name == name } }?.let { p[HOLD_TIME] = it }
            values[TEXT_SIZE.name]?.takeIf { name -> TextSize.entries.any { it.name == name } }?.let { p[TEXT_SIZE] = it }
            values[NOTIFICATIONS.name]?.toBooleanStrictOrNull()?.let { p[NOTIFICATIONS] = it }
            values[NOTIFICATIONS_HIDDEN.name]?.let { list ->
                val apps = list.split(',').map { it.trim() }.filter { it.isNotEmpty() }
                if (apps.size <= MAX_HIDDEN_APPS && apps.all { PACKAGE_NAME.matches(it) }) p[NOTIFICATIONS_HIDDEN] = apps.toSet()
            }
            for (key in listOf(LITE_MODE, REDUCED_MOTION)) {
                val value = values[key.name] ?: continue
                if (value == AUTOMATIC) p.remove(key) else value.toBooleanStrictOrNull()?.let { p[key] = it }
            }
            for (key in listOf(BACKDROP, AMBIENT_STYLE)) {
                values[key.name]?.takeIf { it.isNotBlank() && it.length <= MAX_STYLE_ID }?.let { p[key] = it }
            }
            values[ALL_APPS_SORT.name]?.takeIf { it in setOf(SORT_AZ, SORT_OPENED, SORT_INSTALLED) }?.let { p[ALL_APPS_SORT] = it }
        }
    }

    companion object {
        private val _unsaved = MutableSharedFlow<Unit>(extraBufferCapacity = 1, onBufferOverflow = BufferOverflow.DROP_OLDEST)

        /** Each time something the person chose could not be saved, whichever part of Lounge they chose it in. */
        val unsaved: SharedFlow<Unit> = _unsaved.asSharedFlow()

        const val STILL_BACKDROP = "still"

        // The names a backup, and a paired phone, know these settings by.
        const val KEY_THEME = "theme"
        const val KEY_OWN_THEMES = "own_themes"

        /** What stands before the id of one of the person's own themes where a theme is named. */
        const val OWN_THEME_MARK = "own:"
        const val KEY_BACKDROP = "backdrop"
        const val KEY_SOUNDS = "sounds"
        const val KEY_SOUNDS_VOLUME = "sounds_volume"
        const val KEY_LITE_MODE = "lite_mode"
        const val KEY_REDUCED_MOTION = "reduced_motion"
        const val KEY_SHOW_MOBILE_APPS = "show_mobile_apps"
        const val KEY_NOTIFICATIONS = "notifications"
        const val KEY_HOLD_HINTS = "hold_hints"
        const val KEY_SHOW_STAGE = "show_stage"
        const val KEY_SHOW_TV_CONTROLS = "show_tv_controls"
        const val KEY_SHOW_CLOCK = "show_clock"
        const val KEY_HOLIDAY_MARKS = "holiday_marks"
        const val KEY_HOLD_TIME = "hold_time"
        const val KEY_TEXT_SIZE = "text_size"
        const val KEY_LARGE_TILES = "large_tiles"
        /** How many times the home says that holding OK opens a tile's options. */
        const val HOLD_HINTS = 3
        /** How many questions are asked before Ask AI stops showing ones to try. */
        const val ASK_EXAMPLES = 5
        const val SORT_AZ = "az"
        const val SORT_OPENED = "opened"
        const val SORT_INSTALLED = "installed"
        /** How a backup writes a setting that follows the TV: Lite mode, reduced motion and the sounds left to it. */
        const val AUTOMATIC = "auto"
        private const val PICTURES = "pictures"
        /** The longest id a background or screensaver style has. */
        private const val MAX_STYLE_ID = 200
        private const val MAX_HIDDEN_APPS = 200
        private val PACKAGE_NAME = Regex("[A-Za-z][A-Za-z0-9_]*(\\.[A-Za-z0-9_]+)*")
        private val THEME = stringPreferencesKey(KEY_THEME)
        private val OWN_THEMES = stringPreferencesKey(KEY_OWN_THEMES)
        private val OWN_THEME = stringPreferencesKey("own_theme")
        private val ASK_THEME = stringPreferencesKey("ask_theme")
        private val LANGUAGE = stringPreferencesKey("language")
        private val SOUNDS = booleanPreferencesKey(KEY_SOUNDS)
        // Beside the sounds' own switch, which keeps the type the released versions read it with.
        private val SOUNDS_FOLLOW_TV = booleanPreferencesKey("sounds_follow_tv")
        private val SOUNDS_VOLUME = stringPreferencesKey(KEY_SOUNDS_VOLUME)
        private val LITE_MODE = booleanPreferencesKey(KEY_LITE_MODE)
        private val ONBOARDING_DONE = booleanPreferencesKey("onboarding_done")
        private val ONBOARDING_STEP = intPreferencesKey("onboarding_step")
        private val REDUCED_MOTION = booleanPreferencesKey(KEY_REDUCED_MOTION)
        private val SHOW_MOBILE_APPS = booleanPreferencesKey(KEY_SHOW_MOBILE_APPS)
        private val BUNDLED_PLUGINS_STAMP = longPreferencesKey("bundled_plugins_stamp")
        private val COMPANION_ENABLED = booleanPreferencesKey("companion_enabled")
        private val PREVIOUS_SCREENSAVER = stringPreferencesKey("previous_screensaver")
        private val PREVIOUS_SCREENSAVER_ENABLED = stringPreferencesKey("previous_screensaver_enabled")
        private val AMBIENT_STYLE = stringPreferencesKey("ambient_style")
        private val BACKDROP = stringPreferencesKey(KEY_BACKDROP)
        private val ALL_APPS_SORT = stringPreferencesKey("all_apps_sort")
        private val NOTIFICATIONS = booleanPreferencesKey(KEY_NOTIFICATIONS)
        private val NOTIFICATIONS_HIDDEN = stringSetPreferencesKey("notifications_hidden")
        private val NOTIFICATIONS_SEEN_AT = longPreferencesKey("notifications_seen_at")
        private val HOLD_HINTS_LEFT = intPreferencesKey("hold_hints_left")
        private val HOLD_HINTS_ON = booleanPreferencesKey(KEY_HOLD_HINTS)
        private val SHOW_STAGE = booleanPreferencesKey(KEY_SHOW_STAGE)
        private val SHOW_TV_CONTROLS = booleanPreferencesKey(KEY_SHOW_TV_CONTROLS)
        private val SHOW_CLOCK = booleanPreferencesKey(KEY_SHOW_CLOCK)
        private val HOLIDAY_MARKS = booleanPreferencesKey(KEY_HOLIDAY_MARKS)
        private val HOLD_TIME = stringPreferencesKey(KEY_HOLD_TIME)
        private val TEXT_SIZE = stringPreferencesKey(KEY_TEXT_SIZE)
        private val LARGE_TILES = booleanPreferencesKey(KEY_LARGE_TILES)
        private val START_ACTION = stringPreferencesKey("start_action")
        private val START_TITLE = stringPreferencesKey("start_title")
        private val REMOTE_BUTTONS = stringPreferencesKey("remote_buttons")
        private val REMOTE_BUTTONS_EXPECTED = booleanPreferencesKey("remote_buttons_expected")
        // Kept in this TV's own store.
        private val HOME_BUTTON = booleanPreferencesKey("home_button")
        private val HOME_BUTTON_SEEN = booleanPreferencesKey("home_button_seen")
        private val HOME_BUTTON_SEEN_ON = stringPreferencesKey("home_button_seen_on")
        private val HOME_GIVEN_BACK = booleanPreferencesKey("home_given_back")
        private val RESTARTING = stringPreferencesKey("restarting")
        private val RESTARTING_BOOT = longPreferencesKey("restarting_boot")
        /** Set by an older Lounge once it had moved what it kept of the key service here. */
        private val MOVED = booleanPreferencesKey("moved")
        /** Set once everything in [THIS_TV] is kept here. From then on what the other file says of it is nothing to go by. */
        private val ADOPTED = booleanPreferencesKey("adopted")
        private val HOME_EXPECTED = booleanPreferencesKey("home_expected")
        private val HOMES_OFF_EXPECTED = stringSetPreferencesKey("homes_off_expected")
        private val POWER_EXPECTED = booleanPreferencesKey("power_expected")
        private val LOST_KEY = stringPreferencesKey("lost_key")
        private val LOST_ROUND = intPreferencesKey("lost_round")
        private val LITE_DAYS = stringPreferencesKey("lite_days")
        private val LITE_ANSWERED = booleanPreferencesKey("lite_answered")
        private val LITE_EPOCH = stringPreferencesKey("lite_epoch")
        private val LITE_SYSTEM = stringPreferencesKey("lite_system")
        private val LITE_SYSTEM_SEEN = longPreferencesKey("lite_system_seen")
        private val ASK_SWITCHES = booleanPreferencesKey("ask_switches")
        private val ASK_TV = booleanPreferencesKey("ask_tv")
        private val ASK_ALOUD = booleanPreferencesKey("ask_aloud")
        private val ASK_EXAMPLES_LEFT = intPreferencesKey("ask_examples_left")
        private val NOTES_SEEN = stringPreferencesKey("notes_seen")
        private val KIDS_HELD = booleanPreferencesKey("kids_held")
        private val KIDS_HELD_APPS = stringSetPreferencesKey("kids_held_apps")

        /**
         * What is so of this TV alone and an older Lounge kept in the file Android backs up. The look,
         * the language, and what the person has learned or turned off stay in that file, for their next TV.
         */
        internal val THIS_TV: List<Preferences.Key<*>> = listOf(
            ONBOARDING_DONE,
            ONBOARDING_STEP,
            COMPANION_ENABLED,
            PREVIOUS_SCREENSAVER,
            PREVIOUS_SCREENSAVER_ENABLED,
            BUNDLED_PLUGINS_STAMP,
            NOTIFICATIONS_SEEN_AT,
            START_ACTION,
            START_TITLE,
            REMOTE_BUTTONS,
            REMOTE_BUTTONS_EXPECTED,
            ASK_SWITCHES,
            ASK_TV,
            KIDS_HELD,
            KIDS_HELD_APPS,
        )

        /** Whether the sounds are on or off in [p], or null where they follow the TV. */
        internal fun soundsIn(p: Preferences): Boolean? = if (p[SOUNDS_FOLLOW_TV] == true) null else p[SOUNDS] ?: true

        /** The value of [E] saved under [name], or [fallback] for none and for one this version does not know. */
        private inline fun <reified E : Enum<E>> named(name: String?, fallback: E): E = enumValues<E>().firstOrNull { it.name == name } ?: fallback
    }
}

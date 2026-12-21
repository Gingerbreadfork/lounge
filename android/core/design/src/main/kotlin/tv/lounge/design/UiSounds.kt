package tv.lounge.design

import android.content.Context
import android.database.ContentObserver
import android.media.AudioAttributes
import android.media.AudioManager
import android.media.SoundPool
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.provider.Settings
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlin.random.Random

/** The four sounds (DESIGN.md §9): three for moving, opening and going back, and a pop-up's chime. */
enum class UiSound { Tick, Open, Close, Chime }

/**
 * How the person set the sounds: on, off, or null for the same as the TV's own system sounds; how
 * loud as a gain on each sound's own level; and which are switched off.
 */
data class SoundChoice(val on: Boolean? = true, val gain: Float = 1f, val off: Set<UiSound> = emptySet()) {
    /** Whether the sounds of moving, opening and going back play, given whether the TV's own system sounds are on. */
    fun playing(tvSounds: Boolean): Boolean = on ?: tvSounds

    /** Whether [sound] plays at all. A pop-up's chime asks only its own switch, since the home sent it on purpose. */
    fun plays(sound: UiSound, tvSounds: Boolean): Boolean = sound !in off && (sound == UiSound.Chime || playing(tvSounds))

    /** The sound that lets a new volume be heard: opening, or another that is switched on, or none while nothing plays. */
    fun sample(tvSounds: Boolean): UiSound? =
        if (playing(tvSounds)) listOf(UiSound.Open, UiSound.Tick, UiSound.Close).firstOrNull { it !in off } else null
}

/** Whether the TV's own system sounds are on, as its settings set them. On where they cannot be read. */
fun tvSoundEffectsOn(context: Context): Boolean =
    runCatching { Settings.System.getInt(context.contentResolver, Settings.System.SOUND_EFFECTS_ENABLED, 1) != 0 }.getOrDefault(true)

/** How loud [sound] plays under [choice], or 0 when it does not play. A tick while a key repeats is half as loud. */
internal fun soundVolume(sound: UiSound, repeating: Boolean, choice: SoundChoice, tvSounds: Boolean = true): Float {
    if (!choice.plays(sound, tvSounds)) return 0f
    val level = when (sound) {
        UiSound.Tick -> if (repeating) 0.3f else 0.6f
        UiSound.Open, UiSound.Close, UiSound.Chime -> 0.9f
    }
    return level * choice.gain
}

/** How long after one chime the next pop-up comes quietly, so a burst of them rings once. */
const val CHIME_GAP_MS = 10_000L

/**
 * How loud a pop-up's chime plays, or 0 when it does not: only when its sender [asked] for one,
 * its switch under [choice] is on, and none rang in the last [CHIME_GAP_MS], [sinceLastMs] ago or
 * null for none yet. Volume scales it; Sounds, the TV's system sounds and music playing do not quiet it.
 */
fun chimeVolume(asked: Boolean, choice: SoundChoice, sinceLastMs: Long?): Float =
    if (!asked || (sinceLastMs != null && sinceLastMs < CHIME_GAP_MS)) 0f else soundVolume(UiSound.Chime, false, choice)

/**
 * The sounds (DESIGN.md §9): `tick` on focus move, `open` on selection, `close` on Back, and a
 * pop-up's `chime` as its switch is turned on. Played on the UI sonification stream so the TV's
 * volume applies; the first three are silent while music plays, and all follow the person's choice.
 */
class UiSounds(context: Context) {
    private val audio = context.getSystemService(Context.AUDIO_SERVICE) as AudioManager
    private val pool = SoundPool.Builder()
        .setMaxStreams(4)
        .setAudioAttributes(
            AudioAttributes.Builder()
                .setUsage(AudioAttributes.USAGE_ASSISTANCE_SONIFICATION)
                .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                .build(),
        )
        .build()
    private val tick = pool.load(context, R.raw.ui_tick, 1)
    private val open = pool.load(context, R.raw.ui_open, 1)
    private val close = pool.load(context, R.raw.ui_close, 1)
    private val appContext = context.applicationContext
    // Loaded only once a chime is first heard here, which is rare.
    private var chime = 0
    private var chimeLoaded = false
    private var chimeWaiting = 0f

    @Volatile var choice: SoundChoice = SoundChoice()

    private val resolver = context.contentResolver
    private val tvSoundsNow = MutableStateFlow(tvSoundEffectsOn(context))
    /** Whether the TV's own system sounds are on, kept up to date as its settings change. */
    val tvSounds: StateFlow<Boolean> = tvSoundsNow.asStateFlow()
    private val tvSoundsChanged = object : ContentObserver(Handler(Looper.getMainLooper())) {
        override fun onChange(selfChange: Boolean) {
            tvSoundsNow.value = tvSoundEffectsOn(context)
        }
    }

    init {
        pool.setOnLoadCompleteListener { _, id, status ->
            if (id == chime && status == 0) {
                chimeLoaded = true
                if (chimeWaiting > 0f) pool.play(chime, chimeWaiting, chimeWaiting, 1, 0, 1f)
                chimeWaiting = 0f
            }
        }
        runCatching { resolver.registerContentObserver(Settings.System.getUriFor(Settings.System.SOUND_EFFECTS_ENABLED), false, tvSoundsChanged) }
    }

    /** True while a d-pad key is auto-repeating; ticks are quieter and no more than one per 90 ms. */
    @Volatile var repeating: Boolean = false
    private var lastTickAt = 0L
    private var musicActive = false
    private var musicCheckedAt = -MUSIC_CHECK_MS

    /** Focus moved. A row change is pitched a little lower, a quiet spatial cue; pitch jitters ±3 % so held keys never machine-gun. */
    fun tick(rowChange: Boolean = false) {
        val now = SystemClock.uptimeMillis()
        if (now - lastTickAt < TICK_GAP_MS) return
        lastTickAt = now
        val base = if (rowChange) 0.94f else 1f
        play(tick, soundVolume(UiSound.Tick, repeating, choice, tvSoundsNow.value), base * (0.97f + Random.nextFloat() * 0.06f))
    }

    fun open() = play(open, soundVolume(UiSound.Open, false, choice, tvSoundsNow.value))
    fun close() = play(close, soundVolume(UiSound.Close, false, choice, tvSoundsNow.value))

    /**
     * Plays [sound] as it would sound under [choice], which may not be saved yet, so a change is heard
     * at once. Nothing plays while a key repeats, so holding a key on a setting stays quiet.
     */
    fun hear(sound: UiSound, choice: SoundChoice) {
        if (repeating) return
        val volume = soundVolume(sound, false, choice, tvSoundsNow.value)
        val id = when (sound) {
            UiSound.Tick -> tick
            UiSound.Open -> open
            UiSound.Close -> close
            UiSound.Chime -> {
                if (chime == 0) chime = pool.load(appContext, R.raw.ui_chime, 1)
                if (!chimeLoaded) {
                    if (volume > 0f) chimeWaiting = volume
                    return
                }
                // Heard as a real chime would be, over whatever plays.
                if (volume > 0f) pool.play(chime, volume, volume, 1, 0, 1f)
                return
            }
        }
        play(id, volume)
    }

    private fun play(id: Int, volume: Float, rate: Float = 1f) {
        if (volume <= 0f || musicActive()) return
        pool.play(id, volume, volume, 1, 0, rate)
    }

    /** Whether music is playing, asked again at most every [MUSIC_CHECK_MS]: each ask is a binder call. */
    private fun musicActive(): Boolean {
        val now = SystemClock.uptimeMillis()
        if (now - musicCheckedAt >= MUSIC_CHECK_MS) {
            musicActive = audio.isMusicActive
            musicCheckedAt = now
        }
        return musicActive
    }

    fun release() {
        runCatching { resolver.unregisterContentObserver(tvSoundsChanged) }
        pool.release()
    }

    private companion object {
        const val TICK_GAP_MS = 90L
        const val MUSIC_CHECK_MS = 500L
    }
}

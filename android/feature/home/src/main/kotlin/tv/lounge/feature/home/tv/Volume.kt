package tv.lounge.feature.home.tv

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.media.AudioManager
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.core.content.ContextCompat
import kotlin.math.roundToInt
import tv.lounge.design.LoungeIcons
import tv.lounge.design.LoungeTheme
import tv.lounge.feature.home.R
import tv.lounge.feature.home.sheets.SheetRow

/** The volume as Android has it: where it stands between the lowest and the highest it can be. */
internal data class VolumeLevel(val at: Int, val lowest: Int, val highest: Int, val muted: Boolean = false) {
    val percent: Int get() = ((at - lowest) * 100f / (highest - lowest).coerceAtLeast(1)).roundToInt()
}

/** Outputs whose volume Android itself sets. A TV or a soundbar at the end of a cable may keep one of its own. */
private val SET_HERE = setOf(OutputKind.Speakers, OutputKind.Headphones, OutputKind.Usb, OutputKind.Bluetooth)

/**
 * Whether the volume can be read and set where the sound comes out. Over a cable Android often
 * holds its own level at the top and leaves the rest to the TV, so there a level part way says it can.
 */
internal fun volumeIsSetHere(fixed: Boolean, now: VolumeLevel, output: OutputKind?): Boolean =
    !fixed && now.highest > now.lowest && (output in SET_HERE || now.at in now.lowest + 1 until now.highest)

/** Whether a step [up] or down from [before] did what it should, going by the level [after] it. */
internal fun stepWorked(before: VolumeLevel, after: VolumeLevel, up: Boolean): Boolean =
    after != before || before.at == if (up) before.highest else before.lowest

/** The volume while a row shows it. [ask] hands Android one of its own volume adjustments. */
@Stable
internal class Volume(private val read: () -> VolumeLevel, private val ask: (Int) -> Unit, setHere: Boolean) {
    var level by mutableStateOf(read())
        private set

    /** Whether the volume steps here. It stops being so once a step is seen to change nothing. */
    var steps by mutableStateOf(setHere)
        private set

    fun look() {
        level = read()
    }

    fun step(up: Boolean) {
        val before = read()
        ask(if (up) AudioManager.ADJUST_RAISE else AudioManager.ADJUST_LOWER)
        look()
        if (!stepWorked(before, level, up)) steps = false
    }

    fun mute() {
        ask(AudioManager.ADJUST_TOGGLE_MUTE)
        look()
    }
}

private fun volumeOf(context: Context): Volume? {
    val audio = context.getSystemService(AudioManager::class.java) ?: return null
    val stream = AudioManager.STREAM_MUSIC
    fun read() = VolumeLevel(audio.getStreamVolume(stream), audio.getStreamMinVolume(stream), audio.getStreamMaxVolume(stream), audio.isStreamMute(stream))
    return Volume(::read, { runCatching { audio.adjustStreamVolume(stream, it, 0) } }, volumeIsSetHere(audio.isVolumeFixed, read(), soundOutput(context)?.kind))
}

/** Android's own word that a volume changed, whichever app or button changed it. */
internal fun volumeChanges() = IntentFilter().apply {
    addAction("android.media.VOLUME_CHANGED_ACTION")
    addAction(MUTE_CHANGED)
}

private const val MUTE_CHANGED = "android.media.STREAM_MUTE_CHANGED_ACTION"

/** Whether [change], one of [volumeChanges], is of the sound people listen to and moved it. */
internal fun volumeMoved(change: Intent): Boolean {
    if (change.getIntExtra("android.media.EXTRA_VOLUME_STREAM_TYPE", -1) != AudioManager.STREAM_MUSIC) return false
    return change.action == MUTE_CHANGED ||
        change.getIntExtra("android.media.EXTRA_VOLUME_STREAM_VALUE", -1) != change.getIntExtra("android.media.EXTRA_PREV_VOLUME_STREAM_VALUE", -1)
}

/** The volume, followed while it is on screen, or null where Android has none to give. */
@Composable
internal fun rememberVolume(): Volume? {
    val context = LocalContext.current
    val volume = remember(context) { runCatching { volumeOf(context) }.getOrNull() }
    DisposableEffect(volume) {
        val changed = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent?) {
                volume?.look()
            }
        }
        val registered = volume != null && runCatching { ContextCompat.registerReceiver(context, changed, volumeChanges(), ContextCompat.RECEIVER_NOT_EXPORTED) }.isSuccess
        onDispose { if (registered) runCatching { context.unregisterReceiver(changed) } }
    }
    return volume
}

/**
 * The volume in one row that Left and Right step and OK mutes, where it can be set here, and
 * otherwise as the remote's own buttons do it, through [onKey].
 */
@Composable
internal fun VolumeRows(volume: Volume?, onKey: (String) -> Unit, focusRequester: FocusRequester? = null) {
    if (volume == null || !volume.steps) {
        VolumeKeyRows(onKey, focusRequester)
        return
    }
    val level = volume.level
    SheetRow(
        icon = if (level.muted) LoungeIcons.Mute else LoungeIcons.Volume,
        title = stringResource(R.string.sheets_sounds_volume_title),
        subtitle = stringResource(R.string.power_controls_volume_about),
        value = if (level.muted) stringResource(R.string.power_controls_volume_muted) else stringResource(R.string.updates_percent, level.percent),
        accent = if (level.muted) LoungeTheme.colors.ember else LoungeTheme.colors.dust,
        onClick = { volume.mute() },
        onCycle = { by -> volume.step(up = by > 0) },
        focusRequester = focusRequester,
    )
}

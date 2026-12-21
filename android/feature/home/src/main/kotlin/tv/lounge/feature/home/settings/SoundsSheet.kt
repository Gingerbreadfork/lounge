package tv.lounge.feature.home.settings

import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.flow.MutableStateFlow
import androidx.tv.material3.Text
import tv.lounge.design.Hairline
import tv.lounge.design.LoungeTheme
import tv.lounge.design.R as DesignR
import tv.lounge.design.SoundChoice
import tv.lounge.design.UiSound
import tv.lounge.design.UiSounds
import tv.lounge.design.sounds
import tv.lounge.feature.home.R
import tv.lounge.feature.home.sheets.SheetGroup
import tv.lounge.feature.home.sheets.SheetHeading
import tv.lounge.feature.home.sheets.SheetRow
import tv.lounge.feature.home.sheets.WHOLE
import tv.lounge.platform.Prefs

/** Which of the four sounds each switch stands for. */
internal val Prefs.Sound.uiSound: UiSound
    get() = when (this) {
        Prefs.Sound.Moving -> UiSound.Tick
        Prefs.Sound.Opening -> UiSound.Open
        Prefs.Sound.GoingBack -> UiSound.Close
        Prefs.Sound.PopUps -> UiSound.Chime
    }

/** The sounds as the person set them, for [tv.lounge.design.UiSounds] and a pop-up's chime to play. */
fun Prefs.UiPrefs.soundChoice(): SoundChoice =
    SoundChoice(on = sounds, gain = soundsVolume.gain, off = soundsOff.mapTo(HashSet()) { it.uiSound })

/**
 * The sound that lets a change from [before] to [after] be heard, and the setting to play it under:
 * a new volume or the sounds starting to play plays the sample, a sound switched on plays itself.
 * Null when nothing should play, as for a sound switched off, or one of the three while the sounds
 * are off, which under the same as the TV [tvSounds] decides. The chime plays as a pop-up's would.
 */
internal fun soundForChange(before: Prefs.UiPrefs, after: Prefs.UiPrefs, tvSounds: Boolean): Pair<UiSound, SoundChoice>? {
    val choice = after.soundChoice()
    val switchedOn = Prefs.Sound.entries.firstOrNull { it in before.soundsOff && it !in after.soundsOff }
    val sound = when {
        switchedOn != null -> switchedOn.uiSound
        !before.soundChoice().playing(tvSounds) || before.soundsVolume != after.soundsVolume -> choice.sample(tvSounds)
        else -> null
    }
    return sound?.takeIf { choice.plays(it, tvSounds) }?.let { it to choice }
}

/** The three sounds the Sounds setting turns off, apart from the pop-up's chime under its own label. */
internal val threeSounds = Prefs.Sound.entries - Prefs.Sound.PopUps

/** Hands [sounds] the sounds as the person set them, again whenever that changes. */
@Composable
internal fun FollowSoundChoice(sounds: UiSounds?, ui: Prefs.UiPrefs) {
    val choice = remember(ui.sounds, ui.soundsVolume, ui.soundsOff) { ui.soundChoice() }
    LaunchedEffect(choice, sounds) { sounds?.choice = choice }
}

private val alwaysOn = MutableStateFlow(true)

/** Whether the TV's own system sounds are on, followed as they change, or true where Lounge has no sounds to follow them. */
@Composable
internal fun tvSoundsOn(): Boolean = (LoungeTheme.sounds?.tvSounds ?: alwaysOn).collectAsStateWithLifecycle().value

/** Sounds' value: On, Off or the same as the TV. */
@StringRes
internal fun soundsWord(sounds: Boolean?): Int = when (sounds) {
    null -> R.string.sheets_sounds_same_as_tv
    true -> DesignR.string.common_on
    false -> DesignR.string.common_off
}

/** The line under Sounds when nothing plays, saying why, or null while the sounds play. */
@StringRes
internal fun soundsSilentLine(sounds: Boolean?, tvSounds: Boolean): Int? = when {
    sounds == false -> R.string.sheets_sounds_while_off
    sounds == null && !tvSounds -> R.string.sheets_sounds_while_tv_off
    else -> null
}

/** Each sound's title and the line saying when it plays. */
internal fun Prefs.Sound.words(): Pair<Int, Int> = when (this) {
    Prefs.Sound.Moving -> R.string.sheets_sounds_moving_title to R.string.sheets_sounds_moving_about
    Prefs.Sound.Opening -> R.string.sheets_sounds_opening_title to R.string.sheets_sounds_opening_about
    Prefs.Sound.GoingBack -> R.string.sheets_sounds_going_back_title to R.string.sheets_sounds_going_back_about
    Prefs.Sound.PopUps -> R.string.sheets_sounds_pop_ups_title to R.string.sheets_sounds_pop_ups_about
}

@StringRes
internal fun Prefs.SoundVolume.word(): Int = when (this) {
    Prefs.SoundVolume.Quiet -> R.string.sheets_sounds_volume_quiet
    Prefs.SoundVolume.Medium -> R.string.sheets_sounds_volume_medium
    Prefs.SoundVolume.Full -> R.string.sheets_sounds_volume_full
}

/**
 * The Sounds sheet: Sounds itself, how loud they are, then a switch for each. A volume or a sound
 * turned on is played at once so it is heard. While nothing plays, because Sounds is off or the
 * TV's own system sounds are, the rest can still be set and the sheet says why.
 */
@Composable
fun SoundsSheet(
    ui: Prefs.UiPrefs,
    onSetSounds: (Boolean?) -> Unit,
    onSetVolume: (Prefs.SoundVolume) -> Unit,
    onSetSound: (Prefs.Sound, Boolean) -> Unit,
    firstFocus: FocusRequester,
    tvSounds: Boolean = true,
) {
    val colors = LoungeTheme.colors
    val sounds = LoungeTheme.sounds
    val on = stringResource(DesignR.string.common_on)
    val off = stringResource(DesignR.string.common_off)
    // Played with the new setting before it is saved, so the person hears what they picked.
    fun hearChange(next: Prefs.UiPrefs) {
        soundForChange(ui, next, tvSounds)?.let { (sound, choice) -> sounds?.hear(sound, choice) }
    }
    SheetHeading(stringResource(R.string.sheets_sounds_title), stringResource(R.string.sheets_sounds_sheet_subtitle))
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        val stepSounds = { by: Int ->
            val next = ui.sounds.stepTri(by)
            hearChange(ui.copy(sounds = next))
            onSetSounds(next)
        }
        SheetRow(
            icon = null,
            title = stringResource(R.string.sheets_sounds_title),
            subtitle = stringResource(R.string.sheets_sounds_subtitle),
            subtitleLines = WHOLE,
            value = stringResource(soundsWord(ui.sounds)),
            accent = if (ui.sounds ?: tvSounds) colors.signal else colors.dust,
            onClick = { stepSounds(1) },
            onCycle = stepSounds,
            focusRequester = firstFocus,
        )
        soundsSilentLine(ui.sounds, tvSounds)?.let { line ->
            Text(
                stringResource(line),
                style = LoungeTheme.typography.caption,
                color = colors.dust,
                modifier = Modifier.padding(start = 20.dp, end = 20.dp, bottom = 6.dp),
            )
        }
        val volumes = Prefs.SoundVolume.entries
        val stepVolume = { by: Int ->
            val next = volumes[(ui.soundsVolume.ordinal + by).mod(volumes.size)]
            hearChange(ui.copy(soundsVolume = next))
            onSetVolume(next)
        }
        SheetRow(
            icon = null,
            title = stringResource(R.string.sheets_sounds_volume_title),
            subtitle = stringResource(R.string.sheets_sounds_volume_about),
            subtitleLines = WHOLE,
            value = stringResource(ui.soundsVolume.word()),
            onClick = { stepVolume(1) },
            onCycle = stepVolume,
        )
        Spacer(Modifier.height(16.dp))
        Hairline(Modifier.fillMaxWidth())
        SheetGroup(stringResource(R.string.sheets_sounds_group))
        for (sound in threeSounds) {
            key(sound) { SoundSwitch(sound, ui, on, off, ::hearChange, onSetSound) }
        }
        Spacer(Modifier.height(16.dp))
        Hairline(Modifier.fillMaxWidth())
        SheetGroup(stringResource(R.string.sheets_sounds_pop_ups_group))
        SoundSwitch(Prefs.Sound.PopUps, ui, on, off, ::hearChange, onSetSound)
    }
}

/** A switch for one sound, which plays as it is turned on. */
@Composable
private fun SoundSwitch(
    sound: Prefs.Sound,
    ui: Prefs.UiPrefs,
    on: String,
    off: String,
    hearChange: (Prefs.UiPrefs) -> Unit,
    onSetSound: (Prefs.Sound, Boolean) -> Unit,
) {
    val colors = LoungeTheme.colors
    val (title, about) = sound.words()
    val isOn = sound !in ui.soundsOff
    val flip = {
        hearChange(ui.copy(soundsOff = if (isOn) ui.soundsOff + sound else ui.soundsOff - sound))
        onSetSound(sound, !isOn)
    }
    SheetRow(
        icon = null,
        title = stringResource(title),
        subtitle = stringResource(about),
        subtitleLines = WHOLE,
        value = if (isOn) on else off,
        accent = if (isOn) colors.signal else colors.dust,
        onClick = flip,
        onCycle = { flip() },
    )
}

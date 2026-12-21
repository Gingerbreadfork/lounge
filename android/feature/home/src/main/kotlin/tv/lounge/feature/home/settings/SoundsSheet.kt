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

/** Which of the three sounds each switch stands for. */
internal val Prefs.Sound.uiSound: UiSound
    get() = when (this) {
        Prefs.Sound.Moving -> UiSound.Tick
        Prefs.Sound.Opening -> UiSound.Open
        Prefs.Sound.GoingBack -> UiSound.Close
    }

/** The sounds as the person set them, for [tv.lounge.design.UiSounds] to play. */
internal fun Prefs.UiPrefs.soundChoice(): SoundChoice =
    SoundChoice(on = sounds, gain = soundsVolume.gain, off = soundsOff.mapTo(HashSet()) { it.uiSound })

/**
 * The sound that lets a change from [before] to [after] be heard, and the setting to play it under:
 * a new volume or Sounds turned on plays the sample, a sound switched on plays itself. Null when
 * nothing should play, as for a sound switched off or anything while Sounds is off.
 */
internal fun soundForChange(before: Prefs.UiPrefs, after: Prefs.UiPrefs): Pair<UiSound, SoundChoice>? {
    val choice = after.soundChoice()
    val switchedOn = Prefs.Sound.entries.firstOrNull { it in before.soundsOff && it !in after.soundsOff }
    val sound = when {
        !choice.on -> null
        switchedOn != null -> switchedOn.uiSound
        !before.sounds || before.soundsVolume != after.soundsVolume -> choice.sample
        else -> null
    }
    return sound?.takeIf { it !in choice.off }?.let { it to choice }
}

/** Hands [sounds] the sounds as the person set them, again whenever that changes. */
@Composable
internal fun FollowSoundChoice(sounds: UiSounds?, ui: Prefs.UiPrefs) {
    val choice = remember(ui.sounds, ui.soundsVolume, ui.soundsOff) { ui.soundChoice() }
    LaunchedEffect(choice, sounds) { sounds?.choice = choice }
}

/** Each sound's title and the line saying when it plays. */
internal fun Prefs.Sound.words(): Pair<Int, Int> = when (this) {
    Prefs.Sound.Moving -> R.string.sheets_sounds_moving_title to R.string.sheets_sounds_moving_about
    Prefs.Sound.Opening -> R.string.sheets_sounds_opening_title to R.string.sheets_sounds_opening_about
    Prefs.Sound.GoingBack -> R.string.sheets_sounds_going_back_title to R.string.sheets_sounds_going_back_about
}

@StringRes
internal fun Prefs.SoundVolume.word(): Int = when (this) {
    Prefs.SoundVolume.Quiet -> R.string.sheets_sounds_volume_quiet
    Prefs.SoundVolume.Medium -> R.string.sheets_sounds_volume_medium
    Prefs.SoundVolume.Full -> R.string.sheets_sounds_volume_full
}

/**
 * The Sounds sheet: Sounds itself, how loud they are, then a switch for each. A volume or a sound
 * turned on is played at once so it is heard. While Sounds is off the rest can still be set, and
 * the sheet says they wait for it.
 */
@Composable
fun SoundsSheet(
    ui: Prefs.UiPrefs,
    onSetSounds: (Boolean) -> Unit,
    onSetVolume: (Prefs.SoundVolume) -> Unit,
    onSetSound: (Prefs.Sound, Boolean) -> Unit,
    firstFocus: FocusRequester,
) {
    val colors = LoungeTheme.colors
    val sounds = LoungeTheme.sounds
    val on = stringResource(DesignR.string.common_on)
    val off = stringResource(DesignR.string.common_off)
    // Played with the new setting before it is saved, so the person hears what they picked.
    fun hearChange(next: Prefs.UiPrefs) {
        soundForChange(ui, next)?.let { (sound, choice) -> sounds?.hear(sound, choice) }
    }
    SheetHeading(stringResource(R.string.sheets_sounds_title), stringResource(R.string.sheets_sounds_sheet_subtitle))
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        val flipSounds = {
            hearChange(ui.copy(sounds = !ui.sounds))
            onSetSounds(!ui.sounds)
        }
        SheetRow(
            icon = null,
            title = stringResource(R.string.sheets_sounds_title),
            subtitle = stringResource(R.string.sheets_sounds_subtitle),
            subtitleLines = WHOLE,
            value = if (ui.sounds) on else off,
            accent = if (ui.sounds) colors.signal else colors.dust,
            onClick = flipSounds,
            onCycle = { flipSounds() },
            focusRequester = firstFocus,
        )
        if (!ui.sounds) {
            Text(
                stringResource(R.string.sheets_sounds_while_off),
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
        for (sound in Prefs.Sound.entries) {
            key(sound) {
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
        }
    }
}

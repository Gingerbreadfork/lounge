package tv.lounge.feature.home.settings

import androidx.annotation.StringRes
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.tv.material3.Text
import tv.lounge.core.PluginSettingInfo
import tv.lounge.design.Hairline
import tv.lounge.design.LoungeColors
import tv.lounge.design.LoungeIcons
import tv.lounge.design.LoungeTheme
import tv.lounge.design.OwnRoom
import tv.lounge.design.sounds
import tv.lounge.feature.home.R
import tv.lounge.feature.home.ownRoom
import tv.lounge.feature.home.plugins.SettingField
import tv.lounge.feature.home.requestWhenReady
import tv.lounge.feature.home.sheets.SheetFootnote
import tv.lounge.feature.home.sheets.SheetHeading
import tv.lounge.feature.home.sheets.SheetRow
import tv.lounge.feature.home.sheets.WHOLE
import tv.lounge.platform.Prefs

@get:StringRes
internal val OwnRoom.Walls.word: Int
    get() = when (this) {
        OwnRoom.Walls.Red -> R.string.own_colour_red
        OwnRoom.Walls.Orange -> R.string.own_colour_orange
        OwnRoom.Walls.Yellow -> R.string.own_colour_yellow
        OwnRoom.Walls.Lime -> R.string.own_colour_lime
        OwnRoom.Walls.Green -> R.string.own_colour_green
        OwnRoom.Walls.Mint -> R.string.own_colour_mint
        OwnRoom.Walls.Cyan -> R.string.own_colour_cyan
        OwnRoom.Walls.Azure -> R.string.own_colour_azure
        OwnRoom.Walls.Blue -> R.string.own_colour_blue
        OwnRoom.Walls.Violet -> R.string.own_colour_violet
        OwnRoom.Walls.Magenta -> R.string.own_colour_magenta
        OwnRoom.Walls.Pink -> R.string.own_colour_pink
        OwnRoom.Walls.Grey -> R.string.own_colour_grey
        OwnRoom.Walls.Picked -> R.string.own_colour_any
    }

@get:StringRes
internal val OwnRoom.Lamp.word: Int
    get() = when (this) {
        OwnRoom.Lamp.Orange -> R.string.own_colour_orange
        OwnRoom.Lamp.Amber -> R.string.own_colour_amber
        OwnRoom.Lamp.Yellow -> R.string.own_colour_yellow
        OwnRoom.Lamp.Lime -> R.string.own_colour_lime
        OwnRoom.Lamp.Cyan -> R.string.own_colour_cyan
        OwnRoom.Lamp.Azure -> R.string.own_colour_azure
        OwnRoom.Lamp.Blue -> R.string.own_colour_blue
        OwnRoom.Lamp.Violet -> R.string.own_colour_violet
        OwnRoom.Lamp.Magenta -> R.string.own_colour_magenta
        OwnRoom.Lamp.Pink -> R.string.own_colour_pink
        OwnRoom.Lamp.White -> R.string.own_colour_white
        OwnRoom.Lamp.Picked -> R.string.own_colour_any
    }

@get:StringRes
internal val OwnRoom.Strength.word: Int
    get() = when (this) {
        OwnRoom.Strength.Faint -> R.string.own_theme_strength_faint
        OwnRoom.Strength.Soft -> R.string.own_theme_strength_soft
        OwnRoom.Strength.Rich -> R.string.own_theme_strength_rich
    }

@get:StringRes
internal val OwnRoom.Depth.word: Int
    get() = when (this) {
        OwnRoom.Depth.Dim -> R.string.own_theme_depth_dim
        OwnRoom.Depth.Dark -> R.string.own_theme_depth_dark
        OwnRoom.Depth.Black -> R.string.own_theme_depth_black
    }

@get:StringRes
internal val OwnRoom.Glow.word: Int
    get() = when (this) {
        OwnRoom.Glow.Soft -> R.string.own_theme_glow_soft
        OwnRoom.Glow.Bright -> R.string.own_theme_glow_bright
    }

/** The room with its walls [by] colours on. Any colour starts as the colour the walls were. */
private fun OwnRoom.walls(by: Int): OwnRoom = step(walls, by).let { if (it == OwnRoom.Walls.Picked) pickingWalls() else copy(walls = it) }

/** The room with its lamp [by] colours on. Any colour starts as the colour the lamp was. */
private fun OwnRoom.lamp(by: Int): OwnRoom = step(lamp, by).let { if (it == OwnRoom.Lamp.Picked) pickingLamp() else copy(lamp = it) }

/** The value [by] places on from [now], round the end. */
private inline fun <reified T : Enum<T>> step(now: T, by: Int): T = enumValues<T>().let { it[(now.ordinal + by).mod(it.size)] }

/** How far one press moves along the colours, in degrees, and along how much colour there is, of a hundred. */
private const val HUE_STEP = 5
private const val COLOUR_STEP = 5

/**
 * The strip a picked colour is chosen along: the colours [of] gives from its start to its end, with
 * a mark at [at], which runs from none to one.
 */
@Composable
private fun ColourStrip(at: Float, modifier: Modifier = Modifier, of: (Float) -> Color) {
    val colors = LoungeTheme.colors
    val stops = List(STRIP_STOPS + 1) { of(it / STRIP_STOPS.toFloat()) }
    Canvas(modifier.height(14.dp)) {
        val round = CornerRadius(size.height / 2)
        drawRoundRect(Brush.horizontalGradient(stops), cornerRadius = round)
        val x = (size.height / 2) + at.coerceIn(0f, 1f) * (size.width - size.height)
        drawCircle(colors.velvet, radius = size.height / 2 + 3.dp.toPx(), center = Offset(x, size.height / 2))
        drawCircle(colors.limelight, radius = size.height / 2 + 1.dp.toPx(), center = Offset(x, size.height / 2))
        drawCircle(of(at.coerceIn(0f, 1f)), radius = size.height / 2 - 2.dp.toPx(), center = Offset(x, size.height / 2))
    }
}

private const val STRIP_STOPS = 24

/** A strip with its value after it, in room of one width so the strip does not move as the number grows. */
@Composable
private fun StripAndValue(at: Float, value: String, of: (Float) -> Color) {
    Row(Modifier.padding(top = 8.dp, bottom = 4.dp).fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        ColourStrip(at, Modifier.weight(1f), of)
        Text(value, style = LoungeTheme.typography.caption, color = LoungeTheme.colors.dust, textAlign = TextAlign.End, maxLines = 1, modifier = Modifier.width(STRIP_VALUE_WIDTH * LoungeTheme.textScale))
    }
}

private val STRIP_VALUE_WIDTH = 84.dp

/**
 * The two rows a picked colour is set with: its hue, which goes round, and how much colour it has,
 * which stops at each end. [amountAbout] says what the second is of.
 */
@Composable
private fun PickedRows(hue: Int, colour: Int, amountAbout: String, onHue: (Int) -> Unit, onColour: (Int) -> Unit) {
    val percent = remember { java.text.NumberFormat.getPercentInstance() }
    SheetRow(
        icon = null,
        title = stringResource(R.string.own_theme_hue),
        subtitle = stringResource(R.string.own_theme_hue_about),
        subtitleLines = WHOLE,
        onClick = { onHue(1) },
        onCycle = onHue,
        lines = { StripAndValue(hue / 360f, "$hue°") { OwnRoom.sample(it * 360f, 1f) } },
    )
    SheetRow(
        icon = null,
        title = stringResource(R.string.own_theme_strength),
        subtitle = amountAbout,
        subtitleLines = WHOLE,
        onClick = { onColour(1) },
        onCycle = onColour,
        lines = { StripAndValue(colour / 100f, percent.format(colour / 100.0)) { OwnRoom.sample(hue.toFloat(), it) } },
    )
}

/** A room in small: the colour of its walls, lightened to be told apart, with its lamp lit. */
@Composable
private fun RoomSwatch(room: LoungeColors) {
    Box(
        Modifier.size(28.dp).background(room.curtainEdge, RoundedCornerShape(7.dp)).border(1.dp, LoungeTheme.colors.curtainEdge, RoundedCornerShape(7.dp)),
        contentAlignment = Alignment.Center,
    ) {
        Box(Modifier.size(12.dp).background(room.houselight, CircleShape))
    }
}

/**
 * The themes the person has made, then a row that makes another. OK on a theme puts it in use and
 * opens its colours. [returnTo] is the theme focus comes back to.
 */
@Composable
fun OwnThemesSheet(
    themes: List<Prefs.OwnTheme>,
    inUse: String?,
    onOpen: (Prefs.OwnTheme) -> Unit,
    onMake: () -> Unit,
    firstFocus: FocusRequester,
    returnTo: String? = null,
) {
    val colors = LoungeTheme.colors
    val sounds = LoungeTheme.sounds
    val full = themes.size >= Prefs.OwnTheme.MOST
    val focusAt = themes.firstOrNull { it.id == returnTo }?.id ?: themes.firstOrNull { it.id == inUse }?.id ?: themes.firstOrNull()?.id
    SheetHeading(stringResource(R.string.own_themes_title), stringResource(R.string.own_themes_about))
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        themes.forEach { theme ->
            key(theme.id) {
                val room = theme.ownRoom()
                SheetRow(
                    icon = null,
                    leading = { RoomSwatch(room.colors()) },
                    title = theme.name,
                    subtitle = stringResource(R.string.own_themes_row, stringResource(room.walls.word), stringResource(room.lamp.word)),
                    value = if (theme.id == inUse) stringResource(R.string.own_themes_in_use) else null,
                    accent = if (theme.id == inUse) colors.signal else colors.dust,
                    onClick = { sounds?.tick(); onOpen(theme) },
                    focusRequester = firstFocus.takeIf { theme.id == focusAt },
                )
            }
        }
        if (!full) {
            SheetRow(
                icon = LoungeIcons.Theme,
                title = stringResource(R.string.own_themes_make),
                subtitle = stringResource(R.string.own_themes_make_subtitle),
                onClick = { sounds?.tick(); onMake() },
                focusRequester = firstFocus.takeIf { focusAt == null },
            )
        }
    }
    if (full) SheetFootnote(stringResource(R.string.own_themes_full, Prefs.OwnTheme.MOST))
}

/**
 * One of the person's themes: its walls and its lamp, each changed with Left and Right while the
 * home behind the sheet shows the result, then its name and the row that deletes it.
 */
@Composable
fun OwnThemeSheet(
    theme: Prefs.OwnTheme,
    /** Changes the room: what it is given is made of the room as it is kept, which a quick second press finds already changed. */
    onRoom: ((OwnRoom) -> OwnRoom) -> Unit,
    onRename: (String) -> Unit,
    onDelete: () -> Unit,
    firstFocus: FocusRequester,
) {
    val colors = LoungeTheme.colors
    val sounds = LoungeTheme.sounds
    val room = theme.ownRoom()
    val nameFocus = remember { FocusRequester() }
    var confirmDelete by remember { mutableStateOf(false) }
    // A name left empty is not taken, and a new key puts the old one back in the field.
    var refused by remember { mutableIntStateOf(0) }
    fun change(how: (OwnRoom) -> OwnRoom) {
        sounds?.tick()
        onRoom(how)
    }

    SheetHeading(theme.name, stringResource(R.string.own_theme_subtitle))
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        SheetRow(
            icon = null,
            title = stringResource(R.string.own_theme_walls),
            subtitle = stringResource(R.string.own_theme_walls_about),
            subtitleLines = WHOLE,
            value = stringResource(room.walls.word),
            onClick = { change { it.walls(1) } },
            onCycle = { by -> change { it.walls(by) } },
            focusRequester = firstFocus,
        )
        if (room.walls == OwnRoom.Walls.Picked) {
            PickedRows(
                hue = room.wallHue,
                colour = room.wallColour,
                amountAbout = stringResource(R.string.own_theme_strength_about),
                onHue = { by -> change { it.copy(wallHue = (it.wallHue + by * HUE_STEP).mod(360)) } },
                onColour = { by -> change { it.copy(wallColour = (it.wallColour + by * COLOUR_STEP).coerceIn(0, 100)) } },
            )
        }
        // Grey walls have no colour to be faint or rich, and picked ones say how much they have.
        if (room.walls.hue != null) {
            SheetRow(
                icon = null,
                title = stringResource(R.string.own_theme_strength),
                subtitle = stringResource(R.string.own_theme_strength_about),
                subtitleLines = WHOLE,
                value = stringResource(room.strength.word),
                onClick = { change { it.copy(strength = step(it.strength, 1)) } },
                onCycle = { by -> change { it.copy(strength = step(it.strength, by)) } },
            )
        }
        SheetRow(
            icon = null,
            title = stringResource(R.string.own_theme_depth),
            subtitle = stringResource(R.string.own_theme_depth_about),
            subtitleLines = WHOLE,
            value = stringResource(room.depth.word),
            onClick = { change { it.copy(depth = step(it.depth, 1)) } },
            onCycle = { by -> change { it.copy(depth = step(it.depth, by)) } },
        )
        SheetRow(
            icon = null,
            title = stringResource(R.string.own_theme_lamp),
            subtitle = stringResource(R.string.own_theme_lamp_about),
            subtitleLines = WHOLE,
            value = stringResource(room.lamp.word),
            onClick = { change { it.lamp(1) } },
            onCycle = { by -> change { it.lamp(by) } },
        )
        if (room.lamp == OwnRoom.Lamp.Picked) {
            PickedRows(
                hue = room.lampHue,
                colour = room.lampColour,
                amountAbout = stringResource(R.string.own_theme_lamp_amount_about),
                onHue = { by -> change { it.copy(lampHue = (it.lampHue + by * HUE_STEP).mod(360)) } },
                onColour = { by -> change { it.copy(lampColour = (it.lampColour + by * COLOUR_STEP).coerceIn(0, 100)) } },
            )
        }
        SheetRow(
            icon = null,
            title = stringResource(R.string.own_theme_glow),
            subtitle = stringResource(R.string.own_theme_glow_about),
            subtitleLines = WHOLE,
            value = stringResource(room.glow.word),
            onClick = { change { it.copy(glow = step(it.glow, 1)) } },
            onCycle = { by -> change { it.copy(glow = step(it.glow, by)) } },
        )
        Spacer(Modifier.height(8.dp))
        Hairline(Modifier.fillMaxWidth())
        SettingField(
            setting = PluginSettingInfo(
                key = "own-theme-name-${theme.id}-$refused",
                label = stringResource(R.string.own_theme_name_label),
                kind = "text",
                required = true,
                help = null,
                defaultValue = null,
                value = theme.name,
                hasValue = true,
            ),
            focusRequester = nameFocus,
            alsoFocus = null,
            onCommit = { name -> if (name.isNullOrBlank()) refused++ else onRename(name) },
            onToggle = {},
        )
        // A deleted theme cannot be had back, so it asks once more first; moving away takes the question back.
        SheetRow(
            icon = LoungeIcons.Trash,
            title = stringResource(if (confirmDelete) R.string.own_theme_delete_confirm else R.string.own_theme_delete),
            titleColor = if (confirmDelete) colors.ember else colors.limelight,
            modifier = Modifier.onFocusChanged { if (!it.isFocused) confirmDelete = false },
            onClick = {
                if (!confirmDelete) {
                    confirmDelete = true
                } else {
                    sounds?.close()
                    onDelete()
                }
            },
        )
    }
    LaunchedEffect(theme.id) { firstFocus.requestWhenReady() }
}

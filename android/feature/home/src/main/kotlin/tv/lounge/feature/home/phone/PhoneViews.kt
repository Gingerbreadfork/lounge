package tv.lounge.feature.home.phone

import android.content.Context
import androidx.annotation.StringRes
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.coroutines.flow.first
import java.io.IOException
import org.json.JSONArray
import org.json.JSONObject
import tv.lounge.core.CoreClient
import tv.lounge.core.DeviceTier
import tv.lounge.core.LayoutCommand
import tv.lounge.core.PlatformException
import tv.lounge.design.OwnRoom
import tv.lounge.design.R as DesignR
import tv.lounge.design.toArgbInt
import tv.lounge.platform.AppNotification
import tv.lounge.platform.DeviceTierDetector
import tv.lounge.platform.NotificationSource
import tv.lounge.platform.Prefs
import tv.lounge.platform.R as PlatformR
import tv.lounge.feature.home.R
import tv.lounge.feature.home.about.shown
import tv.lounge.feature.home.hasNotificationAccess
import tv.lounge.feature.home.kids.clock
import tv.lounge.feature.home.movingLightPossible
import tv.lounge.feature.home.ownRoom
import tv.lounge.feature.home.visualsFor
import tv.lounge.design.tvSoundEffectsOn
import tv.lounge.feature.home.settings.soundsSilentLine
import tv.lounge.feature.home.settings.threeSounds
import tv.lounge.feature.home.settings.word
import tv.lounge.feature.home.settings.words
import tv.lounge.feature.home.notifications.shownNotifications
import tv.lounge.feature.home.screensaver.ShaderStyle
import tv.lounge.feature.home.screensaver.ShaderStyles
import tv.lounge.feature.home.screensaver.nameIn
import tv.lounge.feature.home.title
import tv.lounge.feature.home.tv.label

/**
 * One of the TV's settings as a paired phone shows it: its words, what it is set to and what it
 * can be set to. [switch] is one that is simply on or off, and [colour] one whose value is any
 * colour, written as #rrggbb.
 */
internal data class PhoneSetting(
    val key: String,
    val title: String,
    val about: String?,
    val value: String,
    val choices: List<Pair<String, String>>,
    val switch: Boolean = false,
    val colour: Boolean = false,
)

/** A group of settings as the phone shows it, with a [note] under its title where one is needed. */
internal data class PhoneGroup(val title: String, val settings: List<PhoneSetting>, val note: String? = null)

/**
 * The TV's settings for a paired phone, in the groups Settings on the TV has them, and setting
 * one. The words come from [context], so they are in the TV's language. What the core keeps is
 * reached through [appsOnly], [setAppsOnly] and [scenes].
 */
class PhoneSettings(
    private val context: Context,
    private val prefs: Prefs,
    private val appsOnly: () -> Boolean,
    private val setAppsOnly: (Boolean) -> Unit,
    private val scenes: () -> List<ShaderStyle>,
    private val clock: () -> Long = android.os.SystemClock::elapsedRealtime,
    /** Whether the TV has TV controls, and so the switch that hides them. */
    private val hasTvControls: () -> Boolean = { false },
    /** Whether the TV can draw the moving light, and so the switch that keeps it in Lite mode. */
    private val movingLight: () -> Boolean = ::movingLightPossible,
    private val tier: () -> DeviceTier = { DeviceTierDetector.detect(context) },
    /** Whether the TV's own system sounds are on, which Sounds follows when set to the same as the TV. */
    private val tvSounds: () -> Boolean = { tvSoundEffectsOn(context) },
) {
    constructor(context: Context, prefs: Prefs, core: CoreClient, hasTvControls: () -> Boolean) :
        this(context, prefs, { core.appsOnly() }, { core.command(LayoutCommand.SetAppsOnly(it)) }, { ShaderStyles.all(context, core) }, hasTvControls = hasTvControls)

    // The core takes a change in its own time, so what was just asked for stands in until it has.
    @Volatile private var asked: Pair<Boolean, Long>? = null

    private fun appsOnlyNow(): Boolean {
        val kept = appsOnly()
        val wanted = asked ?: return kept
        if (kept == wanted.first || clock() - wanted.second > CORE_CATCHES_UP_MS) asked = null
        return if (asked == null) kept else wanted.first
    }

    private fun text(@StringRes id: Int) = context.getString(id)
    private val onOff get() = listOf("true" to text(DesignR.string.common_on), "false" to text(DesignR.string.common_off))

    /** The groups and their settings as they stand now. Reads the store and the core, so call it off the main thread. */
    internal suspend fun groups(): List<PhoneGroup> {
        val now = prefs.exported()
        val ui = prefs.all.first()
        val liteOn = visualsFor(tier(), ui.liteMode).lite
        fun switch(key: String, @StringRes title: Int, @StringRes about: Int?) = PhoneSetting(key, text(title), about?.let(::text), now[key] ?: "false", onOff, switch = true)
        fun choice(key: String, @StringRes title: Int, @StringRes about: Int?, choices: List<Pair<String, String>>) =
            PhoneSetting(key, text(title), about?.let(::text), now[key].orEmpty(), choices)
        val themes = Prefs.Theme.entries.map { it.name to text(it.title) } + ui.ownThemes.map { Prefs.OWN_THEME_MARK + it.id to it.name }
        val own = ui.ownTheme?.ownRoom()
        val backgrounds = listOf(Prefs.STILL_BACKDROP to text(R.string.sheets_background_still)) + scenes().map { it.id to it.nameIn(context.resources) }
        val sizes = listOf("Normal" to text(R.string.sheets_size_normal), "Large" to text(R.string.sheets_size_large), "Largest" to text(R.string.sheets_size_largest))
        val holds = listOf("Short" to text(R.string.sheets_hold_time_short), "Normal" to text(R.string.sheets_hold_time_normal), "Long" to text(R.string.sheets_hold_time_long))
        val volumes = Prefs.SoundVolume.entries.map { it.name to text(it.word()) }
        fun following(@StringRes follows: Int) = listOf(Prefs.AUTOMATIC to text(follows)) + onOff
        return listOfNotNull(
            PhoneGroup(text(R.string.sheets_group_home), listOfNotNull(
                switch(Prefs.KEY_SHOW_STAGE, R.string.sheets_stage_title, R.string.sheets_stage_subtitle),
                if (hasTvControls()) switch(Prefs.KEY_SHOW_TV_CONTROLS, DesignR.string.common_tv_controls, R.string.sheets_tv_controls_subtitle) else null,
                PhoneSetting(APPS_ONLY, text(R.string.sheets_apps_only_title), text(R.string.sheets_apps_only_subtitle), appsOnlyNow().toString(), onOff, switch = true),
                switch(Prefs.KEY_SHOW_MOBILE_APPS, R.string.sheets_phone_apps_title, R.string.sheets_phone_apps_subtitle),
                switch(Prefs.KEY_NOTIFICATIONS, DesignR.string.common_notifications, R.string.sheets_notifications_subtitle),
            )),
            PhoneGroup(text(R.string.sheets_section_look), listOf(
                choice(Prefs.KEY_THEME, R.string.sheets_theme_title, R.string.sheets_theme_subtitle, themes),
                choice(Prefs.KEY_BACKDROP, R.string.sheets_background_title, null, backgrounds),
                choice(Prefs.KEY_TEXT_SIZE, R.string.sheets_text_size_title, R.string.sheets_text_size_subtitle, sizes),
                choice(Prefs.KEY_LARGE_TILES, R.string.sheets_tile_size_title, R.string.sheets_tile_size_subtitle, listOf("false" to sizes[0].second, "true" to sizes[1].second)),
                switch(Prefs.KEY_SHOW_CLOCK, R.string.sheets_clock_title, R.string.sheets_clock_subtitle),
                switch(Prefs.KEY_HOLIDAY_MARKS, R.string.sheets_holiday_title, R.string.sheets_holiday_subtitle),
                choice(Prefs.KEY_LITE_MODE, R.string.sheets_lite_title, R.string.sheets_lite_on, following(R.string.sheets_automatic)),
                choice(Prefs.KEY_REDUCED_MOTION, R.string.sheets_reduce_motion_title, R.string.sheets_reduce_motion_subtitle, following(R.string.sheets_follow_system)),
            )),
            // The person's own theme in use, under its name, with the rows its sheet on the TV has.
            own?.let { room ->
                fun colours(key: String, @StringRes title: Int, @StringRes about: Int, now: Enum<*>, choices: List<Pair<String, Int>>) =
                    PhoneSetting(key, text(title), text(about), now.name, choices.map { (name, word) -> name to text(word) })
                fun picker(key: String, @StringRes about: Int, shown: androidx.compose.ui.graphics.Color) =
                    PhoneSetting(key, text(R.string.own_colour_any), text(about), "#%06x".format(shown.toArgbInt() and 0xFFFFFF), emptyList(), colour = true)
                PhoneGroup(ui.ownTheme?.name.orEmpty(), listOfNotNull(
                    colours(OWN_WALLS, R.string.own_theme_walls, R.string.own_theme_walls_about, room.walls, OwnRoom.Walls.entries.map { it.name to it.word }),
                    if (room.walls == OwnRoom.Walls.Picked) picker(OWN_WALLS_PICK, R.string.own_theme_walls_about, room.wallSample) else null,
                    if (room.walls.hue == null) null else colours(OWN_STRENGTH, R.string.own_theme_strength, R.string.own_theme_strength_about, room.strength, OwnRoom.Strength.entries.map { it.name to it.word }),
                    colours(OWN_DEPTH, R.string.own_theme_depth, R.string.own_theme_depth_about, room.depth, OwnRoom.Depth.entries.map { it.name to it.word }),
                    colours(OWN_LAMP, R.string.own_theme_lamp, R.string.own_theme_lamp_about, room.lamp, OwnRoom.Lamp.entries.map { it.name to it.word }),
                    if (room.lamp == OwnRoom.Lamp.Picked) picker(OWN_LAMP_PICK, R.string.own_theme_lamp_about, room.lampSample) else null,
                    colours(OWN_GLOW, R.string.own_theme_glow, R.string.own_theme_glow_about, room.glow, OwnRoom.Glow.entries.map { it.name to it.word }),
                ))
            },
            // What Lite mode leaves out, under the TV sheet's own label, and while it is off a line saying they wait for it.
            PhoneGroup(
                text(R.string.sheets_lite_group),
                Prefs.LiteKeep.entries.filter { it != Prefs.LiteKeep.MovingLight || movingLight() }.map { keep ->
                    keep.words().let { (title, about) -> switch(keep.key, title, about) }
                },
                note = if (liteOn) null else text(R.string.sheets_lite_while_off),
            ),
            PhoneGroup(text(R.string.sheets_section_remote), listOf(
                choice(Prefs.KEY_HOLD_TIME, R.string.sheets_hold_time_title, R.string.sheets_hold_time_subtitle, holds),
                switch(Prefs.KEY_HOLD_HINTS, R.string.sheets_hold_hint_title, R.string.sheets_hold_hint_subtitle),
            )),
            // The Sounds sheet's rows under its title, and while its three sounds are silent a line saying why.
            PhoneGroup(
                text(R.string.sheets_sounds_title),
                listOf(
                    choice(Prefs.KEY_SOUNDS, R.string.sheets_sounds_title, R.string.sheets_sounds_subtitle, following(R.string.sheets_sounds_same_as_tv)),
                    choice(Prefs.KEY_SOUNDS_VOLUME, R.string.sheets_sounds_volume_title, R.string.sheets_sounds_volume_about, volumes),
                ) +
                    threeSounds.map { sound -> sound.words().let { (title, about) -> switch(sound.key, title, about) } },
                note = soundsSilentLine(ui.sounds, ui.sounds != null || tvSounds())?.let(::text),
            ),
            // The chime, under its own label as on the TV, since Sounds does not quiet it.
            PhoneGroup(
                text(R.string.sheets_sounds_pop_ups_group),
                Prefs.Sound.PopUps.words().let { (title, about) -> listOf(switch(Prefs.Sound.PopUps.key, title, about)) },
            ),
        )
    }

    /** The groups as JSON for the phone. */
    suspend fun json(): String = JSONObject().put(
        "groups",
        JSONArray(
            groups().map { (title, settings, note) ->
                JSONObject().put("title", title).put("note", note ?: JSONObject.NULL).put(
                    "settings",
                    JSONArray(
                        settings.map { s ->
                            JSONObject().put("key", s.key).put("title", s.title).put("about", s.about ?: JSONObject.NULL).put("value", s.value).put("switch", s.switch).put("colour", s.colour)
                                .put("choices", JSONArray(s.choices.map { (value, label) -> JSONObject().put("value", value).put("label", label) }))
                        },
                    ),
                )
            },
        ),
    ).toString()

    /** Sets [key] to [value] when both are among what [groups] offers. Anything else is refused in a sentence. */
    suspend fun set(key: String, value: String) {
        val setting = groups().flatMap { it.settings }.firstOrNull { it.key == key }
        val offered = setting != null && if (setting.colour) HEX_COLOUR.matches(value) else setting.choices.any { it.first == value }
        if (!offered) throw PlatformException.Failed(text(R.string.phone_views_no_setting))
        when (key) {
            APPS_ONLY -> {
                asked = (value == "true") to clock()
                setAppsOnly(value == "true")
            }
            OWN_WALLS, OWN_STRENGTH, OWN_DEPTH, OWN_LAMP, OWN_GLOW, OWN_WALLS_PICK, OWN_LAMP_PICK -> {
                val theme = prefs.all.first().ownTheme ?: throw PlatformException.Failed(text(R.string.phone_views_no_setting))
                // The one part is changed in the theme as it is kept, so a change made on the TV at the same moment stays.
                val saved = prefs.changeOwnTheme(theme.id) { kept ->
                    val room = kept.ownRoom()
                    val changed = when (key) {
                        OWN_WALLS -> OwnRoom.Walls.valueOf(value).let { if (it == OwnRoom.Walls.Picked) room.pickingWalls() else room.copy(walls = it) }
                        // A grey has no hue of its own, so the one there was stays.
                        OWN_WALLS_PICK -> OwnRoom.picked(value.drop(1).toInt(16)).let { (hue, colour) -> room.copy(walls = OwnRoom.Walls.Picked, wallHue = if (colour == 0) room.wallHue else hue, wallColour = colour) }
                        OWN_LAMP_PICK -> OwnRoom.picked(value.drop(1).toInt(16)).let { (hue, colour) -> room.copy(lamp = OwnRoom.Lamp.Picked, lampHue = if (colour == 0) room.lampHue else hue, lampColour = colour) }
                        OWN_STRENGTH -> room.copy(strength = OwnRoom.Strength.valueOf(value))
                        OWN_DEPTH -> room.copy(depth = OwnRoom.Depth.valueOf(value))
                        OWN_LAMP -> OwnRoom.Lamp.valueOf(value).let { if (it == OwnRoom.Lamp.Picked) room.pickingLamp() else room.copy(lamp = it) }
                        else -> room.copy(glow = OwnRoom.Glow.valueOf(value))
                    }
                    kept.copy(room = changed.spec)
                }
                if (!saved) throw notSaved()
            }
            // Turned on again, the hint is owed in full, as it is from the TV.
            Prefs.KEY_HOLD_HINTS -> if (!prefs.setHoldHints(value == "true")) throw notSaved()
            else -> try {
                prefs.restore(mapOf(key to value))
            } catch (e: IOException) {
                throw notSaved()
            }
        }
    }

    private fun notSaved() = PlatformException.Failed(text(PlatformR.string.android_platform_settings_not_saved))

    private companion object {
        /** Kept by the core with the layout, and not with the settings a backup names. */
        const val APPS_ONLY = "apps_only"

        // The parts of the person's own theme in use, which a backup carries as one word.
        const val OWN_WALLS = "own_walls"
        const val OWN_STRENGTH = "own_strength"
        const val OWN_DEPTH = "own_depth"
        const val OWN_LAMP = "own_lamp"
        const val OWN_GLOW = "own_glow"
        const val OWN_WALLS_PICK = "own_walls_pick"
        const val OWN_LAMP_PICK = "own_lamp_pick"
        val HEX_COLOUR = Regex("#[0-9a-fA-F]{6}")

        /** How long a change asked of the core may take to show in what it reports. */
        const val CORE_CATCHES_UP_MS = 5_000L
    }
}

/**
 * The TV's notifications for a paired phone, as the TV's own panel has them, and dismissing them.
 * While the TV may not read notifications, or has them turned off, the phone is shown none.
 */
class PhoneNotifications(
    private val context: Context,
    private val prefs: Prefs,
    private val source: NotificationSource,
    private val allowed: () -> Boolean = { hasNotificationAccess(context) },
) {
    private suspend fun shown(): List<AppNotification> = if (allowed()) shownNotifications(source.posted.value, prefs.notifications.first()).list else emptyList()

    /** Whether the TV reads notifications at all, and the ones it shows, newest first. */
    suspend fun json(): String = JSONObject()
        .put("on", allowed() && prefs.notifications.first().shown)
        .put(
            "list",
            JSONArray(
                shown().map { n ->
                    JSONObject().put("key", n.key).put("app", n.app).put("title", n.title).put("text", n.text).put("postedAt", n.postedAt).put("dismissible", n.dismissible)
                },
            ),
        ).toString()

    /** Dismisses the one with [key], or with none every one that can be. One the TV does not show is left alone. */
    suspend fun dismiss(key: String?) {
        val keys = shown().filter { it.dismissible && (key == null || it.key == key) }.map { it.key }
        if (key != null && keys.isEmpty()) throw PlatformException.Failed(context.getString(R.string.phone_views_no_notification))
        // The source keeps its list on the main thread, and the phone's word comes on another.
        if (keys.isNotEmpty()) withContext(Dispatchers.Main.immediate) { source.dismiss(keys) }
    }
}

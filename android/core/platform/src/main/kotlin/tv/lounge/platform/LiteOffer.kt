package tv.lounge.platform

import androidx.profileinstaller.ProfileVerifier.CompilationStatus

/**
 * When the home offers Lite mode: on a TV whose frames after a key press have been slow on
 * several days, while Lite mode is left on Automatic and is off, and never once answered.
 */
object LiteOffer {
    /** The notice's id in the core, and the action its OK sends. */
    const val NOTICE = "notice:lite"
    const val ACTION = "control:lite"

    /** A frame is slow when it takes more than this many refresh intervals. */
    const val SLOW_INTERVALS = 2
    /** Frames count for this long after a key press. */
    const val AFTER_KEY_NS = 1_000_000_000L
    /** Nothing counts this soon after the process starts, while it is still loading. */
    const val AFTER_START_NS = 10_000_000_000L
    /** Nothing counts this soon after Lounge comes back to the front. */
    const val AFTER_RETURN_NS = 3_000_000_000L
    /** Nothing counts this soon after the TV itself starts, while it is busy starting everything else. */
    const val AFTER_BOOT_NS = 5 * 60_000_000_000L
    /**
     * Nothing counts until this long after Lounge was installed or updated, or the TV's system
     * changed, which can leave Lounge uncompiled until Android catches up while the TV is idle.
     */
    const val SETTLE_MS = 3 * 24 * 60 * 60_000L
    /** While Lounge stays in front, what was counted is saved no more often than this. */
    const val SAVE_EVERY_NS = 30 * 60_000_000_000L
    /** A day needs this many counted frames to say anything. */
    const val DAY_FRAMES = 200
    /** A day is slow when at least one in this many of its frames was slow. */
    const val SLOW_ONE_IN = 4
    /** Slow days within [WINDOW_DAYS] that bring the offer. */
    const val SLOW_DAYS = 3
    /** How many days, today among them, are kept and looked at. */
    const val WINDOW_DAYS = 14

    /** One day's frames on this TV, by its day since the epoch. */
    data class Day(val day: Long, val frames: Int, val slow: Int)

    /**
     * From when frames count, on the clock frame timings use: once the process has loaded,
     * Lounge has settled back in front, and the TV has finished starting. [nowNs] is that clock
     * now and [sinceBootNs] how long the TV has been on.
     */
    fun countsFrom(startedNs: Long, frontNs: Long, nowNs: Long, sinceBootNs: Long): Long =
        maxOf(startedNs + AFTER_START_NS, frontNs + AFTER_RETURN_NS, nowNs + AFTER_BOOT_NS - sinceBootNs)

    /** Whether a frame drawn at [frameNs] counts: within a second of the last key press, and not before [fromNs]. */
    fun counted(frameNs: Long, keyNs: Long?, fromNs: Long): Boolean =
        keyNs != null && frameNs >= keyNs && frameNs - keyNs <= AFTER_KEY_NS && frameNs >= fromNs

    /** Whether a frame that took [durationNs] is slow on a screen that refreshes every [intervalNs]. */
    fun slow(durationNs: Long, intervalNs: Long): Boolean = durationNs > SLOW_INTERVALS * intervalNs

    /** Whether what is counted is saved now, while Lounge stays in front, the last save having been at [savedNs]. */
    fun saveDue(nowNs: Long, savedNs: Long): Boolean = nowNs - savedNs >= SAVE_EVERY_NS

    /**
     * Whether Android has compiled Lounge with its profile, from what [androidx.profileinstaller.ProfileVerifier]
     * found. Uncompiled code draws far slower, and where it cannot be told, as on Android 11, it counts as not compiled.
     */
    fun compiled(resultCode: Int, hasReferenceProfile: Boolean): Boolean =
        hasReferenceProfile && (resultCode == CompilationStatus.RESULT_CODE_COMPILED_WITH_PROFILE ||
            resultCode == CompilationStatus.RESULT_CODE_COMPILED_WITH_PROFILE_NON_MATCHING)

    fun slowDay(day: Day): Boolean = day.frames >= DAY_FRAMES && day.slow * SLOW_ONE_IN >= day.frames

    /** What days are counted under: this install of Lounge on this build of the TV's system. */
    fun epoch(installedMs: Long, fingerprint: String): String = "$installedMs|$fingerprint"

    /** The days kept for [keptFor], or none once Lounge or the system has changed since. */
    fun kept(days: List<Day>, keptFor: String?, epoch: String): List<Day> = if (keptFor == epoch) days else emptyList()

    /** When the system [fingerprint] was first seen: as noted while it is the one noted, or [nowMs] for a new one. */
    fun firstSeen(notedFingerprint: String?, notedAtMs: Long?, fingerprint: String, nowMs: Long): Long =
        if (notedFingerprint == fingerprint && notedAtMs != null) notedAtMs else nowMs

    /** Whether Lounge and the system have been as they are long enough for frames to count. */
    fun settled(nowMs: Long, installedMs: Long, systemSeenMs: Long): Boolean = nowMs - maxOf(installedMs, systemSeenMs) >= SETTLE_MS

    /** [days] with [frames] and [slow] added to [today], keeping only the days still looked at. */
    fun added(days: List<Day>, today: Long, frames: Int, slow: Int): List<Day> {
        val old = days.firstOrNull { it.day == today }
        val day = Day(today, (old?.frames ?: 0) + frames, (old?.slow ?: 0) + slow)
        return (days.filter { it.day != today } + day).filter { inWindow(it.day, today) }.sortedBy { it.day }
    }

    /** Whether the person has answered: noted when it was given, Lite mode set either way, or the notice dismissed in the core. */
    fun answered(noted: Boolean, setting: Boolean?, dismissed: Boolean): Boolean = noted || setting != null || dismissed

    /** Whether frames are worth watching: the offer could still come, and Lounge runs compiled and settled. */
    fun watching(setting: Boolean?, autoLite: Boolean, answered: Boolean, compiled: Boolean, settled: Boolean): Boolean =
        compiled && settled && offerable(setting, autoLite, answered)

    /** Whether the notice shows today. [autoLite] is whether Automatic has Lite mode on for this TV. */
    fun due(days: List<Day>, today: Long, setting: Boolean?, autoLite: Boolean, answered: Boolean): Boolean =
        offerable(setting, autoLite, answered) && days.count { inWindow(it.day, today) && slowDay(it) } >= SLOW_DAYS

    private fun offerable(setting: Boolean?, autoLite: Boolean, answered: Boolean): Boolean = !answered && setting == null && !autoLite

    private fun inWindow(day: Long, today: Long): Boolean = day <= today && today - day < WINDOW_DAYS

    /** [days] as kept in this TV's store. */
    fun written(days: List<Day>): String = days.joinToString(";") { "${it.day}:${it.frames}:${it.slow}" }

    /** The days kept in [text]; anything unreadable is passed over. */
    fun read(text: String?): List<Day> = text.orEmpty().split(';').mapNotNull { part ->
        val (day, frames, slow) = part.split(':').takeIf { it.size == 3 } ?: return@mapNotNull null
        Day(day.toLongOrNull() ?: return@mapNotNull null, frames.toIntOrNull() ?: return@mapNotNull null, slow.toIntOrNull() ?: return@mapNotNull null)
    }
}

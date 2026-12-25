package tv.lounge.platform

import java.time.Instant
import java.time.ZoneId
import java.time.ZoneOffset
import tv.lounge.core.ZoneChange
import tv.lounge.core.ZoneClock

/** The most changes of one zone's clock that are looked through. A zone with more is not answered for. */
internal const val MOST_ZONE_CHANGES = 512

/** The names of the time zones Android's data has, read once. */
private val knownZones: Set<String> by lazy { ZoneId.getAvailableZoneIds() }

/** The three-letter names that are the time zone database's own. */
private val databaseAbbreviations = setOf("EST", "MST", "HST")

/**
 * Whether [zone] is among [known] and is a name of the time zone database. Android's data also
 * has three-letter names of its own, such as BST for Dhaka, and names that open with SystemV.
 */
internal fun isDatabaseName(zone: String, known: Set<String>): Boolean =
    zone in known && !zone.startsWith("SystemV/") && zone != "Etc/Unknown" &&
        (zone !in ZoneId.SHORT_IDS || zone in databaseAbbreviations)

private fun minutes(offset: ZoneOffset): Int = Math.floorDiv(offset.totalSeconds, 60)

/**
 * How the clock of the zone the time zone database calls [zone] runs from [fromMs] to [untilMs],
 * both in epoch milliseconds: its minutes from UTC at the start, then each change. Nothing for
 * any other name, which leaves out offsets written as zones, such as `UTC+5`.
 */
internal fun zoneClockOf(zone: String, fromMs: Long, untilMs: Long): ZoneClock? {
    if (!isDatabaseName(zone, knownZones)) return null
    val rules = ZoneId.of(zone).rules
    val from = Instant.ofEpochMilli(fromMs)
    val first = minutes(rules.getOffset(from))
    val changes = ArrayList<ZoneChange>()
    var last = first
    var seen = 0
    var change = rules.nextTransition(from)
    while (change != null && change.instant.toEpochMilli() <= untilMs) {
        seen += 1
        if (seen > MOST_ZONE_CHANGES) return null
        // A change of seconds alone leaves the minutes as they were.
        val now = minutes(change.offsetAfter)
        if (now != last) {
            changes += ZoneChange(change.instant.toEpochMilli(), now)
            last = now
        }
        change = rules.nextTransition(change.instant)
    }
    return ZoneClock(first, changes)
}

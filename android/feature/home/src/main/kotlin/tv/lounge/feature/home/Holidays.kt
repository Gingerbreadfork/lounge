package tv.lounge.feature.home

import android.icu.util.Calendar
import android.icu.util.ChineseCalendar
import android.icu.util.TimeZone
import androidx.annotation.DrawableRes
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.Composable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.layout
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import kotlinx.coroutines.delay
import tv.lounge.design.R as DesignR
import java.time.Duration
import java.time.Instant
import java.time.LocalDate
import java.time.Month
import java.time.ZoneId
import java.time.ZonedDateTime
import kotlin.math.floor
import kotlin.math.roundToInt
import kotlin.math.sin
import tv.lounge.feature.home.search.plain

/**
 * A day the sofa dresses for (DESIGN.md §5.x), with the mark it wears in the top bar and the
 * larger one on the About page. Each picture is the sofa with sky above it for what the day
 * brings, so it is taller than the plain mark and the sofa in it sits at the bottom.
 */
internal enum class Holiday(@DrawableRes val mark: Int, @DrawableRes val large: Int) {
    NewYear(DesignR.drawable.mark_holiday_new_year, DesignR.drawable.mark_holiday_new_year_large),
    LunarNewYear(DesignR.drawable.mark_holiday_lunar_new_year, DesignR.drawable.mark_holiday_lunar_new_year_large),
    Valentines(DesignR.drawable.mark_holiday_valentines, DesignR.drawable.mark_holiday_valentines_large),
    Easter(DesignR.drawable.mark_holiday_easter, DesignR.drawable.mark_holiday_easter_large),
    Halloween(DesignR.drawable.mark_holiday_halloween, DesignR.drawable.mark_holiday_halloween_large),
    Diwali(DesignR.drawable.mark_holiday_diwali, DesignR.drawable.mark_holiday_diwali_large),
    Christmas(DesignR.drawable.mark_holiday_christmas, DesignR.drawable.mark_holiday_christmas_large),
}

/**
 * The holiday that falls on [date], if any: New Year's Eve and Day, Lunar New Year's Day,
 * Valentine's Day, Easter Sunday, Halloween, Diwali, and the week that ends on Christmas Day. [lunarNewYear]
 * gives the day the lunar year begins in a year, and null where that cannot be worked out.
 */
internal fun holidayOn(date: LocalDate, lunarNewYear: (Int) -> LocalDate? = ::lunarNewYear): Holiday? = when {
    date.month == Month.DECEMBER && date.dayOfMonth == 31 -> Holiday.NewYear
    date.month == Month.JANUARY && date.dayOfMonth == 1 -> Holiday.NewYear
    date.month <= Month.FEBRUARY && lunarNewYear(date.year) == date -> Holiday.LunarNewYear
    date.month == Month.FEBRUARY && date.dayOfMonth == 14 -> Holiday.Valentines
    (date.month == Month.MARCH || date.month == Month.APRIL) && easterSunday(date.year) == date -> Holiday.Easter
    date.month == Month.OCTOBER && date.dayOfMonth == 31 -> Holiday.Halloween
    (date.month == Month.OCTOBER || date.month == Month.NOVEMBER) && diwali(date.year) == date -> Holiday.Diwali
    date.month == Month.DECEMBER && date.dayOfMonth in 19..25 -> Holiday.Christmas
    else -> null
}

/** Easter Sunday of a year in the Gregorian calendar, as the Western churches keep it. */
internal fun easterSunday(year: Int): LocalDate {
    val a = year % 19
    val b = year / 100
    val c = year % 100
    val d = b / 4
    val e = b % 4
    val f = (b + 8) / 25
    val g = (b - f + 1) / 3
    val h = (19 * a + b - d - g + 15) % 30
    val i = c / 4
    val k = c % 4
    val l = (32 + 2 * e + 2 * i - h - k) % 7
    val m = (a + 11 * h + 22 * l) / 451
    val month = (h + l - 7 * m + 114) / 31
    val day = (h + l - 7 * m + 114) % 31 + 1
    return LocalDate.of(year, month, day)
}

/**
 * The first day of the lunar year that begins in [year]. The years listed are as the calendar's
 * keepers publish them. Any other year is worked out, which can be a day off when the new moon
 * falls close to midnight in China.
 */
internal fun lunarNewYear(year: Int): LocalDate? = LUNAR_NEW_YEARS[year]?.let { (month, day) -> LocalDate.of(year, month, day) } ?: reckonedLunarNewYear(year)

/** The lunar year's first day as the Chinese calendar on this TV reckons it, in China's own time zone. */
internal fun reckonedLunarNewYear(year: Int): LocalDate? = runCatching {
    val lunar = ChineseCalendar(TimeZone.getTimeZone(CHINA))
    lunar.clear()
    // The calendar counts its years from 2637 BC.
    lunar.set(Calendar.EXTENDED_YEAR, year + 2637)
    lunar.set(Calendar.MONTH, 0)
    lunar.set(ChineseCalendar.IS_LEAP_MONTH, 0)
    lunar.set(Calendar.DAY_OF_MONTH, 1)
    Instant.ofEpochMilli(lunar.timeInMillis).atZone(ZoneId.of(CHINA)).toLocalDate()
}.getOrNull()

/** The month and day the lunar year begins, by year. */
internal val LUNAR_NEW_YEARS: Map<Int, Pair<Int, Int>> = mapOf(
    2025 to (1 to 29), 2026 to (2 to 17), 2027 to (2 to 6), 2028 to (1 to 26), 2029 to (2 to 13), 2030 to (2 to 3),
    2031 to (1 to 23), 2032 to (2 to 11), 2033 to (1 to 31), 2034 to (2 to 19), 2035 to (2 to 8), 2036 to (1 to 28),
    2037 to (2 to 15), 2038 to (2 to 4), 2039 to (1 to 24), 2040 to (2 to 12), 2041 to (2 to 1), 2042 to (1 to 22),
    2043 to (2 to 10), 2044 to (1 to 30), 2045 to (2 to 17), 2046 to (2 to 6), 2047 to (1 to 26), 2048 to (2 to 14),
    2049 to (2 to 2), 2050 to (1 to 23),
)

private const val CHINA = "Asia/Shanghai"

/**
 * The day of Diwali's main evening in [year], as it is kept in India: the evening the moon is
 * dark at the end of the month of Ashvin, which is the new moon that comes while the sun is in
 * the sign of Libra as the Indian calendar counts the signs. A new moon within an hour or so
 * of sunset is kept on either day in different places, and this takes the one most of India does.
 */
internal fun diwali(year: Int): LocalDate? {
    val first = floor((year - 2000) * 12.3685).toInt() - 2
    for (lunation in first until first + 18) {
        val day = newMoon(lunation)
        // Days counted from the start of 1970, less the minute and a bit the clock runs behind the sky.
        val at = Instant.ofEpochMilli(((day - 2440587.5) * 86_400_000.0).toLong() - 75_000L).atZone(ZoneId.of(INDIA))
        if (at.year != year) continue
        // The signs of the Indian calendar lie behind the seasons' by an angle that grows each year.
        val behind = 23.853 + (year - 2000) * 0.013969
        val sign = (sunLongitude(day) - behind).mod(360.0)
        if (sign < 180.0 || sign >= 210.0) continue
        // The dark moon ends at this moment. Past early evening its night is that day's, and
        // otherwise it was the night before.
        val evening = at.hour + at.minute / 60.0 >= 18.5
        return if (evening) at.toLocalDate() else at.toLocalDate().minusDays(1)
    }
    return null
}

private const val INDIA = "Asia/Kolkata"

/** The moment of a new moon as a Julian day, by its number counted from the first new moon of 2000. It is right to within a few minutes. */
internal fun newMoon(lunation: Int): Double {
    val k = lunation.toDouble()
    val t = k / 1236.85
    val mean = 2451550.09766 + 29.530588861 * k + 0.00015437 * t * t - 0.000000150 * t * t * t + 0.00000000073 * t * t * t * t
    val sun = Math.toRadians(2.5534 + 29.10535670 * k - 0.0000014 * t * t - 0.00000011 * t * t * t)
    val moon = Math.toRadians(201.5643 + 385.81693528 * k + 0.0107582 * t * t + 0.00001238 * t * t * t - 0.000000058 * t * t * t * t)
    val f = Math.toRadians(160.7108 + 390.67050284 * k - 0.0016118 * t * t - 0.00000227 * t * t * t + 0.000000011 * t * t * t * t)
    val node = Math.toRadians(124.7746 - 1.56375588 * k + 0.0020672 * t * t + 0.00000215 * t * t * t)
    val e = 1 - 0.002516 * t - 0.0000074 * t * t
    return mean +
        -0.40720 * sin(moon) + 0.17241 * e * sin(sun) + 0.01608 * sin(2 * moon) + 0.01039 * sin(2 * f) +
        0.00739 * e * sin(moon - sun) - 0.00514 * e * sin(moon + sun) + 0.00208 * e * e * sin(2 * sun) -
        0.00111 * sin(moon - 2 * f) - 0.00057 * sin(moon + 2 * f) + 0.00056 * e * sin(2 * moon + sun) -
        0.00042 * sin(3 * moon) + 0.00042 * e * sin(sun + 2 * f) + 0.00038 * e * sin(sun - 2 * f) -
        0.00024 * e * sin(2 * moon - sun) - 0.00017 * sin(node) - 0.00007 * sin(moon + 2 * sun) +
        0.00004 * sin(2 * moon - 2 * f) + 0.00004 * sin(3 * sun) + 0.00003 * sin(moon + sun - 2 * f) +
        0.00003 * sin(2 * moon + 2 * f) - 0.00003 * sin(moon + sun + 2 * f) + 0.00003 * sin(moon - sun + 2 * f) -
        0.00002 * sin(moon - sun - 2 * f) - 0.00002 * sin(3 * moon + sun) + 0.00002 * sin(4 * moon)
}

/** Where the sun stands along its path at a Julian day, in degrees from the March equinox. */
private fun sunLongitude(day: Double): Double {
    val d = day - 2451545.0
    val anomaly = Math.toRadians((357.529 + 0.98560028 * d).mod(360.0))
    return (280.459 + 0.98564736 * d + 1.915 * sin(anomaly) + 0.020 * sin(2 * anomaly)).mod(360.0)
}

/** Whether the mark dresses for holidays, as the person has set it. */
val LocalHolidayMarks = compositionLocalOf { true }

/** Today's holiday while holiday marks are [on], looked for again when the day turns. */
@Composable
internal fun rememberHoliday(on: Boolean): Holiday? {
    val today by produceState(LocalDate.now()) {
        while (true) {
            val now = ZonedDateTime.now()
            val midnight = now.toLocalDate().plusDays(1).atStartOfDay(now.zone)
            // Never longer than an hour, so a clock or a time zone set meanwhile is followed.
            delay(Duration.between(now, midnight).toMillis().coerceIn(1_000L, 3_600_000L))
            value = LocalDate.now()
        }
    }
    return remember(today, on) { if (on) holidayOn(today) else null }
}

/**
 * The sofa [width] wide, dressed for [holiday] when there is one. It takes the room of the plain
 * sofa either way: what a holiday adds above the sofa is drawn over whatever is above the mark.
 */
@Composable
internal fun SofaMark(width: Dp, large: Boolean, holiday: Holiday?, modifier: Modifier = Modifier, kids: Boolean = false) {
    val plain = painterResource(if (large) DesignR.drawable.mark_sofa_large else DesignR.drawable.mark_sofa)
    if (holiday == null && !kids) {
        Image(plain, contentDescription = null, modifier = modifier.width(width))
        return
    }
    // In Kids mode a teddy bear sits on the sofa whatever the day, so the mode shows at a glance.
    val dressed = painterResource(
        when {
            kids -> DesignR.drawable.mark_kids
            large -> holiday!!.large
            else -> holiday!!.mark
        },
    )
    Image(
        dressed,
        contentDescription = null,
        modifier = modifier.layout { measurable, _ ->
            val w = width.roundToPx()
            val sofa = (w * plain.intrinsicSize.height / plain.intrinsicSize.width).roundToInt()
            val whole = (w * dressed.intrinsicSize.height / dressed.intrinsicSize.width).roundToInt()
            val placed = measurable.measure(Constraints.fixed(w, whole))
            layout(w, sofa) { placed.place(0, sofa - whole) }
        },
    )
}

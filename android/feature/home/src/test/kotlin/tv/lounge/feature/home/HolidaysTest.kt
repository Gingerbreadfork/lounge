package tv.lounge.feature.home

import androidx.compose.foundation.layout.Column
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import tv.lounge.design.LoungeTheme
import java.time.LocalDate
import tv.lounge.feature.home.search.plain

/** The days the sofa dresses for, the two that move from year to year, and the room the dressed sofa takes. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1920dp-h1080dp-land-mdpi")
class HolidaysTest {
    @get:Rule val rule = createComposeRule()

    @Test
    fun aDressedSofaTakesTheRoomOfThePlainOne() {
        rule.setContent {
            LoungeTheme {
                Column {
                    SofaMark(56.dp, large = false, holiday = null, modifier = Modifier.testTag("plain"))
                    for (holiday in Holiday.entries) SofaMark(56.dp, large = false, holiday = holiday, modifier = Modifier.testTag(holiday.name))
                    SofaMark(168.dp, large = true, holiday = null, modifier = Modifier.testTag("plain large"))
                    SofaMark(168.dp, large = true, holiday = Holiday.NewYear, modifier = Modifier.testTag("dressed large"))
                }
            }
        }
        val plain = rule.onNodeWithTag("plain").fetchSemanticsNode().size
        assertEquals(56, plain.width)
        // What a holiday adds is drawn above the sofa and takes no room, so nothing beside the mark moves.
        for (holiday in Holiday.entries) assertEquals(holiday.name, plain, rule.onNodeWithTag(holiday.name).fetchSemanticsNode().size)
        assertEquals(rule.onNodeWithTag("plain large").fetchSemanticsNode().size, rule.onNodeWithTag("dressed large").fetchSemanticsNode().size)
    }

    @Test
    fun eachHolidayFallsOnItsOwnDaysAndNoOther() {
        val days = mapOf(
            "2026-12-31" to Holiday.NewYear,
            "2027-01-01" to Holiday.NewYear,
            "2027-02-06" to Holiday.LunarNewYear,
            "2027-02-14" to Holiday.Valentines,
            "2027-03-28" to Holiday.Easter,
            "2027-10-29" to Holiday.Diwali,
            "2027-10-31" to Holiday.Halloween,
        ) + (19..25).associate { "2027-12-$it" to Holiday.Christmas }
        for ((day, holiday) in days) assertEquals(day, holiday, holidayOn(LocalDate.parse(day)))
        for (day in listOf("2026-12-03", "2026-12-30", "2027-01-02", "2027-02-05", "2027-02-07", "2027-02-13", "2027-03-27", "2027-03-29", "2027-10-28", "2027-10-30", "2027-11-01", "2027-12-18", "2027-12-26")) {
            assertNull(day, holidayOn(LocalDate.parse(day)))
        }
        // Over a whole year fourteen days are dressed for, New Year's two at either end of it.
        assertEquals(14, (0 until 365).count { holidayOn(LocalDate.of(2027, 1, 1).plusDays(it.toLong())) != null })
    }

    @Test
    fun easterIsFoundForAnyYear() {
        val known = listOf("2024-03-31", "2025-04-20", "2026-04-05", "2027-03-28", "2028-04-16", "2029-04-01", "2030-04-21", "2038-04-25", "2285-03-22")
        for (day in known) assertEquals(LocalDate.parse(day), easterSunday(day.take(4).toInt()))
    }

    @Test
    fun theLunarYearBeginsOnTheDayTheCalendarSays() {
        val known = listOf("2025-01-29", "2026-02-17", "2027-02-06", "2028-01-26", "2029-02-13", "2030-02-03", "2031-01-23", "2032-02-11", "2033-01-31", "2034-02-19", "2035-02-08")
        for (day in known) assertEquals(LocalDate.parse(day), lunarNewYear(day.take(4).toInt()))
        // The list and the reckoning check each other: they agree, or differ by the one day a
        // new moon near midnight can cost the reckoning.
        val apart = LUNAR_NEW_YEARS.keys.associateWith { year -> java.time.temporal.ChronoUnit.DAYS.between(lunarNewYear(year), reckonedLunarNewYear(year)) }
        assertTrue(apart.toString(), apart.values.all { it in -1L..1L })
        assertTrue(apart.toString(), apart.values.count { it != 0L } <= 3)
        // A year past the list is still found, late in January or in February.
        val later = lunarNewYear(2060)!!
        assertTrue(later.toString(), later.isAfter(LocalDate.of(2060, 1, 20)) && later.isBefore(LocalDate.of(2060, 2, 21)))
    }

    @Test
    fun diwaliFallsOnTheEveningOfItsNewMoon() {
        // As India has kept it, and as its calendar gives the years to come.
        val known = listOf(
            "2010-11-05", "2011-10-26", "2012-11-13", "2014-10-23", "2015-11-11", "2016-10-30", "2017-10-19", "2018-11-07", "2019-10-27", "2020-11-14",
            "2021-11-04", "2022-10-24", "2023-11-12", "2024-10-31", "2025-10-20", "2026-11-08", "2027-10-29", "2028-10-17", "2029-11-05", "2030-10-26", "2031-11-14",
        )
        for (day in known) assertEquals(LocalDate.parse(day), diwali(day.take(4).toInt()))
        // A year with a month added before it, as 2020 had, keeps it a month later than the moon alone would say.
        assertEquals(LocalDate.parse("2039-11-15"), diwali(2039))
        // Every year has one, between the middle of October and the middle of November.
        for (year in 2000..2100) {
            val day = diwali(year)!!
            assertTrue(day.toString(), day.isAfter(LocalDate.of(year, 10, 14)) && day.isBefore(LocalDate.of(year, 11, 17)))
        }
        // The new moons it rests on are the sky's own, to the minute.
        val seen = java.time.Instant.ofEpochMilli(((newMoon(319) - 2440587.5) * 86_400_000.0).toLong() - 75_000L)
        assertEquals("2025-10-21T12:25", seen.toString().take(16))
    }

    @Test
    fun aLunarYearThatCannotBeWorkedOutLeavesTheOtherDaysAsTheyAre() {
        val unknown: (Int) -> LocalDate? = { null }
        assertNull(holidayOn(LocalDate.parse("2027-02-06"), unknown))
        assertEquals(Holiday.Valentines, holidayOn(LocalDate.parse("2027-02-14"), unknown))
        // In a year when the two meet, the lunar year's first day is the one shown.
        assertEquals(Holiday.LunarNewYear, holidayOn(LocalDate.parse("2048-02-14")) { LocalDate.parse("2048-02-14") })
    }
}

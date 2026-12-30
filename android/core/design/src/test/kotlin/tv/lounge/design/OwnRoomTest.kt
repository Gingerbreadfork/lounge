package tv.lounge.design

import androidx.compose.ui.graphics.Color
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class OwnRoomTest {
    private fun everyRoom(): List<OwnRoom> = buildList {
        for (walls in OwnRoom.Walls.entries) for (strength in OwnRoom.Strength.entries) for (depth in OwnRoom.Depth.entries) {
            for (lamp in OwnRoom.Lamp.entries) for (glow in OwnRoom.Glow.entries) add(OwnRoom(walls, strength, depth, lamp, glow))
        }
    }

    @Test
    fun everyRoomAPersonCanMakeClearsTheBarOfTheBuiltInOnes() {
        // DESIGN.md §3.1, as RoomsTest holds the fourteen rooms to it.
        for (room in everyRoom()) {
            val c = room.colors()
            fun check(what: String, color: Color, at: Float) {
                val ratio = contrastRatio(color, c.velvet)
                assertTrue("${room.spec} $what is $ratio, under $at", ratio >= at)
            }
            check("limelight", c.limelight, 15.8f)
            check("dust", c.dust, 6.9f)
            check("houselight", c.houselight, 7.4f)
            check("ember", c.ember, 5.2f)
            check("signal", c.signal, 10.4f)
            assertTrue("${room.spec} dust on curtain", contrastRatio(c.dust, c.curtain) >= 5.5f)
            // A panel and its edge must each be told from what lies under them.
            assertTrue("${room.spec} curtain", contrastRatio(c.curtain, c.velvet) >= 1.12f)
            assertTrue("${room.spec} edge", contrastRatio(c.curtainEdge, c.curtain) >= 1.2f)
            assertTrue("${room.spec} horizon", contrastRatio(c.horizon, c.velvet) <= 1.1f)
            assertEquals(room.spec, LoungeColors.Dusk.limelight, c.limelight)
        }
    }

    @Test
    fun aStateNeverReadsAsTheLamp() {
        fun hue(color: Color): Float {
            val hi = maxOf(color.red, color.green, color.blue)
            val spread = hi - minOf(color.red, color.green, color.blue)
            val sixth = when (hi) {
                color.red -> ((color.green - color.blue) / spread + 6f) % 6f
                color.green -> (color.blue - color.red) / spread + 2f
                else -> (color.red - color.green) / spread + 4f
            }
            return sixth * 60f
        }
        fun apart(a: Float, b: Float) = Math.abs((a - b + 540f) % 360f - 180f)
        for (lamp in OwnRoom.Lamp.entries.filter { it != OwnRoom.Lamp.White }) for (glow in OwnRoom.Glow.entries) {
            val c = OwnRoom(lamp = lamp, glow = glow).colors()
            assertTrue("$lamp $glow ember", apart(hue(c.ember), hue(c.houselight)) >= 20f)
            assertTrue("$lamp $glow signal", apart(hue(c.signal), hue(c.houselight)) >= 20f)
        }
    }

    @Test
    fun theWallsAndTheLampAreTheColoursChosen() {
        val room = OwnRoom(OwnRoom.Walls.Blue, OwnRoom.Strength.Rich, OwnRoom.Depth.Dim, OwnRoom.Lamp.Orange, OwnRoom.Glow.Bright).colors()
        assertTrue(room.velvet.blue > room.velvet.red && room.velvet.blue > room.velvet.green)
        assertTrue(room.houselight.red > room.houselight.green && room.houselight.green > room.houselight.blue)
        val grey = OwnRoom(walls = OwnRoom.Walls.Grey).colors().velvet
        assertTrue(grey.red == grey.green && grey.green == grey.blue)
        val black = OwnRoom(depth = OwnRoom.Depth.Black).colors()
        assertEquals(Color(0xFF000000), black.velvet)
        assertEquals(Color(0xFF000000), black.horizon)
        assertEquals(0.5f, black.spillScale)
    }

    @Test
    fun aRoomIsReadBackFromItsWord() {
        for (room in everyRoom()) assertEquals(room, OwnRoom.parse(room.spec))
        for (word in listOf("", "Blue", "Blue.Rich.Dim.Orange", "Blue.Rich.Dim.Orange.Bright.More", "Blue.Rich.Dim.Red.Bright", "blue.rich.dim.orange.bright")) assertNull(word, OwnRoom.parse(word))
    }

    @Test
    fun aRoomMadeFromItsOwnColoursKeepsItsLampAndItsDarkness() {
        // A wall this dark is a few steps of each colour, too few to tell its hue back exactly.
        for (room in everyRoom().filter { it.lamp != OwnRoom.Lamp.Picked }) {
            val back = OwnRoom.nearest(room.colors())
            assertEquals(room.spec, room.depth, back.depth)
            assertEquals(room.spec, room.lamp, back.lamp)
            assertEquals(room.spec, room.glow, back.glow)
        }
    }

    private fun pickedRooms(): List<OwnRoom> = buildList {
        for (wallHue in 0 until 360 step 15) for (wallColour in listOf(0, 35, 70, 100)) for (depth in OwnRoom.Depth.entries) {
            for (lampHue in 0 until 360 step 15) for (lampColour in listOf(0, 30, 60, 100)) for (glow in OwnRoom.Glow.entries) {
                add(OwnRoom(OwnRoom.Walls.Picked, OwnRoom.Strength.Soft, depth, OwnRoom.Lamp.Picked, glow, wallHue, wallColour, lampHue, lampColour))
            }
        }
    }

    @Test
    fun aRoomOfAnyColourClearsTheSameBar() {
        for (room in pickedRooms()) {
            val c = room.colors()
            fun check(what: String, color: Color, at: Float) {
                val ratio = contrastRatio(color, c.velvet)
                assertTrue("${room.spec} $what is $ratio, under $at", ratio >= at)
            }
            check("limelight", c.limelight, 15.8f)
            check("dust", c.dust, 6.9f)
            check("houselight", c.houselight, 7.4f)
            check("ember", c.ember, 5.2f)
            check("signal", c.signal, 10.4f)
            assertTrue("${room.spec} dust on curtain", contrastRatio(c.dust, c.curtain) >= 5.5f)
            assertTrue("${room.spec} curtain", contrastRatio(c.curtain, c.velvet) >= 1.12f)
            assertTrue("${room.spec} edge", contrastRatio(c.curtainEdge, c.curtain) >= 1.2f)
            assertTrue("${room.spec} horizon", contrastRatio(c.horizon, c.velvet) <= 1.1f)
        }
    }

    @Test
    fun aLampOfAnyColourStaysApartFromTheStates() {
        fun hue(color: Color): Float {
            val hi = maxOf(color.red, color.green, color.blue)
            val spread = hi - minOf(color.red, color.green, color.blue)
            val sixth = when (hi) {
                color.red -> ((color.green - color.blue) / spread + 6f) % 6f
                color.green -> (color.blue - color.red) / spread + 2f
                else -> (color.red - color.green) / spread + 4f
            }
            return sixth * 60f
        }
        fun apart(a: Float, b: Float) = Math.abs((a - b + 540f) % 360f - 180f)
        // A red or a green lamp is the person's to choose, and the state beside it then leans away.
        for (lampHue in 0 until 360) for (glow in OwnRoom.Glow.entries) {
            val c = OwnRoom(lamp = OwnRoom.Lamp.Picked, glow = glow, lampHue = lampHue, lampColour = 100).colors()
            assertTrue("$lampHue $glow ember", apart(hue(c.ember), hue(c.houselight)) >= 18f)
            assertTrue("$lampHue $glow signal", apart(hue(c.signal), hue(c.houselight)) >= 18f)
            // The warning stays a red and the success a green.
            assertTrue("$lampHue $glow ember is red", apart(hue(c.ember), 0f) <= 34f)
            assertTrue("$lampHue $glow signal is green", hue(c.signal) in 90f..175f)
        }
        // A lamp with next to no colour is near neither, whatever hue it is kept at.
        val white = OwnRoom(lamp = OwnRoom.Lamp.White).colors()
        for (lampHue in listOf(0, 120, 150)) {
            val c = OwnRoom(lamp = OwnRoom.Lamp.Picked, lampHue = lampHue, lampColour = 0).colors()
            assertEquals("$lampHue ember", white.ember, c.ember)
            assertEquals("$lampHue signal", white.signal, c.signal)
        }
    }

    @Test
    fun anyColourStartsAsTheColourThatWasChosen() {
        val blue = OwnRoom(OwnRoom.Walls.Blue, OwnRoom.Strength.Rich, lamp = OwnRoom.Lamp.Amber).pickingWalls().pickingLamp()
        assertEquals(listOf(240, 83, 38, 95), listOf(blue.wallHue, blue.wallColour, blue.lampHue, blue.lampColour))
        // Grey walls and a white lamp have next to no colour to show a hue by, so they start with some.
        assertEquals(80, OwnRoom(walls = OwnRoom.Walls.Grey).pickingWalls().wallColour)
        assertEquals(listOf(33, 70), OwnRoom(lamp = OwnRoom.Lamp.White).pickingLamp().let { listOf(it.lampHue, it.lampColour) })
        // A colour picked before is the one that comes back, whatever was chosen in between.
        val away = blue.copy(wallHue = 137, wallColour = 45, lampHue = 300, lampColour = 60).copy(walls = OwnRoom.Walls.Red, lamp = OwnRoom.Lamp.White)
        assertEquals(away.copy(walls = OwnRoom.Walls.Picked, lamp = OwnRoom.Lamp.Picked), OwnRoom.parse(away.spec)!!.pickingWalls().pickingLamp())
        // The walls come out the same colour as the named ones they started as, within a step of each colour.
        val named = OwnRoom(OwnRoom.Walls.Blue, OwnRoom.Strength.Rich).colors().velvet
        val picked = blue.colors().velvet
        assertTrue(Math.abs(named.red - picked.red) < 0.02f && Math.abs(named.blue - picked.blue) < 0.02f)
    }

    @Test
    fun aPickedRoomIsReadBackFromItsWord() {
        val room = OwnRoom(OwnRoom.Walls.Picked, OwnRoom.Strength.Soft, OwnRoom.Depth.Dark, OwnRoom.Lamp.Picked, OwnRoom.Glow.Soft, 215, 45, 30, 80)
        assertEquals("Picked.Soft.Dark.Picked.Soft.215.45.30.80", room.spec)
        assertEquals(room, OwnRoom.parse(room.spec))
        // A room nothing was picked for is its five words, and one with a pick out of use still carries it.
        assertEquals("Blue.Rich.Dim.Orange.Bright", OwnRoom().spec)
        assertEquals("Blue.Rich.Dim.Orange.Bright.5.80.22.100", OwnRoom(wallHue = 5).spec)
        // Numbers past their range are brought inside it, and anything else is no room.
        assertEquals(listOf(10, 100, 359, 0), OwnRoom.parse("Picked.Soft.Dark.Picked.Soft.370.150.359.0")!!.let { listOf(it.wallHue, it.wallColour, it.lampHue, it.lampColour) })
        for (word in listOf("Picked.Soft.Dark.Picked.Soft.215.45", "Picked.Soft.Dark.Picked.Soft.a.b.c.d", "Picked.Soft.Dark.Picked.Soft.1.2.3.4.5")) assertNull(word, OwnRoom.parse(word))
    }

    @Test
    fun aColourPickedOnAPhoneIsItsHueAndHowMuchColourItHas() {
        assertEquals(0 to 100, OwnRoom.picked(0xFF0000))
        assertEquals(120 to 100, OwnRoom.picked(0x00FF00))
        assertEquals(240 to 100, OwnRoom.picked(0x0000FF))
        assertEquals(0, OwnRoom.picked(0x808080).second)
        // A pale tint is a little colour, not all of it.
        assertTrue(OwnRoom.picked(0xFFE4E1).second in 20..40)
        assertTrue(OwnRoom.picked(0xFFFEFE).second <= 2)
        assertEquals(210 to 50, OwnRoom.picked(0x102030))
        // What the picker is shown reads back as what was kept.
        for (hue in 0 until 360 step 20) for (colour in listOf(20, 60, 100)) {
            val (backHue, backColour) = OwnRoom.picked(OwnRoom.sample(hue.toFloat(), colour / 100f).toArgbInt())
            assertTrue("$hue $colour gave $backHue $backColour", Math.abs((backHue - hue + 540) % 360 - 180) <= 2 && Math.abs(backColour - colour) <= 2)
        }
    }

    @Test
    fun aBuiltInRoomStartsATheme() {
        assertEquals(OwnRoom(OwnRoom.Walls.Blue, OwnRoom.Strength.Rich, OwnRoom.Depth.Dim, OwnRoom.Lamp.Orange, OwnRoom.Glow.Bright), OwnRoom.nearest(LoungeColors.Dusk))
        assertEquals(OwnRoom.Walls.Grey, OwnRoom.nearest(LoungeColors.Graphite).walls)
        assertEquals(OwnRoom.Lamp.White, OwnRoom.nearest(LoungeColors.Graphite).lamp)
        assertEquals(OwnRoom.Depth.Black, OwnRoom.nearest(LoungeColors.Blackout).depth)
        assertEquals(OwnRoom.Lamp.Pink, OwnRoom.nearest(LoungeColors.Cabaret).lamp)
        assertEquals(OwnRoom.Walls.Mint, OwnRoom.nearest(LoungeColors.GreenRoom).walls)
    }
}

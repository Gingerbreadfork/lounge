package tv.lounge.feature.home.kids

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import tv.lounge.core.KidsRest
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.ConcurrentHashMap
import tv.lounge.feature.home.testSnapshot
import tv.lounge.feature.home.testTile

/** Kids mode's lock against a TV that only keeps a list: what it holds, lets go and closes as rests come and go. */
class KidsLockTest {
    private class Hands : KidsHands {
        val connected = MutableStateFlow(true)
        override val ready = connected
        override val mayConnect = false
        override suspend fun connect() = Unit
        override fun launchable() = listOf("tv.lounge", "kids.shows", "grown.films", "tv.settings")
        override fun neverHeld() = setOf("tv.lounge", "tv.settings")
        val held: MutableSet<String> = ConcurrentHashMap.newKeySet()
        override fun suspended(packageName: String) = packageName in held
        override suspend fun hold(packages: List<String>, held: Boolean): Boolean {
            if (!connected.value) return false
            if (held) this.held += packages else this.held -= packages.toSet()
            return true
        }
        val closes = CopyOnWriteArrayList<List<String>>()
        @Volatile var closeWorks = true
        /** What the system says of the TV, or null where it cannot be asked. */
        @Volatile var isAwake: Boolean? = null
        val asked = java.util.concurrent.atomic.AtomicInteger()
        override suspend fun awake(): Boolean? {
            asked.incrementAndGet()
            return isAwake
        }
        override suspend fun close(packages: List<String>): Boolean {
            closes += packages
            return closeWorks
        }
        @Volatile var onRecord: Boolean? = null
        val recorded: MutableSet<String> = ConcurrentHashMap.newKeySet()
        override suspend fun record() = onRecord to recorded.toSet()
        /** Whether the TV has room to keep the record. */
        @Volatile var saves = true
        override suspend fun setHeld(held: Boolean): Boolean {
            if (saves) onRecord = held
            return saves
        }
        override suspend fun addHeld(packages: List<String>): Boolean {
            if (saves) recorded += packages
            return saves
        }
    }

    private val kidsHome = testSnapshot(allApps = listOf(testTile("app:kids.shows"))).copy(kids = true)
    private val resting = kidsHome.copy(kidsRest = KidsRest(bedtime = true, untilMs = 0), allApps = emptyList())
    private val hands = Hands()
    private val home = MutableStateFlow(kidsHome)
    private val watched = MutableStateFlow(true)

    private fun following(block: suspend () -> Unit) = runBlocking {
        val lock = KidsLock(hands, checkMs = 20, againMs = 10)
        val job = launch(Dispatchers.Default) { lock.follow(home, watched) { listOf("kids.shows", "tv.settings") } }
        try {
            block()
        } finally {
            job.cancel()
        }
    }

    private suspend fun until(what: String, ok: () -> Boolean) {
        withTimeout(3_000) { while (!ok()) delay(10) }
        assertTrue(what, ok())
    }

    @Test
    fun aRestHoldsTheAllowedAppsTooAndClosesThemOnce() = following {
        until("the others held") { hands.held == setOf("grown.films") }
        home.value = resting
        until("everything held") { hands.held == setOf("grown.films", "kids.shows") }
        until("the allowed apps closed") { hands.closes.size == 1 }
        // Never what the mode never holds, and only once for the rest however long it lasts.
        assertEquals(listOf("kids.shows"), hands.closes.single())
        delay(200)
        assertEquals(1, hands.closes.size)
        // The rest ends with Lounge off the screen, and the allowed apps are let go by themselves.
        home.value = kidsHome
        until("the allowed apps let go") { hands.held == setOf("grown.films") }
        // A rest of its own closes again.
        home.value = resting
        until("closed for the second rest") { hands.closes.size == 2 }
    }

    @Test
    fun nothingIsHeldUntilItCanBePutOnRecord() {
        hands.saves = false
        hands.onRecord = false
        following {
            delay(200)
            assertEquals(emptySet<String>(), hands.held)
            hands.saves = true
            until("held once there is room") { hands.held == setOf("grown.films") }
            assertEquals(true to setOf("grown.films"), hands.record())
        }
    }

    @Test
    fun nothingIsClosedWhileNobodyWatchesAndAFailedCloseIsTriedAgain() = following {
        watched.value = false
        home.value = resting
        until("everything held") { hands.held == setOf("grown.films", "kids.shows") }
        delay(200)
        assertEquals(0, hands.closes.size)
        hands.closeWorks = false
        watched.value = true
        until("tried more than once") { hands.closes.size >= 2 }
        hands.closeWorks = true
        until("worked") { hands.closes.size >= 3 }
        val done = hands.closes.size
        delay(200)
        assertEquals(done, hands.closes.size)
    }

    @Test
    fun theSystemDecidesWhetherARestClosesTheAppsWhereItCanBeAsked() = following {
        // Lounge started again behind an app, with no sign yet of anyone: the system says the TV is awake.
        watched.value = false
        hands.isAwake = true
        home.value = resting
        until("closed because the TV is awake") { hands.closes.size == 1 }
        home.value = kidsHome
        until("let go") { hands.held == setOf("grown.films") }
        // On its screensaver nothing comes forward, and it is not asked again and again.
        hands.isAwake = false
        watched.value = true
        val before = hands.asked.get()
        home.value = resting
        until("held") { "kids.shows" in hands.held }
        delay(200)
        assertEquals(1, hands.closes.size)
        assertTrue(hands.asked.get() - before <= 1)
        // The screensaver ends, which the broadcast says: asked again, and closed now it is awake.
        watched.value = false
        delay(100)
        hands.isAwake = true
        watched.value = true
        until("closed once awake") { hands.closes.size == 2 }
    }

    @Test
    fun appsHeldWhenTheRestEndsWithoutPowerSetupAreLetGoOnceItIsBack() = following {
        home.value = resting
        until("everything held") { hands.held == setOf("grown.films", "kids.shows") }
        hands.connected.value = false
        home.value = kidsHome
        delay(200)
        assertTrue("held while Power Setup is away", "kids.shows" in hands.held)
        hands.connected.value = true
        until("let go") { hands.held == setOf("grown.films") }
        // Leaving Kids mode lets everything go.
        home.value = kidsHome.copy(kids = false)
        until("all let go, and the record cleared") { hands.held.isEmpty() && hands.onRecord == false }
    }
}

package tv.lounge.platform

import android.content.Context
import java.io.File
import java.net.URLDecoder
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment

/** What a failed start says of itself, and the link that carries it. */
@RunWith(RobolectricTestRunner::class)
class StartReportTest {
    private val context: Context = RuntimeEnvironment.getApplication()

    @Test
    fun aNativeCrashRecordGivesItsSignalThreadAndFirstFrames() {
        // A record Android wrote for a real crash, less its memory maps and the threads that did not crash.
        val record = javaClass.getResourceAsStream("/crash-record.pb")!!.readBytes()
        val lines = StartReport.CrashRecord.lines(record)
        assertEquals("  SIGSEGV SI_USER in thread lounge.launcher, up 77 s", lines[0])
        assertEquals("  #0 libc.so+5dfea __epoll_pwait+10 (aa766142)", lines[1])
        assertEquals("  #1 libutils.so+17780 android::Looper::pollOnce(int, int*, int*, void**)+352 (b7a1c045)", lines[2])
        assertEquals(9, lines.size)
        assertTrue(lines.all { it.length <= 140 })
    }

    @Test
    fun aRecordThatDoesNotReadGivesNothing() {
        assertEquals(emptyList<String>(), StartReport.CrashRecord.lines(byteArrayOf(0x7F, 0x7F, 0x7F)))
        assertEquals(emptyList<String>(), StartReport.CrashRecord.lines(ByteArray(0)))
        assertEquals(emptyList<String>(), StartReport.CrashRecord.lines("not a record at all".toByteArray()))
    }

    @Test
    fun addressesAreLeftOut() {
        assertEquals("fetch of (address) failed", StartReport.scrubbed("fetch of https://nas.example:8096/Users/ann?api_key=abc failed"))
        assertEquals("no answer from (address) for (address)", StartReport.scrubbed("no answer from 192.168.1.20:8123 for ann@example.org"))
        assertEquals("Failed to connect to (address)/(address)", StartReport.scrubbed("Failed to connect to nas.local/192.168.1.20:8123"))
        assertEquals("no route to (address) or /(address)", StartReport.scrubbed("no route to media.example.org:8096 or /fe80::1c2a:3bff:fe00:1%wlan0"))
        assertEquals("GET (address) refused", StartReport.scrubbed("GET /Users/ann/Items?api_key=abcd refused"))
    }

    @Test
    fun quotedNamesAndKeysAreLeftOut() {
        assertEquals("Unable to resolve host (name)", StartReport.scrubbed("Unable to resolve host \"nas.local\""))
        assertEquals("Key (name) was already used", StartReport.scrubbed("Key \"film:The Long Goodbye\" was already used"))
        assertEquals("couldn't open (name): it wasn't there", StartReport.scrubbed("couldn't open 'Dune': it wasn't there"))
        assertEquals("找不到(name)", StartReport.scrubbed("找不到「流浪地球」"))
        assertEquals("sign-in with token=(left out) failed", StartReport.scrubbed("sign-in with token=abc123def failed"))
        assertEquals("api_key=(left out)", StartReport.scrubbed("api_key: s3cr3t"))
    }

    @Test
    fun whatSaysWhereTheCodeIsStays() {
        assertEquals("Lounge 1.2.6 (44)", StartReport.scrubbed("Lounge 1.2.6 (44)"))
        assertEquals("  tv.lounge.core.Core.open line 132", StartReport.scrubbed("  tv.lounge.core.Core.open line 132"))
        assertEquals("dlopen failed: library \"liblounge_core.so\" not found", StartReport.scrubbed("dlopen failed: library \"liblounge_core.so\" not found"))
        assertEquals("Index 5 out of bounds for length 3", StartReport.scrubbed("Index 5 out of bounds for length 3"))
        assertEquals("  #1 libc.so+d4dbb __epoll_pwait+43 (4622c3eb)", StartReport.scrubbed("  #1 libc.so+d4dbb __epoll_pwait+43 (4622c3eb)"))
        assertEquals("Ended 4 s before: native crash, signal 11", StartReport.scrubbed("Ended 4 s before: native crash, signal 11"))
        assertEquals("E lounge_core::worker: panic on the worker", StartReport.scrubbed("E lounge_core::worker: panic on the worker"))
        assertEquals("  #3 libutils.so+ed68 android::Looper::pollOnce(int, int*, int*, void**)+200 (58bbded6)", StartReport.scrubbed("  #3 libutils.so+ed68 android::Looper::pollOnce(int, int*, int*, void**)+200 (58bbded6)"))
    }

    @Test
    fun aLongTextIsLookedThroughOnlySoFar() {
        val long = "a".repeat(200_000)
        val started = System.nanoTime()
        assertEquals(140, StartReport.short(long).length)
        assertTrue((System.nanoTime() - started) / 1_000_000 < 2_000)
    }

    @Test
    fun onlyLoungesOwnLinesAboutAStartAreTakenFromTheLog() {
        assertEquals("W startup: the last starts ended early, so the core is left closed", StartReport.telling("W/Lounge  ( 3277): startup: the last starts ended early, so the core is left closed"))
        assertEquals("E lounge_core::worker: panic on the worker: index out of bounds", StartReport.telling("E/Lounge  ( 3277): lounge_core::worker: panic on the worker: index out of bounds"))
        assertEquals("E core failed to open", StartReport.telling("E/Lounge  (  812): core failed to open"))
        assertEquals("F Fatal signal 31 (SIGSYS), code 1 in tid 812", StartReport.telling("F/libc    (  812): Fatal signal 31 (SIGSYS), code 1 in tid 812"))
        // A line that names what was opened, a frame of a stack trace and another app's line are not.
        assertEquals(null, StartReport.telling("W/Lounge  ( 3277): couldn't open The Long Goodbye: no app"))
        assertEquals(null, StartReport.telling("E/Lounge  ( 3277): \tat tv.lounge.core.Core.open(Core.kt:12)"))
        assertEquals(null, StartReport.telling("E/Lounge  ( 3277): lounge_core::plugins: plugin tv.lounge.jellyfin: could not reach nas"))
        assertEquals(null, StartReport.telling("E/AndroidRuntime( 3277): java.lang.IllegalStateException: Dune"))
        assertEquals(null, StartReport.telling("--------- beginning of main"))
    }

    @Test
    fun aLineIsKeptToOneShortLine() {
        assertEquals("one two", StartReport.short("one\ntwo"))
        assertEquals(140, StartReport.short("x".repeat(500)).length)
        assertTrue(StartReport.short("x".repeat(500)).endsWith("…"))
    }

    @Test
    fun theLinkCarriesTheLinesAndLosesTheLastOnesToFit() {
        val lines = listOf("Lounge 1.2.6 (44)", "Android 13 (API 33), Toshiba TV, armeabi-v7a, 1.4 GB", "Screen: closed by itself") + List(60) { "Log line $it with some words in it" }
        val link = StartReport.link("someone/lounge", "Lounge couldn't start", lines)
        assertTrue(link.startsWith("https://github.com/someone/lounge/issues/new?title=Lounge+couldn%27t+start&body="))
        assertTrue("${link.length} bytes", link.length <= StartReport.LINK_BYTES)
        val body = URLDecoder.decode(link.substringAfter("&body="), "UTF-8")
        assertTrue(body.startsWith("```\nLounge 1.2.6 (44)\nAndroid 13 (API 33), Toshiba TV, armeabi-v7a, 1.4 GB\nScreen: closed by itself\nLog line 0"))
        assertTrue(body.endsWith("\n```\n"))
        assertFalse(body.contains("Log line 59"))
        // A report that fits is carried whole.
        val whole = URLDecoder.decode(StartReport.link("someone/lounge", "T", lines.take(5)).substringAfter("&body="), "UTF-8")
        assertEquals("```\n${lines.take(5).joinToString("\n")}\n```\n", whole)
    }

    @Test
    fun anErrorNobodyCaughtIsKeptForTheNextStartToReport() {
        val inner = IllegalStateException("the list at https://nas.example/x was empty")
        StartReport.noteCrash(context, Thread.currentThread(), RuntimeException("could not draw", inner), now = 1_000_000)
        val lines = StartReport.lines(context, "closed by itself", null, now = 1_000_000 + 125_000)
        val at = lines.indexOf("Error 2 min before:")
        assertTrue(lines.toString(), at > 0)
        assertTrue(lines[at + 1], lines[at + 1].startsWith("Error in thread ") && lines[at + 1].endsWith(": java.lang.RuntimeException: could not draw"))
        assertTrue(lines.any { it == "Caused by: java.lang.IllegalStateException: the list at (address) was empty" })
        // An error kept by another build, which is told by when it was installed, is not this one's to report.
        File(context.noBackupFilesDir, "last-crash").let { it.writeText(it.readText().replaceFirst(Regex("^(\\d+) \\d+"), "$1 12345")) }
        assertFalse(StartReport.lines(context, "closed by itself", null).any { it.startsWith("Error ") })
        assertTrue(lines.any { it.startsWith("  tv.lounge.platform.StartReportTest.") })
        assertEquals("Screen: closed by itself", lines.first { it.startsWith("Screen") })
        assertTrue(lines[0].startsWith("Lounge "))
        assertTrue(lines[1].startsWith("Android "))
        File(context.noBackupFilesDir, "last-crash").delete()
    }

    @Test
    fun anErrorNamesItsClassesInFullAndKeepsAPatternItQuotes() {
        class InHome : RuntimeException("tv.lounge.feature.home.ScriptsKt")
        val pattern = java.util.regex.PatternSyntaxException("U_ILLEGAL_ARGUMENT_ERROR", "(?<=\\p{IsHan}) (?=\\p{IsHan})", -1)
        val thrown = InHome().apply { initCause(ExceptionInInitializerError(pattern)) }
        thrown.stackTrace = arrayOf(StackTraceElement("tv.lounge.feature.home.ScriptsKt", "isSpaceless", null, -1), StackTraceElement("kotlin.coroutines.jvm.internal.BaseContinuationImpl", "resumeWith", null, -1))
        StartReport.noteCrash(context, Thread.currentThread(), thrown, now = 1_000_000)
        val lines = StartReport.lines(context, "closed by itself", null, now = 1_002_000)
        File(context.noBackupFilesDir, "last-crash").delete()
        assertTrue(lines.toString(), lines.any { it.endsWith("InHome: tv.lounge.feature.home.ScriptsKt") })
        assertTrue(lines.toString(), "  tv.lounge.feature.home.ScriptsKt.isSpaceless" in lines)
        assertTrue(lines.toString(), "  kotlin.coroutines.jvm.internal.BaseContinuationImpl.resumeWith" in lines)
        assertTrue(lines.toString(), lines.any { it.startsWith("Caused by: java.util.regex.PatternSyntaxException: U_ILLEGAL_ARGUMENT_ERROR") && "(?<=\\p{IsHan}) (?=\\p{IsHan})" in it })
        // A host with such an ending is still left out, at the end of a sentence too.
        assertEquals("no answer from (address). Trying (address)/x", StartReport.scrubbed("no answer from nas.home. Trying media.internal/x"))
    }

    @Test
    fun whatTheCoreSaidIsInTheReport() {
        val lines = StartReport.lines(context, "the core did not load", UnsatisfiedLinkError("dlopen failed: library \"liblounge_core.so\" not found"))
        assertTrue(lines.toString(), lines.contains("Error: UnsatisfiedLinkError: dlopen failed: library \"liblounge_core.so\" not found"))
    }

    @Test
    fun howLongAgoReadsInAFewWords() {
        assertEquals(listOf("5 s before", "2 min before", "3 h before", "2 d before"), listOf(5_000L, 125_000L, 11_000_000L, 180_000_000L).map(StartReport::ago))
    }
}

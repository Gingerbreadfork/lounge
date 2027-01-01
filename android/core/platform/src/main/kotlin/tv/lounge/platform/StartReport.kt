package tv.lounge.platform

import android.app.ActivityManager
import android.app.ApplicationExitInfo
import android.content.Context
import android.os.Build
import androidx.annotation.RequiresApi
import java.io.File
import java.net.URLEncoder
import java.util.Locale
import java.util.concurrent.TimeUnit

/**
 * What a start that failed can say of itself, for the person to send with a report: this build,
 * this TV, how Lounge last closed and its own lines about starting. Addresses, quoted names and
 * anything that reads as a key are left out of what it quotes.
 */
object StartReport {
    /** How many bytes a link may take, which sets how fine the code that carries it is drawn. */
    const val LINK_BYTES = 1450

    /** Where the repository takes new issues. */
    private const val ISSUES = "https://github.com/%s/issues/new?title=%s&body=%s"

    private const val CRASH_FILE = "last-crash"
    private const val LINE = 140
    private const val FRAMES = 8
    private const val LOG_LINES = 8
    private const val ENDS = 3

    /** How much of a text is looked through for addresses. More than a line ever keeps. */
    private const val SCRUBBED = 2_000

    /** How Lounge's own log lines about a start begin. Others may name what was opened, so they are left out. */
    private val TELLING_LINES = listOf("startup:", "core failed to open", "panic on", "database damaged", "could not open the database", "worker thread", "preferences unreadable")

    /**
     * The lines of a report, the most telling first, so that cutting from the end loses the least.
     * [screen] says in a few words what the screen in front reports, and [error] is what the core
     * gave when it would not open.
     */
    fun lines(context: Context, screen: String, error: Throwable?, now: Long = System.currentTimeMillis()): List<String> = buildList {
        val installedAt = installedAt(context)
        addAll(runCatching { about(context) }.getOrDefault(emptyList()))
        add("Screen: $screen")
        error?.let { add(short("Error: ${it.javaClass.simpleName}: ${it.message.orEmpty()}")) }
        if (Build.VERSION.SDK_INT >= 30) addAll(runCatching { Ends.lines(context, installedAt, now) }.getOrDefault(emptyList()))
        addAll(runCatching { noted(context, installedAt, now) }.getOrDefault(emptyList()))
        addAll(runCatching { log() }.getOrDefault(emptyList()))
    }

    /** A link that opens a new issue in [repo] with [lines] in it, which lose their last until the link fits [mostBytes]. */
    fun link(repo: String, title: String, lines: List<String>, mostBytes: Int = LINK_BYTES): String {
        var kept = lines
        while (true) {
            val body = "```\n${kept.joinToString("\n")}\n```\n"
            val link = ISSUES.format(repo, URLEncoder.encode(title, "UTF-8"), URLEncoder.encode(body, "UTF-8"))
            if (link.length <= mostBytes || kept.isEmpty()) return link
            kept = kept.dropLast(1)
        }
    }

    private fun installedAt(context: Context): Long = runCatching { context.packageManager.getPackageInfo(context.packageName, 0).lastUpdateTime }.getOrDefault(0L)

    /** Keeps what an error nobody caught says, for the start after it to report. Called as the process ends. */
    fun noteCrash(context: Context, thread: Thread, error: Throwable, now: Long = System.currentTimeMillis()) {
        val lines = buildList {
            // The build is named by when it was installed, which a TV's wrong clock cannot confuse with another.
            add("$now ${installedAt(context)}")
            var cause: Throwable? = error
            var depth = 0
            while (cause != null && depth < 4) {
                // Only the message may hold something private. A class is named in full, whatever its package looks like.
                add((if (depth == 0) "Error in thread ${thread.name}: " else "Caused by: ") + cause.javaClass.name + ": " + short(cause.message.orEmpty()))
                // The innermost cause says where it went wrong. The ones around it say little more.
                // A release's line numbers are not the source's, so a frame names its function alone.
                for (frame in cause.stackTrace.take(if (cause.cause == null) FRAMES else 2)) add("  ${frame.className}.${frame.methodName}")
                cause = cause.cause
                depth++
            }
        }
        runCatching { File(context.noBackupFilesDir, CRASH_FILE).writeText(lines.joinToString("\n")) }
    }

    private fun about(context: Context): List<String> {
        val info = context.packageManager.getPackageInfo(context.packageName, 0)
        val memory = ActivityManager.MemoryInfo().also { context.getSystemService(ActivityManager::class.java).getMemoryInfo(it) }
        val gigabytes = String.format(Locale.ROOT, "%.1f", memory.totalMem / 1_073_741_824.0)
        return listOf(
            "Lounge ${info.versionName} (${info.longVersionCode})",
            short("Android ${Build.VERSION.RELEASE} (API ${Build.VERSION.SDK_INT}), ${Build.MANUFACTURER} ${Build.MODEL}, ${Build.SUPPORTED_ABIS.firstOrNull().orEmpty()}, $gigabytes GB"),
            "Language ${Locale.getDefault().toLanguageTag()}",
        )
    }

    /** What [noteCrash] kept, if it was kept by this build. */
    private fun noted(context: Context, installedAt: Long, now: Long): List<String> {
        val lines = File(context.noBackupFilesDir, CRASH_FILE).takeIf { it.exists() }?.readLines() ?: return emptyList()
        val (at, build) = lines.firstOrNull()?.split(' ')?.mapNotNull { it.toLongOrNull() }?.takeIf { it.size == 2 } ?: return emptyList()
        if (build != installedAt) return emptyList()
        return listOf("Error ${ago(now - at)}:") + lines.drop(1).map { it.take(2 * LINE) }
    }

    /** The last of Lounge's own warnings about starting. An app may read its own lines and no others. */
    private fun log(): List<String> {
        val process = ProcessBuilder("logcat", "-d", "-v", "brief", "-t", "400", "Lounge:W", "AndroidRuntime:E", "libc:F", "*:S").redirectErrorStream(true).start()
        var text = ""
        // Read on a thread of its own, so a logcat that never ends cannot hold the report.
        val reader = Thread { text = runCatching { process.inputStream.bufferedReader().use { it.readText() } }.getOrDefault("") }.apply { start() }
        if (!process.waitFor(3, TimeUnit.SECONDS)) process.destroy()
        reader.join(1_000)
        val lines = text.lineSequence().mapNotNull(::telling).toList().takeLast(LOG_LINES)
        return if (lines.isEmpty()) emptyList() else listOf("Log:") + lines
    }

    /** [line] of the log as the report keeps it, or null for one that is not about a start. */
    internal fun telling(line: String): String? {
        val said = line.substringAfter("): ", "").takeIf { line.length > 2 && line[1] == '/' } ?: return null
        // The core's lines name the part of it that spoke before what it said.
        val message = said.replace(Regex("""^lounge_[\w:]+: """), "")
        val fatal = line.startsWith("F/libc") && message.startsWith("Fatal signal")
        return if (fatal || TELLING_LINES.any { message.startsWith(it) }) short("${line[0]} $said") else null
    }

    /** [text] on one line of a fitting length, with what should not leave the TV left out. */
    internal fun short(text: String): String = scrubbed(text.replace('\n', ' ')).let { if (it.length > LINE) it.take(LINE - 1) + "…" else it }

    private const val MARKS = "\"“”„«»「」『』"

    /** What is left out, in the order it is looked for: an address first, so a key inside one goes with it. */
    private val private = listOf(
        Regex("""[A-Za-z][A-Za-z0-9+.-]*://\S+""") to { _: MatchResult -> "(address)" },
        Regex("""\S*[\w/]\?[\w.%-]+=\S*""") to { _: MatchResult -> "(address)" },
        Regex("""[\w.+-]+@[\w-]+\.[\w.-]+""") to { _: MatchResult -> "(address)" },
        Regex("""\b\d{1,3}(?:\.\d{1,3}){3}(?::\d+)?\b""") to { _: MatchResult -> "(address)" },
        Regex("""\b[0-9A-Fa-f]{1,4}(?::[0-9A-Fa-f]{1,4})*::(?:[0-9A-Fa-f]{1,4}:)+[0-9A-Fa-f]{1,4}(?:%\w+)?""") to { _: MatchResult -> "(address)" },
        Regex("""\b(?:[0-9A-Fa-f]{1,4}:){3,7}[0-9A-Fa-f]{1,4}(?:%\w+)?""") to { _: MatchResult -> "(address)" },
        Regex("""\b[\w-]+(?:\.[\w-]+)+:\d{2,5}\b""") to { _: MatchResult -> "(address)" },
        // A name that goes on after such an ending is a class in a package, not a host.
        Regex("""(?i)\b[\w-]+(?:\.[\w-]+)*\.(?:local|lan|home|internal|arpa)\b(?!\.?\w)""") to { _: MatchResult -> "(address)" },
        Regex("""(?i)\b(\w*(?:key|token|password|passwd|secret|auth)\w*)\s*[=:]\s*\S+""") to { found: MatchResult -> "${found.groupValues[1]}=(left out)" },
        // Anything in quotation marks may be a title or a name. A file of code is not.
        Regex("[$MARKS]([^$MARKS]{1,200})[$MARKS]") to { found: MatchResult -> if (Regex("""[\w./$-]+\.(?:so|apk|jar|dex)""").matches(found.groupValues[1])) found.value else "(name)" },
        Regex("""(?<!\w)'[^']{1,200}'(?!\w)""") to { _: MatchResult -> "(name)" },
    )

    /** [text] without the quoted names, keys, links, mail addresses and network addresses in it. */
    internal fun scrubbed(text: String): String = private.fold(text.take(SCRUBBED)) { said, (pattern, stead) -> pattern.replace(said, stead) }

    /** How long ago [ms] is, in a few words. */
    internal fun ago(ms: Long): String = when {
        ms < 60_000 -> "${(ms / 1000).coerceAtLeast(0)} s before"
        ms < 3_600_000 -> "${ms / 60_000} min before"
        ms < 86_400_000 -> "${ms / 3_600_000} h before"
        else -> "${ms / 86_400_000} d before"
    }

    /** How this app's last processes ended. Kept apart so that an Android without the answer never loads it. */
    @RequiresApi(30)
    private object Ends {
        fun lines(context: Context, installedAt: Long, now: Long): List<String> = buildList {
            // A TV whose clock is behind the install cannot say which ends are this build's, so all count.
            val since = if (now < installedAt) 0L else installedAt
            val all = context.getSystemService(ActivityManager::class.java).getHistoricalProcessExitReasons(context.packageName, 0, 16)
                .filter { it.timestamp >= since && it.reason in TELLING }
            // Faults come before the ends Android brings about itself, which follow a held start.
            val ends = (all.filter(::fault) + all.filterNot(::fault)).take(ENDS)
            for ((i, end) in ends.withIndex()) {
                val status = if (end.reason == ApplicationExitInfo.REASON_SIGNALED || end.reason == ApplicationExitInfo.REASON_CRASH_NATIVE) ", signal ${end.status}" else ""
                val name = NAMES[end.reason] ?: "reason ${end.reason}"
                // Android's own words are added where they say more than the kind of end does.
                val more = end.description?.takeIf { it.isNotBlank() && !name.contains(it, ignoreCase = true) }?.let { ", $it" }.orEmpty()
                add(short("Ended ${ago(now - end.timestamp)}: $name$status$more"))
                // The latest end is the one to look into. The ones before it mostly repeat it.
                if (i == 0) addAll(runCatching { trace(end) }.getOrDefault(emptyList()))
            }
        }

        private fun fault(end: ApplicationExitInfo): Boolean = LastExit.crashed(end.reason, end.status, end.timestamp, 0L)

        private fun trace(end: ApplicationExitInfo): List<String> {
            val bytes = end.traceInputStream?.use { it.readBytes() } ?: return emptyList()
            return when (end.reason) {
                ApplicationExitInfo.REASON_CRASH_NATIVE -> CrashRecord.lines(bytes)
                ApplicationExitInfo.REASON_ANR -> stuck(bytes.decodeToString())
                else -> emptyList()
            }
        }

        /** Where the main thread stood when Android gave up waiting for it. */
        private fun stuck(traces: String): List<String> =
            traces.lineSequence().dropWhile { !it.startsWith("\"main\"") }.drop(1).map { it.trim() }.takeWhile { it.isNotEmpty() }
                .filter { it.startsWith("at ") || it.startsWith("native: #") }.take(FRAMES).map { short("  $it") }.toList()

        private val NAMES = mapOf(
            ApplicationExitInfo.REASON_CRASH to "crash",
            ApplicationExitInfo.REASON_CRASH_NATIVE to "native crash",
            ApplicationExitInfo.REASON_ANR to "not responding",
            ApplicationExitInfo.REASON_INITIALIZATION_FAILURE to "did not initialise",
            ApplicationExitInfo.REASON_SIGNALED to "signalled",
            ApplicationExitInfo.REASON_LOW_MEMORY to "low memory",
            ApplicationExitInfo.REASON_EXCESSIVE_RESOURCE_USAGE to "used too much",
            ApplicationExitInfo.REASON_EXIT_SELF to "exited",
            ApplicationExitInfo.REASON_OTHER to "ended by the system",
        )

        /** The ends that say something of a fault. Updates, stops a person asked for and the like do not. */
        private val TELLING = NAMES.keys
    }

    /** Reads the record Android keeps of a native crash, which is a protocol buffer, for the few fields a report needs. */
    internal object CrashRecord {
        /** The signal, the thread it struck and that thread's first frames, or nothing when [record] does not read. */
        fun lines(record: ByteArray): List<String> = runCatching {
            val top = fields(record)
            val crashed = top.firstOrNull { it.number == 6 }?.value
            val signal = top.firstOrNull { it.number == 10 }?.bytes?.let(::fields).orEmpty()
            val thread = top.filter { it.number == 16 }.mapNotNull { it.bytes }.map(::fields)
                .firstOrNull { entry -> entry.firstOrNull { it.number == 1 }?.value == crashed }
                ?.firstOrNull { it.number == 2 }?.bytes?.let(::fields).orEmpty()
            buildList {
                val name = signal.text(2)
                if (name != null) {
                    val uptime = top.firstOrNull { it.number == 20 }?.value
                    add(short("  $name ${signal.text(4).orEmpty()} in thread ${thread.text(2).orEmpty()}" + uptime?.let { ", up $it s" }.orEmpty()))
                }
                top.text(14)?.let { add(short("  Abort: $it")) }
                top.filter { it.number == 15 }.mapNotNull { it.bytes }.mapNotNull { fields(it).text(1) }.firstOrNull()?.let { add(short("  Cause: $it")) }
                for ((i, frame) in thread.filter { it.number == 4 }.mapNotNull { it.bytes }.map(::fields).take(FRAMES).withIndex()) {
                    val pc = (frame.firstOrNull { it.number == 1 }?.value ?: 0L).toString(16)
                    val file = frame.text(6).orEmpty().substringAfterLast('/')
                    val function = frame.text(4)?.let { " $it+${frame.firstOrNull { f -> f.number == 5 }?.value ?: 0}" }.orEmpty()
                    val build = frame.text(8)?.take(8)?.let { " ($it)" }.orEmpty()
                    add(short("  #$i $file+$pc$function$build"))
                }
            }
        }.getOrDefault(emptyList())

        private class Field(val number: Int, val value: Long?, val bytes: ByteArray?)

        private fun List<Field>.text(number: Int): String? = firstOrNull { it.number == number }?.bytes?.decodeToString()?.takeIf { it.isNotBlank() }

        /** The fields of one message, in the order they were written. */
        private fun fields(message: ByteArray): List<Field> {
            val out = ArrayList<Field>()
            var at = 0
            fun varint(): Long {
                var value = 0L
                var shift = 0
                while (true) {
                    val byte = message[at++].toInt()
                    value = value or ((byte and 0x7F).toLong() shl shift)
                    if (byte and 0x80 == 0) return value
                    shift += 7
                }
            }
            while (at < message.size) {
                val key = varint()
                val number = (key ushr 3).toInt()
                when ((key and 7).toInt()) {
                    0 -> out += Field(number, varint(), null)
                    1 -> at += 8
                    2 -> {
                        val length = varint().toInt()
                        out += Field(number, null, message.copyOfRange(at, at + length))
                        at += length
                    }
                    5 -> at += 4
                    else -> error("not a field")
                }
            }
            return out
        }
    }
}

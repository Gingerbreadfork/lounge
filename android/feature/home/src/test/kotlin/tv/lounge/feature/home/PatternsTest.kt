package tv.lounge.feature.home

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** The app's patterns keep to what Android's own regex reads, which is less than the one tests run on. */
class PatternsTest {
    /** A script or property named the Java way, which older Android refuses, so the class holding it never loads. */
    private val javaOnly = Regex("""\\+[pP]\{(?:Is|java)|\(\?[a-z]*U""")

    private fun sources(): List<File> = File("../..").canonicalFile.walkTopDown()
        .onEnter { it.name != "build" && !it.name.startsWith(".") }
        .filter { it.extension == "kt" && "/src/main/" in it.invariantSeparatorsPath }.toList()

    @Test
    fun noPatternNamesAScriptOrPropertyTheJavaWay() {
        val files = sources()
        assertTrue("${files.size} files", files.size > 100)
        val found = files.flatMap { file -> file.readLines().mapIndexedNotNull { i, line -> "${file.name}:${i + 1}".takeIf { javaOnly.containsMatchIn(line) } } }
        assertEquals(emptyList<String>(), found)
    }

    @Test
    fun theCheckKnowsTheFormsItLooksFor() {
        for (line in listOf("Regex(\"(?<=\\\\p{IsHan}) \")", "Regex(\"\"\"\\p{IsAlphabetic}\"\"\")", "\"\\\\P{javaLowerCase}\"", "Regex(\"(?iU)x\")")) assertTrue(line, javaOnly.containsMatchIn(line))
        for (line in listOf("Regex(\"[^\\\\p{L}\\\\p{N}]+\")", "Regex(\"\"\"\\p{Mn}\"\"\")", "Regex(\"(?i)x\")", "skip(it)")) assertTrue(line, !javaOnly.containsMatchIn(line))
    }
}

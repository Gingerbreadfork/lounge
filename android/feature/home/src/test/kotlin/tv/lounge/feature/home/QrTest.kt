package tv.lounge.feature.home

import java.security.MessageDigest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test

/** The recovery screen's own QR codes, held against codes another encoder made for the same bytes. */
class QrTest {
    /** The start of the SHA-256 of each size's modules, row after row as 0 and 1, for [bytesFor] under mask `version % 8`. */
    private val expected = listOf(
        "bc9f74c307d2b493", "2974083a649ff753", "d27c247bb234764c", "4e9962256d668131", "3a30d896bc03889f", "12614f1cc0b7e496", "c6b23549d9806728", "6709b32d0a5ee076",
        "a75feb4f51d0034f", "a91abbfa77640846", "813842eb3aa59076", "a1819eb140be98d9", "cc3691a06cf1d8f6", "d27ba54c356bc747", "dbc9fc3f8e4ad424", "5e084fc4d1b3fd1b",
        "cdea02b9f8c9350c", "de07293216328733", "5126f9978a85db44", "50d923326c70431b", "be4fa90610690417", "f87a6555ab05c92d", "83ba4f854dc5d6f9", "caab1b13009dac46",
        "3fcb779bbcd6de06", "1aefc30b39d2e133", "44fc9b6d32fde942", "fe2d3e0eef3c7273", "6e686130780ad8f2", "c60374e4d7309765", "34888a8b3804e6ae", "7c03d65470b609e0",
        "77830829f5b19539", "b8f4dba8d808847b", "c23a17adbf468991", "72b14a0367190384", "5a63b162e0649128", "db4ace2f441d2933", "6be8b3cfa74fc751", "d8d205fc6900123e",
    )

    /** As many bytes as a code of [version] holds. */
    private fun bytesFor(version: Int) = ByteArray(Qr.roomFor(version)) { i -> ((i * 7 + version * 13 + i / 5) % 256).toByte() }

    private fun modules(qr: Qr): String = buildString { for (y in 0 until qr.size) for (x in 0 until qr.size) append(if (qr[x, y]) '1' else '0') }

    private fun hash(text: String): String = MessageDigest.getInstance("SHA-256").digest(text.toByteArray()).joinToString("") { "%02x".format(it) }.take(16)

    @Test
    fun everySizeIsTheCodeAnotherEncoderMakes() {
        for (version in 1..40) {
            val qr = Qr.of(bytesFor(version), mask = version % 8)
            assertNotNull("size $version", qr)
            assertEquals("size $version", version * 4 + 17, qr!!.size)
            assertEquals("size $version", expected[version - 1], hash(modules(qr)))
        }
    }

    private fun hex(bytes: ByteArray) = bytes.joinToString(" ") { "%02x".format(it) }

    @Test
    fun roomToSpareIsFilledAsTheStandardSays() {
        // The mode, the length, the bytes and four bits to end them, then 0xEC and 0x11 in turn.
        assertEquals("40 56 86 56 c6 c6 f0 ec 11 ec 11 ec 11 ec 11 ec 11 ec 11", hex(Qr.codewords("hello".toByteArray(), 1)))
        // A larger code writes its length in two bytes.
        val large = Qr.codewords(ByteArray(3) { 0x41 }, 10)
        assertEquals("40 00 34 14 14 10 ec 11 ec", hex(large.copyOf(9)))
        assertEquals(274, large.size)
        // With less than four bits left, the end is as many as fit.
        assertEquals("40 14 10", hex(Qr.codewords(ByteArray(1) { 0x41 }, 1).copyOf(3)))
        assertEquals(0xF0.toByte(), Qr.codewords(ByteArray(17) { 0xFF.toByte() }, 1).last())
    }

    @Test
    fun theSmallestCodeThatHoldsTheBytesIsChosen() {
        assertEquals(21, Qr.of(ByteArray(17))!!.size)
        assertEquals(25, Qr.of(ByteArray(18))!!.size)
        assertEquals(177, Qr.of(ByteArray(Qr.MOST_BYTES))!!.size)
        assertNull(Qr.of(ByteArray(Qr.MOST_BYTES + 1)))
        assertEquals(21, Qr.of(ByteArray(0))!!.size)
    }

    @Test
    fun aMaskIsChosenWhenNoneIsGiven() {
        val bytes = "https://github.com/Gingerbreadfork/lounge/issues/new?title=Lounge".toByteArray()
        val chosen = modules(Qr.of(bytes)!!)
        assertEquals(true, (0..7).any { modules(Qr.of(bytes, mask = it)!!) == chosen })
    }
}

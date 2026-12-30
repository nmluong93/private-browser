package app.privatebrowser

import java.io.File
import javax.xml.parsers.DocumentBuilderFactory
import org.junit.Assert.assertEquals
import org.junit.Test
import org.w3c.dom.Element

class DataExtractionRulesTest {
    /** Android 14 walks each of these on its own, also with backup off. */
    private val domains = setOf(
        "root", "file", "database", "sharedpref", "external",
        "device_root", "device_file", "device_database", "device_sharedpref",
    )

    @Test
    fun regression_no_app_data_moves_to_a_backup_or_a_new_phone() {
        val rules = DocumentBuilderFactory.newInstance().newDocumentBuilder()
            .parse(File("src/main/res/xml/data_extraction_rules.xml"))
        for (way in listOf("cloud-backup", "device-transfer")) {
            val section = rules.getElementsByTagName(way).item(0) as Element
            assertEquals(way, 0, section.getElementsByTagName("include").length)
            val excluded = section.getElementsByTagName("exclude")
            val whole = (0 until excluded.length).map { excluded.item(it) as Element }
                .filter { it.getAttribute("path") == "." }
                .map { it.getAttribute("domain") }
            assertEquals(way, domains, whole.toSet())
        }
    }
}

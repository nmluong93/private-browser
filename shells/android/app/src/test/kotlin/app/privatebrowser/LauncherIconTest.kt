package app.privatebrowser

import java.io.File
import javax.xml.parsers.DocumentBuilderFactory
import org.junit.Assert.assertEquals
import org.junit.Test
import org.w3c.dom.Element

class LauncherIconTest {
    private fun paths(layer: String): List<Element> {
        val icon = parse("mipmap-anydpi-v26/ic_launcher.xml")
        val drawable = (icon.getElementsByTagName(layer).item(0) as Element)
            .getAttribute("android:drawable").removePrefix("@drawable/")
        val found = parse("drawable/$drawable.xml").getElementsByTagName("path")
        return (0 until found.length).map { found.item(it) as Element }
    }

    private fun parse(name: String) = DocumentBuilderFactory.newInstance()
        .newDocumentBuilder().parse(File("src/main/res/$name"))

    private fun shapes(path: Element) =
        path.getAttribute("android:pathData").count { it == 'z' }

    /** Themed icons are painted in one color, so only holes can be seen. */
    @Test
    fun the_keyhole_and_map_lines_are_holes_in_every_icon() {
        for (layer in listOf("foreground", "monochrome")) {
            val path = paths(layer).single()
            assertEquals(layer, "evenOdd", path.getAttribute("android:fillType"))
            // The middle of the globe, its keyhole, and four pieces a side.
            assertEquals(layer, 10, shapes(path))
        }
    }
}

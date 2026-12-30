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

    /** Android paints this layer in one color, so only holes can be seen. */
    @Test
    fun the_themed_icon_cuts_the_keyhole_and_lines_out_of_the_globe() {
        val path = paths("monochrome").single()
        assertEquals("evenOdd", path.getAttribute("android:fillType"))
        assertEquals("globe, both edges of the line, keyhole", 4, shapes(path))
    }

    @Test
    fun the_color_icon_shows_its_background_through_the_keyhole() {
        val globe = paths("foreground").first()
        assertEquals("evenOdd", globe.getAttribute("android:fillType"))
        assertEquals("globe, keyhole", 2, shapes(globe))
    }
}

package net.duomusic.app.player

import net.duomusic.app.data.PlaybackDescriptor
import java.io.StringReader
import java.io.StringWriter
import java.net.URI
import java.util.Base64
import javax.xml.parsers.DocumentBuilderFactory
import javax.xml.transform.TransformerFactory
import javax.xml.transform.dom.DOMSource
import javax.xml.transform.stream.StreamResult
import org.xml.sax.InputSource

internal data class PlaybackOptions(val quality: String, val format: String?, val layout: String?, val spatial: Boolean?)

internal fun playbackOptions(quality: String, transcode: Boolean, spatial: Boolean): PlaybackOptions {
    val enabled = true.takeIf { transcode && spatial }
    return if (!transcode || quality == "original") PlaybackOptions("original", "original", null, enabled)
    else PlaybackOptions(quality, null, "2", enabled)
}

internal fun PlaybackDescriptor?.useDash(failed: Boolean = false) =
    !failed && this != null && !manifest.isNullOrBlank() && drm == "clearkey" && keys.isNotEmpty()

internal fun clearKeyResponse(keys: Map<String, String>): String {
    require(keys.size in 1..16)
    fun encode(hex: String): String {
        require(hex.matches(Regex("[a-fA-F0-9]{32}")))
        val bytes = ByteArray(16) { hex.substring(it * 2, it * 2 + 2).toInt(16).toByte() }
        return Base64.getUrlEncoder().withoutPadding().encodeToString(bytes)
    }
    return keys.entries.joinToString(",", """{"keys":[""", "]}") { (kid, key) ->
        """{"kty":"oct","k":"${encode(key)}","kid":"${encode(kid)}","alg":"A128CTR"}"""
    }
}

internal fun normalizeMpd(xml: String, base: String): String {
    require(xml.length <= 256 * 1024 && !xml.contains("<!DOCTYPE", ignoreCase = true))
    val doc = DocumentBuilderFactory.newInstance().apply {
        isNamespaceAware = true
        isExpandEntityReferences = false
    }.newDocumentBuilder().apply {
        setEntityResolver { _, _ -> throw org.xml.sax.SAXException("Referencia externa") }
    }.parse(InputSource(StringReader(xml)))
    val root = doc.documentElement
    require(root.localName == "MPD" && root.getAttribute("type") != "dynamic")
    val urls = doc.getElementsByTagNameNS("*", "BaseURL")
    if (urls.length == 0) {
        val node = doc.createElementNS(root.namespaceURI, "BaseURL")
        node.textContent = base
        root.insertBefore(node, root.firstChild)
    } else {
        for (i in 0 until urls.length) {
            val node = urls.item(i)
            node.textContent = URI(base).resolve(node.textContent.trim()).toASCIIString()
        }
    }
    val out = StringWriter()
    TransformerFactory.newInstance().newTransformer().transform(DOMSource(doc), StreamResult(out))
    return out.toString()
}

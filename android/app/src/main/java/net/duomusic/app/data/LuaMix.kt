package net.duomusic.app.data

/**
 * Selección de DJ Lua en el contrato nuevo del servidor Rust: el modelo solo devuelve búsquedas (`queries`) y el
 * cliente elige las pistas de su catálogo autorizado. Es local a la sesión (no crea colecciones en el servidor).
 */
object LuaMixes {
    private val map = java.util.concurrent.ConcurrentHashMap<String, LuaMix>()
    fun put(m: LuaMix) { map[m.id] = m }
    fun get(id: String): LuaMix? = map[id]
    fun clear() = map.clear()
}

object LuaMixBuilder {
    const val MAX_PROMPT = 200
    const val MAX_QUERIES = 5

    private fun clean(s: String) = s.replace('\n', ' ').trim().replace(Regex("\\s+"), " ")

    /** El servidor nuevo solo recibe el texto escrito (máx. 200 caracteres). La canción de referencia se añade al texto. */
    fun prompt(raw: String, seed: Track?): String {
        val text = clean(raw)
        val value = if (seed != null) {
            val reference = "«${clean(seed.title)}» de ${clean(seed.artist)}"
            val lower = text.lowercase()
            val asksLike = text.isEmpty() || lower.contains("esta canción") || lower.contains("esta cancion")
            if (asksLike) "Música parecida a $reference" else "$text. Toma como referencia $reference"
        } else text
        return value.take(MAX_PROMPT).trim()
    }

    fun title(prompt: String): String {
        val clean = prompt.trim()
        if (clean.isEmpty()) return "DJ Lua"
        return "Lua · " + if (clean.length > 42) clean.take(41) + "…" else clean
    }

    /** Reparte las pistas de cada búsqueda en ronda (una de cada consulta), sin duplicados y con tope. */
    fun interleave(lists: List<List<Track>>, perQuery: Int = 6, limit: Int = 50): List<Track> {
        val capped = lists.map { it.take(perQuery) }
        val longest = capped.maxOfOrNull { it.size } ?: 0
        val seen = HashSet<String>()
        val out = ArrayList<Track>()
        for (index in 0 until longest) {
            for (list in capped) {
                if (index >= list.size) continue
                val track = list[index]
                if (track.id.isEmpty() || track.title.isEmpty() || !seen.add(track.id)) continue
                out.add(track)
                if (out.size >= limit) return out
            }
        }
        return out
    }
}

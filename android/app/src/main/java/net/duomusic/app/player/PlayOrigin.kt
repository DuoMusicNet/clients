package net.duomusic.app.player

import kotlinx.serialization.Serializable

/**
 * Página que inició la reproducción (la «ruta de origen» de iOS 2.6): se guarda con la cola y la
 * posición, se muestra en el reproductor y se recupera al reabrir la app.
 * `kind`: album | artist | playlist | local | liked | ai (colección de Lua/radio).
 */
@Serializable data class PlayOrigin(val kind: String, val id: String, val title: String) {
    companion object {
        fun album(id: String, title: String) = PlayOrigin("album", id, title)
        fun artist(id: String, title: String) = PlayOrigin("artist", id, title)
        fun playlist(id: String, title: String) = PlayOrigin("playlist", id, title)
        fun local(id: String, title: String) = PlayOrigin("local", id, title)
        fun liked() = PlayOrigin("liked", "liked", "Canciones que te gustan")
        fun ai(id: String, title: String) = PlayOrigin("ai", id, title)
        /** Selección local de DJ Lua (servidor Rust); el contenido vive en `LuaMixes`. */
        fun lua(id: String, title: String) = PlayOrigin("lua", id, title)
    }
}

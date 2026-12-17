package net.duomusic.app.player

/** Main-thread context shared with the playback service. Never contains a token. */
object RadioState {
    var epoch = 0; private set
    var id: String? = null
    var batch = 0
    /** «radio» o «dj»: eligen la ruta de continuación (/radios o /dj) en Autoplay. */
    var kind = "radio"
    var owner = ""
    var generation = -1
    /** Ids ya incorporados a la cola de Lua: su ampliación añade solo lo nuevo (y no readmite lo quitado). */
    val seen = mutableSetOf<String>()
    /** Radio silenciosa de Buscar preparándose: Autoplay no debe lanzar la reproducción automática genérica. */
    var preparing = false
    fun clear() { epoch++; id = null; batch = 0; kind = "radio"; owner = ""; generation = -1; seen.clear(); preparing = false }
}

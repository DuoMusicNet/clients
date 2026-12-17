package net.duomusic.app.ui

import android.content.Context

/**
 * Duraciones de animación del sistema (`config_shortAnimTime` / `config_mediumAnimTime`, 200 y 400 ms en Android estándar).
 * Compose además las multiplica por la «escala de duración de animación» del sistema.
 */
object SysAnim {
    var short = 200; private set
    var medium = 400; private set

    fun init(ctx: Context) {
        short = ctx.resources.getInteger(android.R.integer.config_shortAnimTime)
        medium = ctx.resources.getInteger(android.R.integer.config_mediumAnimTime)
    }

    /** Rigidez de un muelle sin rebote que se asienta (al 1 %) en [ms]: así los gestos con inercia duran lo mismo que el sistema. */
    fun stiffness(ms: Int): Float { val w = 6.6f / (ms / 1000f); return w * w }
}

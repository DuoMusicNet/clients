package net.duomusic.app.player

import android.os.Bundle
import androidx.media3.common.C
import androidx.media3.common.Player
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.ShuffleOrder.DefaultShuffleOrder

/**
 * Ediciones de la cola desde la app, aplicadas sobre el ExoPlayer del servicio
 * (el MediaController no puede llamar a setShuffleOrder por IPC, así que van
 * como comando de sesión «duomusic.queueEdit»).
 *
 * Las posiciones van dentro de las pendientes en el orden de reproducción real
 * (k = 0 es la primera tras la pista que suena). Con aleatorio activo se restaura
 * el orden de barajado tras cada cambio: la misma lógica que ConnectRemote usa
 * para las órdenes de la web (editQueue).
 */
@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
object QueueOps {
    const val COMMAND = "duomusic.queueEdit"
    const val OP_REMOVE = "remove"
    const val OP_MOVE = "move"
    const val OP_CLEAR = "clear"

    /** Bundle de petición para el comando de sesión. */
    fun request(op: String, values: Map<String, Int> = emptyMap()): Bundle =
        Bundle().apply { putString("op", op); values.forEach { (k, v) -> putInt(k, v) } }

    /** Aplica la edición. Devuelve null si se aplicó, o el motivo del rechazo. */
    fun edit(p: Player, args: Bundle): String? {
        val indices = orderedIndices(p)
        val cur = indices.indexOf(p.currentMediaItemIndex)
        if (cur < 0) return "No hay pista en reproducción"
        when (args.getString("op")) {
            OP_REMOVE -> {
                val pos = cur + 1 + args.getInt("pos")
                if (pos >= indices.size) return "Posición fuera de la cola"
                val removed = indices[pos]
                p.removeMediaItem(removed)
                if (p.shuffleModeEnabled) restore(p, indices.filterIndexed { i, _ -> i != pos }.map { if (it > removed) it - 1 else it })
            }
            OP_MOVE -> {
                val pf = cur + 1 + args.getInt("from")
                val pt = cur + 1 + args.getInt("to")
                if (pf == pt) return null
                if (pf >= indices.size || pt >= indices.size) return "Posición fuera de la cola"
                if (p.shuffleModeEnabled) {
                    val order = indices.toMutableList(); order.add(pt, order.removeAt(pf))
                    restore(p, order)
                } else p.moveMediaItem(indices[pf], indices[pt])
            }
            OP_CLEAR -> {
                if (cur == indices.size - 1) return null
                val removed = indices.drop(cur + 1).toSet()
                removed.sortedDescending().forEach { p.removeMediaItem(it) }
                if (p.shuffleModeEnabled) restore(p, indices.take(cur + 1).map { i -> i - removed.count { r -> r < i } })
            }
            else -> return "Operación desconocida"
        }
        return null
    }

    /** Índices de timeline en orden de reproducción real (aleatorio incluido, sin dar la vuelta). */
    private fun orderedIndices(p: Player): List<Int> {
        val tl = p.currentTimeline
        val out = ArrayList<Int>()
        var i = tl.getFirstWindowIndex(p.shuffleModeEnabled)
        while (i != C.INDEX_UNSET && out.size < 1001) { out.add(i); i = tl.getNextWindowIndex(i, Player.REPEAT_MODE_OFF, p.shuffleModeEnabled) }
        return out
    }

    private fun restore(p: Player, order: List<Int>) {
        (p as? ExoPlayer)?.setShuffleOrder(DefaultShuffleOrder(order.toIntArray(), System.nanoTime()))
    }
}

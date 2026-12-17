import Foundation

/// Selección de DJ Lua en el contrato nuevo: el modelo solo devuelve búsquedas (`queries`) y el cliente
/// elige las pistas de su catálogo autorizado. Es local a la sesión (no crea colecciones en el servidor).
struct LuaMix: Codable, Hashable, Identifiable {
    var id: String
    var prompt: String
    var title: String
    var queries: [String]
    var tracks: [Track]
}

enum LuaMixBuilder {
    static let maxPrompt = 200
    static let maxQueries = 5

    /// El servidor nuevo solo recibe el texto escrito (máx. 200 caracteres). La canción de referencia se añade al texto.
    static func prompt(_ raw: String, seed: Track?) -> String {
        func clean(_ s: String) -> String {
            s.replacingOccurrences(of: "\n", with: " ")
                .split(whereSeparator: { $0.isWhitespace })
                .joined(separator: " ")
        }
        let text = clean(raw)
        let value: String
        if let seed {
            let reference = "«\(clean(seed.title))» de \(clean(seed.artist))"
            let lower = text.lowercased()
            let asksLike = text.isEmpty || lower.contains("esta canción") || lower.contains("esta cancion")
            value = asksLike ? "Música parecida a \(reference)" : "\(text). Toma como referencia \(reference)"
        } else {
            value = text
        }
        return String(value.prefix(maxPrompt)).trimmingCharacters(in: .whitespacesAndNewlines)
    }

    static func title(_ prompt: String) -> String {
        let clean = prompt.trimmingCharacters(in: .whitespacesAndNewlines)
        if clean.isEmpty { return "DJ Lua" }
        return "Lua · " + (clean.count > 42 ? String(clean.prefix(41)) + "…" : clean)
    }

    /// Reparte las pistas de cada búsqueda en ronda (una de cada consulta), sin duplicados y con tope.
    static func interleave(_ lists: [[Track]], perQuery: Int = 6, limit: Int = 50) -> [Track] {
        let capped = lists.map { Array($0.prefix(perQuery)) }
        let longest = capped.map(\.count).max() ?? 0
        var seen = Set<String>()
        var out: [Track] = []
        for index in 0..<longest {
            for list in capped where index < list.count {
                let track = list[index]
                guard !track.id.isEmpty, !track.title.isEmpty, seen.insert(track.id).inserted else { continue }
                out.append(track)
                if out.count >= limit { return out }
            }
        }
        return out
    }
}

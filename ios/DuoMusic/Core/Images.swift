import ImageIO
import SwiftUI
import UIKit

/// Carátulas decodificadas y reducidas al tamaño de pantalla (ImageIO), con caché en memoria y descargas deduplicadas.
/// `AsyncImage` decodificaba el JPEG original (hasta 2000×2000 = 16 MB de bitmap) en el hilo principal y no cacheaba el resultado.
final class ImageStore: @unchecked Sendable {
    static let shared = ImageStore()
    private let cache = NSCache<NSString, UIImage>()
    private let lock = NSLock()
    private var inflight: [String: Task<UIImage?, Never>] = [:]

    init() { cache.totalCostLimit = 96 << 20 }
    func clearMemory() { cache.removeAllObjects() }

    private func key(_ url: URL, _ px: Int) -> NSString { "\(Settings.shared.profileKey)|\(px)|\(url.absoluteString)" as NSString }

    func cached(_ url: URL, px: Int) -> UIImage? { cache.object(forKey: key(url, px)) }

    func load(_ url: URL, px: Int) async -> UIImage? {
        let k = key(url, px)
        if let hit = cache.object(forKey: k) { return hit }
        let task: Task<UIImage?, Never> = lock.withLock {
            if let t = inflight[k as String] { return t }
            let t = Task.detached(priority: .userInitiated) { [self] () -> UIImage? in
                var img: UIImage?
                let profile = API.shared.profile
                let transport: URLSession?
                if profile.standalone {
                    if let own = profile.artwork(url.absoluteString), own == url {
                        transport = try? API.shared.protectedSession(for: url)
                    } else if url.scheme == "https", let host = url.host, host != URL(string: profile.origin)?.host {
                        transport = URLSession.shared      // imagen pública externa: nunca lleva el token
                    } else {
                        lock.withLock { _ = inflight.removeValue(forKey: k as String) }
                        return nil
                    }
                } else { transport = URLSession.shared }
                if let transport, let (data, resp) = try? await transport.data(from: url), (resp as? HTTPURLResponse)?.statusCode == 200 {
                    img = Self.downsample(data, maxPixel: px)
                }
                if let img { cache.setObject(img, forKey: k, cost: Int(img.size.width * img.size.height * img.scale * img.scale * 4)) }
                lock.withLock { _ = inflight.removeValue(forKey: k as String) }
                return img
            }
            inflight[k as String] = t
            return t
        }
        return await task.value
    }

    /// Precarga sin esperar (estantes que están a punto de verse).
    func prefetch(_ urls: [String], px: Int, limit: Int = 16) {
        for u in urls.prefix(limit) {
            guard !u.isEmpty, let url = URL(string: thumbURL(u, px: px)), cached(url, px: px) == nil else { continue }
            Task(priority: .utility) { _ = await load(url, px: px) }
        }
    }

    static func downsample(_ data: Data, maxPixel: Int) -> UIImage? {
        let opts: [CFString: Any] = [kCGImageSourceShouldCache: false]
        guard let src = CGImageSourceCreateWithData(data as CFData, opts as CFDictionary) else { return nil }
        let thumb: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceShouldCacheImmediately: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: maxPixel > 0 ? maxPixel : 2048,
        ]
        guard let cg = CGImageSourceCreateThumbnailAtIndex(src, 0, thumb as CFDictionary) else { return nil }
        return UIImage(cgImage: cg)
    }
}

/// Imagen remota: pinta al instante si ya está en memoria y aparece con un fundido si hay que descargarla.
struct RemoteImage: View {
    let url: String?
    var px: Int = 300
    @State private var image: UIImage?

    private var link: URL? { url.flatMap { $0.isEmpty ? nil : URL(string: thumbURL($0, px: px)) } }
    private var decodePx: Int { px > 0 ? px : 2048 }

    var body: some View {

        let _ = BodyCount.hit("RemoteImage")
        let hit = link.flatMap { ImageStore.shared.cached($0, px: decodePx) }
        ZStack {
            if let img = hit ?? image { Image(uiImage: img).resizable().scaledToFill().transition(.opacity) }
        }
        .task(id: link) {
            guard let link else { image = nil; return }
            if let c = ImageStore.shared.cached(link, px: decodePx) { image = c; return }
            image = nil
            if let img = await ImageStore.shared.load(link, px: decodePx), !Task.isCancelled {
                withAnimation(.easeOut(duration: 0.22)) { image = img }
            }
        }
    }
}

/// Colores dominantes de una carátula: dan el fondo del reproductor y el tinte de las fichas, como Apple Music.
enum Palette {
    private static let cache = NSCache<NSString, NSArray>()

    /// 4 colores (arriba-izq, arriba-der, abajo-izq, abajo-der) vivos y con brillo moderado.
    static func colors(for url: String?) async -> [UIColor]? {
        guard let url, !url.isEmpty, let link = URL(string: thumbURL(url, px: 96)) else { return nil }
        if let c = cache.object(forKey: link.absoluteString as NSString) as? [UIColor] { return c }
        guard let img = await ImageStore.shared.load(link, px: 96), let out = extract(img) else { return nil }
        cache.setObject(out as NSArray, forKey: link.absoluteString as NSString)
        return out
    }

    private static func extract(_ img: UIImage) -> [UIColor]? {
        guard let cg = img.cgImage else { return nil }
        let n = 16
        var px = [UInt8](repeating: 0, count: n * n * 4)
        // El contexto escribe en `px` al dibujar: el puntero tiene que seguir siendo válido durante TODO el uso del contexto
        // (`CGContext(data: &px…)` solo lo garantiza mientras dura la llamada al inicializador).
        let ok = px.withUnsafeMutableBytes { buf -> Bool in
            guard let ctx = CGContext(data: buf.baseAddress, width: n, height: n, bitsPerComponent: 8, bytesPerRow: n * 4,
                                      space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return false }
            ctx.interpolationQuality = .medium
            ctx.draw(cg, in: CGRect(x: 0, y: 0, width: n, height: n))
            return true
        }
        guard ok else { return nil }
        var out: [UIColor] = []
        for qy in 0..<2 { for qx in 0..<2 {
            var r = 0.0, g = 0.0, b = 0.0, wsum = 0.0
            for y in (qy * n / 2)..<((qy + 1) * n / 2) { for x in (qx * n / 2)..<((qx + 1) * n / 2) {
                let i = (y * n + x) * 4
                let rr = Double(px[i]) / 255, gg = Double(px[i + 1]) / 255, bb = Double(px[i + 2]) / 255
                let mx = max(rr, gg, bb), mn = min(rr, gg, bb)
                let w = 0.05 + (mx - mn) * 1.5       // los píxeles saturados pesan más que los grises
                r += rr * w; g += gg * w; b += bb * w; wsum += w
            } }
            var h: CGFloat = 0, s: CGFloat = 0, v: CGFloat = 0
            UIColor(red: r / wsum, green: g / wsum, blue: b / wsum, alpha: 1).getHue(&h, saturation: &s, brightness: &v, alpha: nil)
            if s > 0.12 { s = min(1, s * 1.25 + 0.05) }
            out.append(UIColor(hue: h, saturation: s, brightness: min(max(v, 0.30), 0.72), alpha: 1))
        } }
        return out
    }
}

extension UIColor {
    func mixed(_ o: UIColor, _ t: CGFloat) -> UIColor {
        var a: (CGFloat, CGFloat, CGFloat, CGFloat) = (0, 0, 0, 0), b = a
        getRed(&a.0, green: &a.1, blue: &a.2, alpha: &a.3); o.getRed(&b.0, green: &b.1, blue: &b.2, alpha: &b.3)
        return UIColor(red: a.0 + (b.0 - a.0) * t, green: a.1 + (b.1 - a.1) * t, blue: a.2 + (b.2 - a.2) * t, alpha: 1)
    }
}

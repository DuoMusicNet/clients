import XCTest

/// Gestos reales (XCUITest) para lo que no se puede simular desde la app: la barra de pestañas solo se minimiza al desplazar
/// con el dedo. Lo usa `uitest-rec.sh`, que graba el simulador mientras corre.
final class MiniPlayerUITests: XCTestCase {
    /// Baja y sube Inicio con el mini reproductor activo: la píldora pasa de compacta (junto a la barra minimizada) a ancha.
    func testMiniPlayerPillTransitions() {
        let app = XCUIApplication()
        let env = ProcessInfo.processInfo.environment
        app.launchArguments = ["-DebugPlay", env["DUO_PLAY"] ?? "BICHOTA KAROL G", "-DebugSecs", "90"]
        if let login = env["DUO_LOGIN"] { app.launchArguments += ["-AutoLogin", login] }
        app.launch()
        sleep(8)
        for _ in 0..<4 {
            app.swipeUp(velocity: .default); sleep(2)
            app.swipeDown(velocity: .default); sleep(2)
        }
    }

    /// Minimiza la barra desplazando Inicio y la expande tocando la casa (como en el aviso de error): la píldora no debe salirse.
    func testExpandByTappingHome() {
        let app = XCUIApplication()
        let env = ProcessInfo.processInfo.environment
        app.launchArguments = ["-DebugPlay", env["DUO_PLAY"] ?? "BICHOTA KAROL G", "-DebugSecs", "90"]
        if let login = env["DUO_LOGIN"] { app.launchArguments += ["-AutoLogin", login] }
        app.launch()
        sleep(8)
        for _ in 0..<5 {
            app.swipeUp(velocity: .default); sleep(2)
            app.tabBars.buttons.firstMatch.tap(); sleep(2)
        }
    }

    /// Igual pero dentro de una página (artista, luego álbumes de Inicio): tocar la casa vuelve a la raíz y expande a la vez.
    func testExpandByTappingHomeFromPage() {
        let app = XCUIApplication()
        let env = ProcessInfo.processInfo.environment
        app.launchArguments = ["-DebugPlay", env["DUO_PLAY"] ?? "BICHOTA KAROL G", "-DebugSecs", "120", "-DebugArtistQ", env["DUO_ARTIST"] ?? "FEID"]
        if let login = env["DUO_LOGIN"] { app.launchArguments += ["-AutoLogin", login] }
        app.launch()
        sleep(10)
        let cards = app.descendants(matching: .any).matching(NSPredicate(format: "identifier BEGINSWITH 'card.album.'"))
        for i in 0..<5 {
            app.swipeUp(velocity: .default); sleep(1)
            app.swipeUp(velocity: .default); sleep(2)
            app.tabBars.buttons.firstMatch.tap(); sleep(3)
            let c = cards.element(boundBy: i)
            if c.waitForExistence(timeout: 5) { c.tap(); sleep(3) }
        }
    }

    /// Como en el vídeo del aviso: con la barra minimizada se abre el reproductor desde la píldora compacta, se cierra (el zoom
    /// vuelve a la píldora) y se toca la casa. La píldora ancha no debe salirse por la izquierda.
    func testExpandAfterClosingPlayer() {
        let app = XCUIApplication()
        let env = ProcessInfo.processInfo.environment
        app.launchArguments = ["-DebugPlay", env["DUO_PLAY"] ?? "BICHOTA KAROL G", "-DebugSecs", "120"]
        if let login = env["DUO_LOGIN"] { app.launchArguments += ["-AutoLogin", login] }
        app.launch()
        sleep(8)
        let pill = app.buttons["Pausar"].firstMatch
        for _ in 0..<4 {
            app.swipeUp(velocity: .default); sleep(2)
            let f = pill.frame
            app.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: f.minX - 60, dy: f.midY)).tap(); sleep(3)
            app.swipeDown(velocity: .fast); sleep(2)
            app.tabBars.buttons.firstMatch.tap(); sleep(3)
        }
    }
}

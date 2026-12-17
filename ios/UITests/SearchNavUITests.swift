import XCTest

/// Entrar en un artista y en un álbum desde Buscar (transición) y tirar hacia abajo en la ficha del artista. Lo graba `uitest-rec.sh`.
final class SearchNavUITests: XCTestCase {
    func testOpenFromSearch() {
        let app = XCUIApplication()
        let env = ProcessInfo.processInfo.environment
        app.launchArguments = ["-DebugSearch", env["DUO_SEARCH"] ?? "KAROL G"]
        if let login = env["DUO_LOGIN"] { app.launchArguments += ["-AutoLogin", login] }
        app.launch()
        let top = app.buttons.matching(NSPredicate(format: "label CONTAINS 'Artista'")).firstMatch
        XCTAssertTrue(top.waitForExistence(timeout: 20))
        sleep(2)
        top.tap(); sleep(3)
        // Tirar hacia abajo en la ficha del artista (la foto no debe deformarse de golpe ni recargar)
        let from = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.35))
        from.press(forDuration: 0.1, thenDragTo: app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.8)), withVelocity: 300, thenHoldForDuration: 0.6)
        sleep(2)
        app.navigationBars.buttons.firstMatch.tap(); sleep(2)
        // Un álbum del estante «Álbumes»
        app.scrollViews.firstMatch.swipeUp(velocity: .slow); sleep(1)
        let album = app.buttons.matching(NSPredicate(format: "label CONTAINS[c] %@", env["DUO_ALBUM"] ?? "MAÑANA SERÁ")).firstMatch
        if album.waitForExistence(timeout: 5) { album.tap(); sleep(3) }
    }

    /// Como lo hace una persona: pestaña Buscar, escribir con el teclado abierto y tocar el primer resultado.
    func testTypeAndOpen() {
        let app = XCUIApplication()
        let env = ProcessInfo.processInfo.environment
        app.launchArguments = ["-DebugTab", "search"]
        if let login = env["DUO_LOGIN"] { app.launchArguments += ["-AutoLogin", login] }
        app.launch()
        let field = app.searchFields.firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: 20))
        field.tap(); field.typeText(env["DUO_SEARCH"] ?? "Rosalia")
        let top = app.buttons.matching(NSPredicate(format: "label CONTAINS 'Artista'")).firstMatch
        XCTAssertTrue(top.waitForExistence(timeout: 20))
        sleep(2)
        top.tap(); sleep(3)
        app.navigationBars.buttons.firstMatch.tap(); sleep(2)
        let album = app.buttons.matching(NSPredicate(format: "label CONTAINS 'Álbum'")).element(boundBy: 1)
        if album.waitForExistence(timeout: 5) { album.tap(); sleep(3) }
    }

    /// Tres tirones hacia abajo en la ficha del artista, manteniendo el dedo: la foto se estira con el dedo, sin saltos ni recarga.
    func testArtistPull() {
        let app = XCUIApplication()
        let env = ProcessInfo.processInfo.environment
        app.launchArguments = ["-DebugSearch", env["DUO_SEARCH"] ?? "KAROL G"]
        if let login = env["DUO_LOGIN"] { app.launchArguments += ["-AutoLogin", login] }
        app.launch()
        let top = app.buttons.matching(NSPredicate(format: "label CONTAINS 'Artista'")).firstMatch
        XCTAssertTrue(top.waitForExistence(timeout: 20))
        sleep(1); top.tap(); sleep(4)
        let sv = app.scrollViews.firstMatch
        for _ in 0..<3 {
            sv.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
                .press(forDuration: 0.05, thenDragTo: sv.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.95)), withVelocity: 250, thenHoldForDuration: 1.0)
            sleep(2)
        }
    }

    /// Lo mismo en una ficha abierta fuera de Buscar (empuje normal, sin zoom): la foto se estira y no hay «tirar para actualizar».
    func testArtistPullHome() {
        let app = XCUIApplication()
        let env = ProcessInfo.processInfo.environment
        app.launchArguments = ["-DebugArtistQ", env["DUO_SEARCH"] ?? "KAROL G"]
        if let login = env["DUO_LOGIN"] { app.launchArguments += ["-AutoLogin", login] }
        app.launch()
        sleep(10)
        let sv = app.scrollViews.firstMatch
        for _ in 0..<2 {
            sv.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
                .press(forDuration: 0.05, thenDragTo: sv.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.95)), withVelocity: 250, thenHoldForDuration: 1.0)
            sleep(2)
        }
    }
}

import XCTest

/// Playlists del artista al final de su ficha → abrir la «This Is» → guardarla → verla en Biblioteca y quitarla. Lo graba `uitest-rec.sh`.
final class ArtistPlaylistsUITests: XCTestCase {
    func testArtistPlaylistSaveAndLibrary() {
        let app = XCUIApplication()
        let env = ProcessInfo.processInfo.environment
        app.launchArguments = ["-DebugArtistQ", env["DUO_ARTIST"] ?? "Charlie Hijos Bastardos"]
        if let login = env["DUO_LOGIN"] { app.launchArguments += ["-AutoLogin", login] }
        app.launch()
        sleep(8)
        for _ in 0..<6 { app.swipeUp(velocity: .fast) }
        sleep(2)
        let header = app.staticTexts["Playlists del artista"]
        XCTAssertTrue(header.waitForExistence(timeout: 10))
        add(XCTAttachment(screenshot: app.screenshot()))
        let card = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'This Is'")).firstMatch
        XCTAssertTrue(card.waitForExistence(timeout: 5))
        card.tap(); sleep(4)
        let save = app.buttons["Guardar playlist"]
        let saved = app.buttons["Guardada · quitar de tu música"]
        if saved.waitForExistence(timeout: 6) { saved.tap(); sleep(2) }      // de una ejecución anterior
        XCTAssertTrue(save.waitForExistence(timeout: 10))
        save.tap(); sleep(2)
        XCTAssertTrue(app.buttons["Guardada · quitar de tu música"].exists)
        // La barra se minimizó al bajar la ficha: se vuelve arriba para tener las pestañas
        app.navigationBars.buttons.firstMatch.tap(); sleep(2)
        for _ in 0..<6 { app.swipeDown(velocity: .fast) }
        sleep(1)
        app.buttons["Biblioteca"].firstMatch.tap(); sleep(2)
        app.staticTexts["Listas de reproducción"].tap(); sleep(3)
        XCTAssertTrue(app.staticTexts["Guardadas"].waitForExistence(timeout: 5))
        let row = app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH 'This Is'")).firstMatch
        XCTAssertTrue(row.exists)
        row.swipeLeft(); sleep(1)
        app.buttons["Quitar"].tap(); sleep(3)
        XCTAssertFalse(app.staticTexts["Guardadas"].exists)
    }
}

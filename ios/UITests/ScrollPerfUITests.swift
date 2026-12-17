import XCTest

/// Recorrido con gestos reales para medir fluidez (`-DebugFrames` imprime los fotogramas perdidos por segundo y pantalla):
/// Inicio arriba y abajo, un álbum, la ficha de un artista, Buscar y el reproductor con la letra.
final class ScrollPerfUITests: XCTestCase {
    func testScrollPerf() {
        let app = XCUIApplication()
        let env = ProcessInfo.processInfo.environment
        app.launchArguments = ["-DebugFrames", "-DebugHangs", "-DebugBodies", "-DebugPlay", env["DUO_PLAY"] ?? "Si Antes Te Hubiera Conocido"]
        if let login = env["DUO_LOGIN"] { app.launchArguments += ["-AutoLogin", login] }
        app.launch()
        sleep(8)
        func flick(_ n: Int) {
            for _ in 0..<n { app.swipeUp(velocity: .fast); usleep(400_000) }
            for _ in 0..<n { app.swipeDown(velocity: .fast); usleep(400_000) }
        }
        print("[ui] inicio"); flick(5)
        // Primer álbum de la portada
        let card = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'card.album'")).firstMatch
        if card.waitForExistence(timeout: 5) { card.tap(); sleep(2); print("[ui] álbum"); flick(3); app.navigationBars.buttons.firstMatch.tap(); sleep(1) }
        // Buscar → artista
        app.buttons["Buscar"].firstMatch.tap(); sleep(1)
        let field = app.searchFields.firstMatch
        if field.waitForExistence(timeout: 5) {
            field.tap(); field.typeText("KAROL G\n")
            let top = app.buttons.matching(NSPredicate(format: "label CONTAINS 'Artista'")).firstMatch
            if top.waitForExistence(timeout: 15) { sleep(1); print("[ui] buscar"); flick(2); top.tap(); sleep(2); print("[ui] artista"); flick(4) }
        }
        // Reproductor con la letra
        app.buttons["Inicio"].firstMatch.tap(); sleep(1)
        let mini = app.otherElements.matching(NSPredicate(format: "identifier == 'miniPlayer'")).firstMatch
        if mini.exists { mini.tap() } else { app.coordinate(withNormalizedOffset: CGVector(dx: 0.4, dy: 0.86)).tap() }
        sleep(3); print("[ui] reproductor"); sleep(8)
    }
}

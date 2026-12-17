import XCTest

/// Tirar para actualizar en Inicio: al terminar, el contenido debe volver arriba (título grande visible). Lo graba `uitest-rec.sh`.
final class HomeRefreshUITests: XCTestCase {
    func testPullToRefreshReturnsToTop() {
        let app = XCUIApplication()
        let env = ProcessInfo.processInfo.environment
        if let login = env["DUO_LOGIN"] { app.launchArguments += ["-AutoLogin", login] }
        app.launch()
        sleep(8)
        for _ in 0..<3 {
            let from = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.3))
            from.press(forDuration: 0.05, thenDragTo: app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.75)), withVelocity: 600, thenHoldForDuration: 0.1)
            sleep(6)
            let shot = XCTAttachment(screenshot: app.screenshot()); shot.lifetime = .keepAlways; add(shot)
        }
    }

    /// Como en el aviso: un par de tirones seguidos, el segundo mientras el primero aún actualiza.
    func testDoublePull() {
        let app = XCUIApplication()
        let env = ProcessInfo.processInfo.environment
        if let login = env["DUO_LOGIN"] { app.launchArguments += ["-AutoLogin", login] }
        app.launchArguments += ["-DebugRefreshChanges"]
        app.launch()
        sleep(8)
        for round in 0..<3 {
            for _ in 0..<2 {
                app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.3))
                    .press(forDuration: 0.05, thenDragTo: app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.75)), withVelocity: 900, thenHoldForDuration: 0.05)
                usleep(round == 0 ? 300_000 : 900_000)
            }
            sleep(5)
            let shot = XCTAttachment(screenshot: app.screenshot()); shot.lifetime = .keepAlways; add(shot)
        }
    }

    /// Como en el vídeo del aviso: un tirón muy largo (casi toda la pantalla), manteniendo y soltando despacio.
    func testLongPull() {
        let app = XCUIApplication()
        let env = ProcessInfo.processInfo.environment
        if let login = env["DUO_LOGIN"] { app.launchArguments += ["-AutoLogin", login] }
        app.launch()
        sleep(8)
        for hold in [3.0, 5.0, 2.0] {
            app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.28))
                .press(forDuration: 0.05, thenDragTo: app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.98)), withVelocity: 700, thenHoldForDuration: hold)
            sleep(6)
            let shot = XCTAttachment(screenshot: app.screenshot()); shot.lifetime = .keepAlways; add(shot)
        }
    }
}

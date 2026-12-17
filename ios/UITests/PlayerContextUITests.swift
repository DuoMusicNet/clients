import XCTest

/// Al tocar el título del reproductor a pantalla completa se abre la página de donde sale la música.
/// Se usa una selección de Lua (el título es conocido por el panel) para no depender de tocar la píldora.
final class PlayerContextUITests: XCTestCase {
    func testPlayerTitleOpensLuaPlaylist() {
        let app = XCUIApplication()
        let env = ProcessInfo.processInfo.environment
        app.launchArguments = ["-DebugLua", env["DUO_LUA"] ?? "Noche de piano en casa", "-DebugOpenPlayer"]
        if let login = env["DUO_LOGIN"] { app.launchArguments += ["-AutoLogin", login] }
        app.launch()

        let close = app.buttons["Cerrar reproductor"]
        XCTAssertTrue(close.waitForExistence(timeout: 90), "Lua no llegó a abrir el reproductor")

        let title = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Reproduciendo de '")).firstMatch
        XCTAssertTrue(title.waitForExistence(timeout: 5), "el título no es un botón")
        title.tap()

        XCTAssertTrue(close.waitForNonExistence(timeout: 8), "el título debe cerrar el reproductor")
        XCTAssertTrue(app.buttons["Reproducir"].firstMatch.waitForExistence(timeout: 15), "debe abrir la playlist de Lua")
    }
}

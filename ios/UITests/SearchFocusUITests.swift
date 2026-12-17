import XCTest

/// Volver a tocar la pestaña Buscar estando en ella abre el teclado en el buscador.
final class SearchFocusUITests: XCTestCase {
    func testRetapSearchTabFocusesField() {
        let app = XCUIApplication()
        let env = ProcessInfo.processInfo.environment
        app.launchArguments = ["-DebugTab", "search"]
        if let login = env["DUO_LOGIN"] { app.launchArguments += ["-AutoLogin", login] }
        app.launch()
        XCTAssertTrue(app.searchFields.firstMatch.waitForExistence(timeout: 20))
        sleep(2)
        XCTAssertEqual(app.keyboards.count, 0, "al entrar no debe abrirse el teclado")
        // En iOS 26 la pestaña de búsqueda es el círculo aparte, abajo a la derecha (no aparece como botón en la jerarquía)
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.87, dy: 0.945)).tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5), "al volver a tocar Buscar debe abrirse el teclado")
        add(XCTAttachment(screenshot: app.screenshot()))
    }
}

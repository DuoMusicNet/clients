import XCTest

/// Guardar y quitar un álbum desde su página (`saved-albums` en la cuenta), empiece guardado o no. Termina como estaba.
final class SavedAlbumUITests: XCTestCase {
    func testToggleSavedAlbum() {
        let app = XCUIApplication()
        let env = ProcessInfo.processInfo.environment
        app.launchArguments = ["-DebugPush", "album:" + (env["DUO_ALBUM_ID"] ?? "amazon:B0H2ZQQH9G")]
        if let login = env["DUO_LOGIN"] { app.launchArguments += ["-AutoLogin", login] }
        app.launch()
        let remove = app.buttons["Quitar de la biblioteca"], add = app.buttons["Añadir a la biblioteca"]
        // Sea cual sea el estado de la cuenta: guardar, quitar y volver a dejarlo como estaba
        XCTAssertTrue(remove.waitForExistence(timeout: 20) || add.exists)
        let wasSaved = remove.exists
        for _ in 0..<2 {
            let b = remove.exists ? remove : add
            b.tap(); sleep(3)
        }
        XCTAssertEqual(remove.exists, wasSaved)
        if !wasSaved { add.tap(); sleep(3); XCTAssertTrue(remove.exists); remove.tap(); sleep(3) }
    }
}

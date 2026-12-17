# DuoMusic para escritorio

Cliente nativo de música en Rust para macOS, Windows y Linux. Usa Rust 1.98 con los componentes especificados en `rust-toolchain.toml`. En Debian o Ubuntu instala las bibliotecas de desarrollo de audio y de comunicación con el sistema.

```sh
sudo apt install build-essential pkg-config libasound2-dev libdbus-1-dev libudev-dev
```

Desde esta carpeta ejecuta las pruebas y abre la aplicación.

```sh
cargo test --locked --lib
cargo run --release --locked
```

En macOS, `bash scripts/bundle-macos.sh` crea `target/release/DuoMusic.app` con firma ad hoc local. La publicación comercial necesita su propia identidad y notarización.

## Perfiles de prueba

Para separar las preferencias de una sesión habitual puedes fijar `DUOMUSIC_PRIVATE_PREVIEW=1` al compilar. Para una prueba descartable puedes elegir un directorio con `DUOMUSIC_DATA_DIR` y evitar el llavero con `DUOMUSIC_NO_KEYCHAIN=1`. Usa solo credenciales de prueba con esta última opción.

Las pruebas ignoradas por defecto necesitan un servidor y, en algunos casos, salida de audio. Consulta [las pruebas del motor](tests/engine_live.rs) antes de ejecutarlas.

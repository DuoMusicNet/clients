<p align="center"><img src="site/assets/duomusic-logo.png" width="72" height="72" alt=""></p>

# DuoMusic Clients

Escucha música de tus propios servidores en Android, iOS y escritorio. Las aplicaciones permiten iniciar sesión con una cuenta general de DuoMusic o entrar directamente en un servidor por URL.

[![Pruebas](https://github.com/DuoMusicNet/clients/actions/workflows/ci.yml/badge.svg)](https://github.com/DuoMusicNet/clients/actions/workflows/ci.yml)
[![Licencia MIT](https://img.shields.io/badge/licencia-MIT-8758ed)](LICENSE)

[English](README.en.md) · [DuoMusic Server](https://github.com/DuoMusicNet/server) · [Escuchar en la web](https://web.duomusic.net/) · [Guía de la API](https://duomusic.net/desarrolladores)

## Elige tu aplicación

| Cliente | Tecnologías | Compilación |
| --- | --- | --- |
| [Android](android) | Kotlin, Compose y Media3 | Android 8 o posterior. JDK 17 y SDK 35. |
| [iPhone y iPad](ios) | SwiftUI y AVFoundation | Xcode 26, proyectos para iOS y CarPlay. |
| [Escritorio](desktop) | Rust, Iced y Symphonia | macOS, Windows y Linux. |
| [Sitio público](site) | HTML, CSS y JavaScript | Portada, descargas y explorador de la API de DuoMusic. |

Las versiones de desarrollo compilan con sus propios identificadores. Los binarios de prueba y las credenciales de distribución se mantienen fuera del repositorio. El reproductor alojado de `web.duomusic.net` y la implementación del servicio de cuentas se gestionan por separado.

## Conectar una biblioteca

1. Si administras tu propia música, instala [DuoMusic Server](https://github.com/DuoMusicNet/server) y añade una cuenta local. Si te han invitado a un servidor, acepta la invitación desde [Mis servidores](https://web.duomusic.net/servers).
2. Para la **cuenta general**, inicia la vinculación desde la app. Revisa el nombre del dispositivo al aprobar el acceso en el navegador y elige una biblioteca.
3. Para **conectarte por URL**, indica el origen HTTPS del servidor y usa las credenciales locales. Las bibliotecas de cada cuenta están separadas.
4. Si necesitas escuchar sin Internet, guarda antes la música disponible para descargar. El nodo y cada módulo determinan los permisos.

Con Connect puedes elegir el equipo que reproduce. En una Jam, el anfitrión elige si se escucha en una salida o en varios dispositivos. **Comunidad** permite seguir perfiles y artistas y encontrar playlists compartidas. Cada persona busca coincidencias en su propio servidor.

## Desarrollo

- [Compilación y pruebas](CONTRIBUTING.md)
- [Ejemplos de integración con Cast, Last.fm y ListenBrainz](services/README.md)
- [Contratos de API usados en la vista previa](docs/contracts)
- [Avisos de licencias y recursos](NOTICE.md)

El código propio se distribuye con [licencia MIT](LICENSE). Las muestras y marcas se documentan aparte.

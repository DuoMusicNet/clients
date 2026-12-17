# DuoMusic para iOS y CarPlay

Instala Xcode 26 y [XcodeGen](https://github.com/yonaskolb/XcodeGen). Los archivos `project.yml` y `project-carplay.yml` describen los proyectos. Desde esta carpeta ejecuta los siguientes comandos.

```sh
xcodegen generate --spec project.yml
xcodegen generate --spec project-carplay.yml
open DuoMusic.xcodeproj
```

Elige el esquema **DuoMusic** y un simulador iOS 26. Para probar una instalación en un dispositivo elige tu equipo de desarrollo y un identificador de aplicación disponible desde Xcode. La variante de CarPlay utiliza el permiso de audio de CarPlay del equipo de Apple. Los perfiles de firma y los productos generados se excluyen del repositorio.

Para validar los modelos, la cola, los permisos, las copias interrumpidas y Jam en macOS, ejecuta desde esta carpeta los scripts de `Tests`.

```sh
for test in Tests/test-*.sh; do bash "$test"; done
```

Puedes acceder con tu cuenta de DuoMusic (usuario y contraseña de la plataforma) o con la URL HTTPS y tu cuenta de un servidor. Si tu cuenta de DuoMusic tiene varios servidores, elíguelo en Ajustes. **Biblioteca → Comunidad** muestra playlists y perfiles.

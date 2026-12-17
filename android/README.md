# DuoMusic para Android

Usa JDK 17, Android SDK 35 y el Gradle Wrapper incluido. El nivel mínimo es Android 8. Para empezar abre esta carpeta en Android Studio o ejecuta desde ella lo siguiente.

```sh
./gradlew testDebugUnitTest assembleDebug lintDebug
```

El APK local se genera en `app/build/outputs/apk/debug/`. El identificador de depuración es `net.duomusic.app.community.debug`. Se instala por separado de las anteriores versiones de prueba y conserva sus propios datos. Las compilaciones de distribución no usan la identidad de firma de depuración.

## Prueba rápida

1. Elige la cuenta general o el origen HTTPS de un servidor propio.
2. Busca un álbum, reproduce una pista y abre los dispositivos disponibles.
3. En **Biblioteca → Comunidad** abre una playlist compartida y busca las canciones en las fuentes a las que tienes acceso.
4. Guarda una selección permitida para escucharla sin red. Las descargas se autorizan por cuenta y biblioteca.

El proyecto incluye Media3, controles de reproducción y navegación de la biblioteca para el coche. Las pruebas físicas en un vehículo se realizan por separado.

# Desarrollo y pruebas

Cada aplicación se puede compilar de forma independiente. Para probar el inicio de sesión usa un servidor aislado y cuentas desechables. Mantén fuera de los informes los códigos de vínculo, las cookies, las notas de usuarios y las rutas de archivos personales.

| Componente | Comprobación local |
| --- | --- |
| Android | En `android` ejecuta `./gradlew testDebugUnitTest assembleDebug lintDebug`. |
| iOS | En `ios` ejecuta `for test in Tests/test-*.sh; do bash "$test"; done` y genera los dos proyectos. |
| Escritorio | En `desktop` ejecuta `cargo test --locked --lib`. |
| Portada | En la raíz ejecuta `npm ci --ignore-scripts`, `npx playwright install chromium` y `npm test`. |
| Integraciones | En la raíz ejecuta `npm run test:cast` y `python3 -m unittest discover -s services/scrobble -p 'test_*.py'`. |

Las pruebas del sitio usan un servidor HTTP temporal en `127.0.0.1:4180`. Cierra cualquier vista previa que hayas iniciado tú mismo en ese puerto. Los ensayos de Cast y de historial incluidos en la integración continua usan respuestas simuladas.

Las verificaciones de iOS, CarPlay y macOS comparten una máquina en GitHub Actions. El flujo manual permite elegir un Mac con Apple Silicon o Intel. Ambas opciones utilizan la misma configuración de pruebas y compilación sin firma de distribución.

## Proponer cambios

1. Indica el cliente, el sistema operativo y la función que quieres modificar.
2. Prueba los modos de cuenta general y servidor por URL si el cambio afecta a la sesión.
3. Si añades una función de reproducción, comprueba los permisos, la cola y el cambio de dispositivo.
4. Usa contenido generado o propio. Incluye la procedencia de los recursos y las condiciones de uso de terceros.

Las etiquetas de versión publican el código fuente tras las pruebas. Las compilaciones de distribución siguen un proceso separado. No añadas perfiles de firma a Git.

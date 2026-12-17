# Integraciones privadas de DuoMusic

Estos dos conectores son para probar con música de prueba y una cuenta propia. No se inician al instalar DuoMusic Server y no forman parte del portal público.

## Historial para Last.fm y ListenBrainz

El puente de `scrobble` se ejecuta con Python 3.11 o posterior. Usa una exportación de **Ajustes → Historial y privacidad → Exportar JSON**. Puedes hacer la prueba en tu ordenador sin claves ni conexión al proveedor.

```sh
cd scrobble
python3 -m unittest -v
python3 escuchas.py --archivo /ruta/escuchas.json --servicio lastfm --servicio listenbrainz
```

El programa muestra cuántas escuchas serían aptas. Aplica la [regla de tiempo de Last.fm](https://www.last.fm/ja/api/scrobbling) a los dos destinos. Una canción debe durar más de 30 segundos y debe haberse escuchado al menos la mitad o cuatro minutos, lo que ocurra antes. Las pruebas usan funciones de envío simuladas.

Para probar con el nodo propio en vez de un archivo, el argumento `--nodo` admite un origen HTTPS. Usa un token de sesión de música de la cuenta de prueba en `DUOMUSIC_MUSIC_TOKEN`. El programa solicita `GET /api/v1/library/listening/events` en ese origen y no sigue redirecciones. No uses la cuenta de administración ni el token de un complemento. No hay un proceso en segundo plano.

El envío a un proveedor real requiere una decisión expresa del operador. Solo se produce al añadir `--enviar`. Revisa antes el archivo, el destino, la cantidad y los permisos. Se envían artista, título, álbum, duración y hora de inicio. El servidor de música, las credenciales de DuoMusic, los dispositivos, las portadas y las rutas de archivos quedan fuera del mensaje. Configura únicamente las variables del proveedor elegido, en un almacén privado.

| Destino | Variables | Contrato |
| --- | --- | --- |
| Last.fm | `LASTFM_API_KEY`, `LASTFM_SECRET`, `LASTFM_SESSION` | [track.scrobble](https://www.last.fm/es/api/show/track.scrobble) y [firma de peticiones](https://www.last.fm/fr/api/authspec) |
| ListenBrainz | `LISTENBRAINZ_TOKEN` | [Envío de escuchas](https://listenbrainz.readthedocs.io/en/latest/users/api/core.html) y [estructura JSON](https://listenbrainz.readthedocs.io/en/latest/users/json.html) |

`--limite` acepta entre 1 y 50 escuchas por ejecución y servicio. Las confirmaciones se registran en `~/.duomusic/escuchas.sqlite`. Usa un archivo `--estado` diferente para cada cuenta externa. Si se corta una conexión justo después de aceptar un envío, comprueba el historial del proveedor antes de repetirlo. La herramienta conserva las operaciones sin confirmar.

## Google Cast

El laboratorio de `cast` funciona en el equipo de música con un único perfil de prueba. Emplea un [emisor web de Google Cast](https://developers.google.com/cast/docs/web_sender/integrate) y un [receptor web personalizado](https://developers.google.com/cast/docs/web_receiver/basic). Necesitas un ID privado registrado, un dispositivo de prueba y un origen HTTPS independiente del portal y de la interfaz administrativa. El receptor de Google carga el SDK al abrirse. El emisor lo solicita tras vincularlo.

1. En el nodo crea un entorno de Python privado, instala `requirements.txt` y asigna `DUOMUSIC_MUSIC_TOKEN` mediante un gestor de secretos. Debe ser una sesión de prueba del nodo local con Connect y permiso de conversión a MP3.
2. Configura un proxy HTTPS en la red privada para el puerto de bucle local 8338. Conserva `Host` y `Origin`, limita el acceso a los equipos de prueba y desactiva caché y registro de contenido sensible. La dirección del receptor es `/receiver.html` en ese mismo origen.
3. Ejecuta `python3 nodo_cast.py --origin https://cast.ejemplo.net --app-id ID_DE_PRUEBA` en una terminal privada, sustituyendo el dominio y el identificador de ocho caracteres hexadecimales. El puerto del nodo se puede indicar con `--node-port`.
4. Abre el origen privado desde el navegador, introduce el código de la terminal antes de cinco minutos, pulsa **Elegir dispositivo**, busca una canción y elige una pista.
5. Comprueba **Actividad** y cambia entre pausa y reproducción. Al terminar, desconecta Cast y detén el proceso. Revoca la sesión de prueba.

El reproductor reclama una salida antes de abrir el audio. Un receptor obtiene una autorización de un solo uso, válida durante 45 segundos, que canjea por una cookie privada limitada a una pista. El servidor renueva el permiso cada vez que recibe el estado del receptor, hasta que se detiene o pasan 30 segundos sin muestras. Los rangos de audio salen del propio equipo de música. El servicio web de DuoMusic no intermedia el audio.

Para repetir la prueba local sin Cast, configura `RUST_CORE_BIN` con la ruta del binario para tu arquitectura, instala FFmpeg y ejecuta `python3 -m unittest -v` desde `cast`. El ensayo usa una cuenta efímera, un nodo real, un audio generado y un receptor simulado. Verifica acceso, búsqueda, permisos de una sola pista, rangos, informe de reproducción por Connect y retirada del permiso.


El ensayo adicional `node --test web.test.cjs` desde `cast` requiere Playwright y Chromium disponibles en el entorno de pruebas. Utiliza interfaces simuladas del SDK, comprueba la vinculación, la búsqueda y el canje del permiso, y verifica que el receptor no conserve la autorización temporal en la URL de audio. No necesita conexión a Google.

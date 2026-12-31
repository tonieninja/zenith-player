# Política de privacidad

Esta es una versión resumida en español. La completa y vinculante es la [versión en inglés](/privacy/), que detalla cada conexión.

## En resumen

- No hay cuenta de Zenith, ni analíticas, ni anuncios.
- Tus datos se quedan en tu ordenador. Solo dos cosas llegan a un servidor del autor: un informe tras un fallo o un bloqueo y un recuento de instalaciones, una vez por versión. Ambos vienen activados y se desactivan con un solo interruptor.
- Zenith se conecta a YouTube Music, a las fuentes de letras y a GitHub. Lo demás solo ocurre si lo activas o lo usas.

## Lo que se queda en tu ordenador

Ajustes, favoritos, historial de escucha, descargas, portadas y letras guardadas, complementos y un registro de hasta 2 MB. El registro no contiene cookies, tokens, direcciones de correo ni tu nombre de usuario. En una sesión privada no se guarda en el disco.

Al iniciar sesión en Google, las cookies de la sesión se guardan en un archivo cifrado con tu cuenta de Windows, el Llavero de macOS, GNOME Keyring o KWallet. En Linux sin un almacén de claves el archivo no está cifrado, y los ajustes lo indican. Las cookies solo se envían a Google y YouTube.

Para borrarlo todo, cierra la sesión y elimina las carpetas de Zenith. Las rutas están en la [versión en inglés](/privacy/#data-on-your-computer).

## Lo que Zenith envía sin que actives nada

- YouTube Music y Google: tus peticiones y, si has iniciado sesión, tus cookies de Google. YouTube pide un token antes de reproducir, así que Zenith abre un reproductor vacío de YouTube en una ventana oculta. Esa página no recibe tus cookies de inicio de sesión.
- Fuentes de letras: título, artista y duración de la canción. YouTube Music y Unison reciben también su identificador de YouTube. Cada fuente tiene su propio interruptor.
- GitHub: búsqueda y descarga de actualizaciones y de arreglos para YouTube. Si GitHub no responde, Zenith pregunta a zenithplayer.me.

## Lo que solo ocurre cuando lo usas

- Los servicios conectados, como Last.fm, ListenBrainz, Spotify, Discord o tu propio servidor de música, reciben lo que escuchas o pides.
- Pegar un enlace en el buscador o importar una lista es una petición al servicio del que viene el enlace. El reconocimiento de canciones envía a Shazam una huella de audio, no la grabación.
- La sala de escucha, el mando por internet y la biblioteca compartida pasan cifrados por ntfy.sh o por tu servidor, que ve la dirección IP pero no el contenido.
- Un altavoz o un televisor recibe la dirección del audio, el título y la portada.
- La traducción de letras envía los versos al Traductor de Google.
- Las letras que envías a bases públicas y los comentarios de YouTube los ve todo el mundo.
- El karaoke y las demás funciones con micrófono trabajan en tu ordenador. No graban ni envían nada.

Cada servicio tiene su propia política de privacidad. La [lista completa de conexiones](/privacy/#network-connections) está en inglés.

## Informes de fallos y recuento de instalaciones

Si Zenith falla o se bloquea durante más de 10 segundos, al abrirlo de nuevo envía un informe a crash.zenithplayer.me, un pequeño servidor de tonieninja. Puedes desactivarlo en el instalador de Windows, en la primera pantalla o en los ajustes. Una sesión privada nunca envía informes.

- El informe incluye la versión de Zenith y del sistema, el tipo de procesador, las tarjetas gráficas, el punto del código donde falló, los complementos activos y las últimas 80 líneas del registro, sin rutas, enlaces, direcciones de correo, cookies ni identificadores de canciones. A veces lleva también un volcado de memoria del hilo que falló, del que se borra todo salvo las direcciones de código.
- El recuento de instalaciones incluye la versión de Zenith y del sistema, el tipo de procesador y si fue una instalación nueva o una actualización. No lleva ningún identificador.
- El servidor no registra direcciones IP. Los informes se borran a los 30 días, solo sirven para corregir errores y no se venden ni se comparten.

La base legal es el interés legítimo en que la aplicación funcione (art. 6.1.f del RGPD). Nada en un informe apunta a ti, así que no se puede encontrar ni borrar uno concreto a petición.

## Sitio web y extensión del navegador

zenithplayer.me no usa cookies ni analíticas y no carga nada de otros sitios. La única excepción es la página del mando por internet. El sitio está en GitHub Pages, y GitHub guarda registros del servidor con direcciones IP.

La extensión Open in Zenith solo funciona en páginas de YouTube y no envía nada por la red.

## Contacto

privacy@zenithplayer.me (tonieninja). En la UE también puedes reclamar ante tu autoridad de protección de datos.

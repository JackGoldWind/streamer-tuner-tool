<p align="center"><img src="src-tauri/icons/icon.png" width="112" alt=""></p>
<h1 align="center">Streamer Tuner Tool</h1>
<p align="center">Juega y transmite con fluidez: elige tu meta de FPS y descubre qué la frena.<br>
<i>Play and stream smoothly: pick your FPS goal and find out what is holding you back.</i></p>
<p align="center"><b><a href="#español">Español</a> · <a href="#english">English</a></b></p>
<p align="center">
  <a href="https://github.com/JackGoldWind/streamer-tuner-tool/releases/latest"><b>Descargar / Download</b></a> ·
  <a href="CHANGELOG.md">Novedades / Changelog</a> ·
  <a href="PLAN.md">Plan / Roadmap</a> ·
  <a href="https://ko-fi.com/jackgoldwind">Ko‑fi</a>
</p>

![Informe de un directo · Stream report](docs/capturas/directos.jpg)

<sub>Datos de ejemplo · Sample data</sub>

# Español

## Qué hace

- **Perfiles por juego.** Guarda cómo juegas, para solo jugar o para directo, prueba cada perfil y compara los FPS. También puedes partir de lo que les funciona a otras personas con tu misma gráfica.
- **Optimizar.** Ves los ajustes que tiene el juego ahora. Elige un preset (mejor imagen, equilibrado o más fluidez) o cambia cada uno a mano, y puedes deshacerlo.
- **A tu gusto.** Tres pantallas de Inicio, cinco colores y solo las partes que uses.
- **Tus juegos instalados.** Búscalos por nombre, de Steam, Epic, GOG, Xbox y otras tiendas, o añádelos con su .exe, y ajústalos sin abrirlos.
- **Ajustes de NVIDIA por juego.** 110 ajustes explicados, también los que NVIDIA no enseña (Resizable BAR, Smooth Motion, RTX HDR…), con buscador, presets listos y los tuyos propios, con copia y vuelta atrás.
- **Ajustes del juego.** Cambia resolución, escalado, texturas, sombras, límite de FPS y más en juegos de Unreal, de Unity y muchos otros, con presets, tus propias combinaciones o lo que usan otros con tu gráfica.
- **DLSS, FSR y HDR.** Instala, actualiza y configura OptiScaler, DLSS Enabler y RenoDX. En juegos sin DLSS ni FSR, prepara Lossless Scaling o instala Magpie.
- **Mods por juego.** Busca y descarga mods de GameBanana, Nexus Mods y Modrinth (Minecraft), y trae los que bajes de cualquier página, con su imagen. Descarga las herramientas que pida cada juego (REFramework, UE4SS, Reloaded-II…) y guárdalos en perfiles, por copia o por enlaces. Conserva los originales para volver a vainilla y avisa si el juego lleva antitrampas.
- **Optimizar Windows.** Modo Juego, plan de energía, monitor, memoria y programas que se abren solos: cómo están, qué conviene y vuelta atrás.
- **Ajustes de VR.** Frecuencia, resolución general y de cada juego, y Steam Link, con combinaciones listas.
- **Metas de FPS.** Elige una meta (60, 90, 120, 144, VR…) o crea el tuyo, también por juego. Te dice si lo cumples y qué lo impide: gráfica, VRAM, procesador, un límite puesto u OBS.
- **Revisión antes de transmitir.** Un botón comprueba OBS, micrófono, disco, subida y programas, y te dice qué arreglar.
- **Avisos durante el directo.** Si algo empeora, te avisa sin poner nada encima del juego.
- **Informe de cada directo.** Mientras transmites apunta FPS, OBS, gráfica y programas. Al terminar te dice qué falló, a qué hora y por qué, con los tirones de ese rato, y lo compara con el directo anterior del mismo juego.
- **Tus programas.** Revisa lo que tienes abierto (Discord, navegador, bots, alertas, fondos animados…) y aconseja qué ajustar.
- **OBS.** Lee tu configuración, aconseja resolución, bitrate y codificador, y puede aplicarlos con copia de seguridad. Mide cuánto tarda cada fuente y resume tus últimos directos.
- **Tirones.** Busca la causa de cada tirón en un juego o en todo el PC, con [Stuttometer](https://github.com/xdr0p/stuttometer), y prepara los shaders antes de jugar con [SCSKiller](https://github.com/BlueHeisenberg/SCSKiller), que se instala aparte.
- **VR.** Conexión de las gafas, mods de VR y ajustes. Lo más probado es Quest 2 con Steam Link.
- **Directo vertical.** Reconoce Aitum Vertical y Aitum Multistream.

## Qué necesitas

- Windows 10 u 11 de 64 bits.
- OBS Studio con el servidor WebSocket activado (Herramientas → Ajustes del servidor WebSocket).
- [RivaTuner (RTSS)](https://www.guru3d.com/download/rtss-rivatuner-statistics-server-download/) abierto, para leer los FPS del juego. Es opcional: también puede darlos Stuttometer, que viene con la app y pide permiso de administrador.
- Gráfica NVIDIA, AMD o Intel. Con NVIDIA se ven todos los datos; con AMD e Intel falta la temperatura y aún no está probado en un PC real.

## Instalar

1. Descarga el archivo `.exe` de la [última versión](https://github.com/JackGoldWind/streamer-tuner-tool/releases/latest).
2. Ábrelo. Windows puede avisar de «editor desconocido», porque la app no está firmada. Comprueba que la descargaste de esta página antes de continuar. Elige español o inglés.
3. Sigue la bienvenida y elige un juego en «Juegos». Para medir en directo, entra en «Directo».
4. Pulsa «Revisar antes de transmitir».
5. Deja la app abierta mientras transmites. El informe aparece en «Directos».

## Privacidad

- No tiene cuentas ni publicidad.
- **Compartir resultados es voluntario** y está apagado hasta que aceptas. Si aceptas, envía el juego, tu gráfica, procesador, memoria y gafas, los ajustes del directo o del juego (resolución, gráficos, escalado y si usas mods), cómo fue y tu opinión de los perfiles de la comunidad. Nunca tu nombre, canal, claves, archivos ni los nombres y apuntes de tus perfiles. Puedes ver antes qué se envía y borrarlo después. Los datos los recibe un servidor en Cloudflare, con el código en [`servidor/`](servidor/), que añade el día en que llegan; tu dirección de internet se usa solo para frenar abusos y no se guarda. Se publican en la rama [`datos`](../../tree/datos) solo los ajustes con al menos 3 equipos, y las pruebas que tú decides publicar con su botón: esas se ven tal cual, con los ajustes gráficos del juego, aunque seas el único.
- Solo se conecta a internet para buscar juegos y mods de VR (Steam y la base de datos de Rai Pal), para buscar mods en Nexus Mods, GameBanana o Modrinth cuando entras en la pestaña Mods y bajar los que elijas de GameBanana o Modrinth (envía el nombre del juego o, en Minecraft, su versión y su cargador, y lo que escribas) y sacar de ahí la imagen de un mod que traigas (envía su número), para bajar de GitHub y reshade.me los mods y las herramientas que instales, para abrir enlaces que pulses y, solo si lo activas, para preguntar a GitHub si hay versión nueva, compartir resultados y ver los de otros.
- Los informes de tus directos se guardan solo en tu PC.
- La prueba del micrófono solo lee el volumen que marca OBS. No graba tu voz.
- Tus claves de directo nunca se muestran ni se envían.
- Los cambios en OBS se hacen solo cuando los pides y con copia de seguridad.
- El permiso de administrador se pide solo para buscar tirones y para algún arreglo de VR.

## Compilar

Necesitas Node.js y Rust. Haz doble clic en `COMPILAR.bat`; el instalador queda en `instalador`.

## Apoyar

La app es gratis y completa para todos. Si te sirve, puedes [invitarme un Ko‑fi](https://ko-fi.com/jackgoldwind).
Los fallos y las ideas van en [Issues](https://github.com/JackGoldWind/streamer-tuner-tool/issues).

## Licencia y créditos

[GPL‑3.0](LICENSE). Incluye una copia de Stuttometer, de xdr0p (GPL‑3.0), con los cambios explicados en
[su nota](vendor/stuttometer/LEEME-VR-STREAM-TUNER.md). Los datos de mods de VR vienen de Rai Pal, de Raicuparta.
Las carpetas de ajustes y los programas de cada juego salen de [ludusavi-manifest](src-tauri/data/LEEME.md), de mtkennerly (MIT).
Los ajustes ocultos de NVIDIA salen de [nvidiaProfileInspector](src-tauri/data/LEEME.md), de Orbmu2k (MIT).
La lista de antitrampas sale de [AreWeAntiCheatYet](src-tauri/data/LEEME.md) y la de juegos con HDR, de [RenoDX](src-tauri/data/LEEME.md) (las dos MIT).
La app no incluye los mods: los baja de sus autores. [OptiScaler](https://github.com/optiscaler/OptiScaler) (GPL‑3.0), [DLSS Enabler](https://github.com/artur-graniszewski/DLSS-Enabler), [RenoDX](https://github.com/clshortfuse/renodx) (MIT), [ReShade](https://reshade.me) (BSD‑3) y [Magpie](https://github.com/Blinue/Magpie) (GPL‑3.0).
No tiene relación con ellos ni con Nexus Mods, GameBanana, Modrinth, Minecraft, SCSKiller, Reloaded-II, Lossless Scaling, las demás herramientas de mods, OBS, NVIDIA, Meta, Valve o Aitum.

![Pantalla de Inicio · Home screen](docs/capturas/inicio.jpg)

<sub>Datos de ejemplo · Sample data</sub>

---

# English

> The app is in English and Spanish. Pick the language in the installer; change it later in Settings.

![Game page](docs/capturas/game-en.jpg)

<sub>Sample data</sub>

## What it does

- **Profiles per game.** Save how you play, for just playing or streaming, test each profile and compare FPS. You can also start from what works for other people with your graphics card.
- **Optimize.** You see the settings the game has now. Pick a preset (better image, balanced or smoother) or change each one by hand, and you can undo it.
- **Your way.** Three Home screens, five colors and only the parts you use.
- **Your installed games.** Find them by name, from Steam, Epic, GOG, Xbox and other stores, or add them with their .exe, and tune them without opening them.
- **NVIDIA settings per game.** 110 explained settings, including ones NVIDIA doesn't show (Resizable BAR, Smooth Motion, RTX HDR…), with search, ready-made presets and your own, with a backup and a way back.
- **Game settings.** Change resolution, scaling, textures, shadows, FPS limit and more in Unreal, Unity and many other games, with presets, your own combinations or what others with your graphics card use.
- **DLSS, FSR and HDR.** Install, update and configure OptiScaler, DLSS Enabler and RenoDX. In games without DLSS or FSR, it sets up Lossless Scaling or installs Magpie.
- **Mods per game.** Search and download mods from GameBanana, Nexus Mods and Modrinth (Minecraft), and bring in the ones you download from any site, with their image. It downloads the tools each game needs (REFramework, UE4SS, Reloaded-II…) and keeps mods in profiles, as copies or links. It saves the originals so you can go back to vanilla, and warns you if the game has anti-cheat.
- **Tune Windows.** Game Mode, power plan, monitor, memory and programs that open on their own: how they are set, what suits you and a way back.
- **VR settings.** Refresh rate, overall and per-game resolution, and Steam Link, with ready-made combinations.
- **FPS goals.** Pick a goal (60, 90, 120, 144, VR…) or create your own, even per game. It tells you whether you reach it and what stops you: GPU, VRAM, CPU, a frame cap or OBS.
- **Check before going live.** One button checks OBS, microphone, disk, upload and programs, and tells you what to fix.
- **Warnings while live.** If something gets worse it lets you know, with nothing drawn over the game.
- **A report for every stream.** While you stream it logs FPS, OBS, GPU and programs. Afterwards it tells you what went wrong, when and why, with the stutters from that time, and compares it with your previous stream of the same game.
- **Your programs.** Checks what you have open (Discord, browser, bots, alerts, animated wallpapers…) and suggests what to adjust.
- **OBS.** Reads your settings, suggests resolution, bitrate and encoder, and can apply them with a backup. Measures how long each source takes and sums up your latest streams.
- **Stutters.** Looks for the cause of each stutter, in one game or across the whole PC, with [Stuttometer](https://github.com/xdr0p/stuttometer), and prepares shaders before you play with [SCSKiller](https://github.com/BlueHeisenberg/SCSKiller), which is installed separately.
- **VR.** Headset connection, VR mods and settings. Mostly tested with Quest 2 and Steam Link.
- **Vertical streaming.** Recognises Aitum Vertical and Aitum Multistream.

## Requirements

- 64-bit Windows 10 or 11.
- OBS Studio with the WebSocket server enabled (Tools → WebSocket Server Settings).
- [RivaTuner (RTSS)](https://www.guru3d.com/download/rtss-rivatuner-statistics-server-download/) running, to read the game's FPS. Optional: Stuttometer, included with the app, can provide them too and asks for administrator permission.
- An NVIDIA, AMD or Intel GPU. NVIDIA shows all the data; AMD and Intel lack temperature and are not yet tested on a real PC.

## Install

1. Download the `.exe` from the [latest release](https://github.com/JackGoldWind/streamer-tuner-tool/releases/latest).
2. Run it. Windows may warn about an “unknown publisher” because the app is not signed. Make sure you downloaded it from this page before continuing. Choose English or Spanish.
3. Follow the welcome and pick a game in “Games”. To measure while live, go to “Streaming”.
4. Click “Check before streaming”.
5. Leave the app open while you stream. The report appears in “Streams”.

## Privacy

- No accounts or ads.
- **Sharing results is voluntary** and off until you agree. If you do, it sends the game, your graphics card, processor, memory and headset, the stream or game settings (resolution, graphics, upscaling and whether you use mods), how it went and your opinion of community profiles. Never your name, channel, keys, files or your profiles' names and notes. You can see what is sent beforehand and delete it later. The data goes to a server on Cloudflare, with its code in [`servidor/`](servidor/), which adds the day it arrives; your internet address is only used to stop abuse and isn't stored. Only settings with at least 3 PCs are published, in the [`datos`](../../tree/datos) branch, plus the tests you choose to publish with their button: those are shown as they are, with the game settings, even if you are the only one.
- It only goes online to look up VR games and mods (Steam and the Rai Pal database), to search Nexus Mods, GameBanana or Modrinth when you open the Mods tab and download the ones you choose from GameBanana or Modrinth (it sends the game name or, for Minecraft, its version and loader, and what you type) and to get the image of a mod you bring in from there (it sends its number), to download the mods and tools you install from GitHub and reshade.me, to open links you click and, only if you turn it on, to ask GitHub whether there is a new version, share results and see those of others.
- Your stream reports are stored only on your PC.
- The microphone test only reads the level shown by OBS. It does not record your voice.
- Your stream keys are never shown or sent.
- OBS changes happen only when you ask for them, with a backup.
- Administrator permission is requested only to look for stutters and for some VR fixes.

## Build

You need Node.js and Rust. Double-click `COMPILAR.bat`; the installer ends up in `instalador`.

## Support

The app is free and complete for everyone. If it helps you, you can [buy me a Ko‑fi](https://ko-fi.com/jackgoldwind).
Bugs and ideas go in [Issues](https://github.com/JackGoldWind/streamer-tuner-tool/issues), in Spanish or English.

## License and credits

[GPL‑3.0](LICENSE). Includes a copy of Stuttometer by xdr0p (GPL‑3.0), with the changes explained in
[its note](vendor/stuttometer/LEEME-VR-STREAM-TUNER.md). VR mod data comes from Rai Pal, by Raicuparta.
Settings folders and programs of each game come from [ludusavi-manifest](src-tauri/data/LEEME.md), by mtkennerly (MIT).
Hidden NVIDIA settings come from [nvidiaProfileInspector](src-tauri/data/LEEME.md), by Orbmu2k (MIT).
The anti-cheat list comes from [AreWeAntiCheatYet](src-tauri/data/LEEME.md) and the HDR game list from [RenoDX](src-tauri/data/LEEME.md) (both MIT).
The app does not include the mods: it downloads them from their authors. [OptiScaler](https://github.com/optiscaler/OptiScaler) (GPL‑3.0), [DLSS Enabler](https://github.com/artur-graniszewski/DLSS-Enabler), [RenoDX](https://github.com/clshortfuse/renodx) (MIT), [ReShade](https://reshade.me) (BSD‑3) and [Magpie](https://github.com/Blinue/Magpie) (GPL‑3.0).
Not affiliated with them or with Nexus Mods, GameBanana, Modrinth, Minecraft, SCSKiller, Reloaded-II, Lossless Scaling, the other mod tools, OBS, NVIDIA, Meta, Valve or Aitum.

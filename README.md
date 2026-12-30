<p align="center"><img src="src-tauri/icons/icon.png" width="112" alt=""></p>
<h1 align="center">Streamer Tuner Tool</h1>
<p align="center">Juega y transmite con fluidez: elige tu meta de FPS y descubre qué la frena.</p>
<p align="center">
  <a href="https://github.com/JackGoldWind/streamer-tuner-tool/releases/latest"><b>Descargar para Windows</b></a> ·
  <a href="CHANGELOG.md">Novedades</a> ·
  <a href="PLAN.md">Plan</a> ·
  <a href="https://ko-fi.com/jackgoldwind">Apoyar en Ko‑fi</a>
</p>

![Pestaña Inicio](docs/capturas/inicio.jpg)

## Qué hace

- **Metas de FPS.** Elige un perfil (60, 90, 120, 144, VR…) o crea el tuyo, también por juego. Te dice si lo cumples y qué lo impide: gráfica, VRAM, procesador, un límite puesto u OBS.
- **Tus programas.** Revisa lo que tienes abierto (Discord, navegador, bots, alertas, fondos animados…) y aconseja qué ajustar.
- **OBS.** Lee tu configuración, aconseja resolución, bitrate y codificador, y puede aplicarlos con copia de seguridad. Mide cuánto tarda cada fuente y resume tus últimos directos.
- **Tirones.** Busca la causa de cada tirón en un juego o en todo el PC, con [Stuttometer](https://github.com/xdr0p/stuttometer).
- **VR.** Conexión de las gafas, mods de VR y ajustes. Lo más probado es Quest 2 con Steam Link.
- **Directo vertical.** Reconoce Aitum Vertical y Aitum Multistream.

## Qué necesitas

- Windows 10 u 11 de 64 bits.
- OBS Studio con el servidor WebSocket activado (Herramientas → Ajustes del servidor WebSocket).
- [RivaTuner (RTSS)](https://www.guru3d.com/download/rtss-rivatuner-statistics-server-download/) abierto, para leer los FPS del juego.
- Una gráfica NVIDIA para ver todos los datos. Con AMD o Intel faltan algunos y aún no está probado.

## Instalar

1. Descarga el archivo `.exe` de la [última versión](https://github.com/JackGoldWind/streamer-tuner-tool/releases/latest).
2. Ábrelo. Windows puede avisar de «editor desconocido», porque la app no está firmada. Comprueba que la descargaste de esta página antes de continuar.
3. Elige el juego en «En vivo» y tu meta en «Inicio».

## Privacidad

- No tiene cuentas, publicidad ni estadísticas de uso.
- Solo se conecta a internet para buscar juegos y mods de VR (Steam y la base de datos de Rai Pal), y para abrir enlaces que pulses.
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
No tiene relación con OBS, NVIDIA, Meta, Valve ni Aitum.

---

**English:** Streamer Tuner Tool is a free Windows app that helps you hit an FPS goal while streaming. It checks the game,
OBS, your open programs and VR, explains what is holding you back and suggests fixes. The interface is in Spanish for now;
English is on the [roadmap](PLAN.md).

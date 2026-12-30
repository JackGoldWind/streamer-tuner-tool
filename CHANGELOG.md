# Novedades · Changelog

## 0.12.0 — 2026-12-30

**Español**

- Nueva pestaña **Directos**: un informe de cada directo, con un gráfico de los FPS, qué falló, a qué hora, cuánto duró y la causa probable (VRAM, calor, gráfica, procesador, un programa o la conexión).
- **«Arregla esto primero»**: el problema que más pesó, y qué hacer.
- **Comparación** con el directo anterior del mismo juego y con los ajustes de OBS de cada uno, para ver si un cambio ayudó.
- La app apunta los datos sola mientras transmites, también con Aitum Multistream y Aitum Vertical. Tiene que estar abierta.
- En los informes, si no elegiste el juego, usa el que tienes en primer plano (hace falta RivaTuner).
- Los informes se guardan solo en tu PC: los 30 últimos, y puedes borrarlos.
- La página de GitHub y las notas están también en inglés.
- Conviene saber: probado con datos de ejemplo, aún no con un directo real. Los frames perdidos por la conexión se miden en el directo principal; los de las demás plataformas salen de los registros de OBS.

**English**

- New **Directos** (Streams) tab: a report for each stream, with an FPS chart, what went wrong, when, for how long and the likely cause (VRAM, heat, GPU, CPU, a program or the connection).
- **“Fix this first”**: the problem that mattered most, and what to do about it.
- **Comparison** with your previous stream of the same game and the OBS settings of each, so you can see whether a change helped.
- The app logs data on its own while you stream, including with Aitum Multistream and Aitum Vertical. It has to be open.
- In reports, if you did not pick a game, it uses the one in the foreground (RivaTuner required).
- Reports are stored only on your PC: the latest 30, and you can delete them.
- The GitHub page and release notes are now also in English.
- Good to know: tested with sample data, not yet with a real stream. Frames lost to the connection are measured on the main stream; the other platforms come from the OBS logs. The interface is still in Spanish only.

## 0.11.0 — 2026-12-29

**Español**

Primera versión pública. La app pasa a llamarse **Streamer Tuner Tool** (antes, VR Stream Tuner).

**Nuevo**
- Pestaña **Inicio** con tu **meta de FPS**: seis perfiles listos y los que crees tú, también por juego. Dice si cumples la meta y qué lo impide.
- La meta elegida se tiene en cuenta en los ajustes que se aconsejan para OBS.
- **Tus programas**: revisa lo que tienes abierto y dice qué conviene ajustar.
- Icono nuevo, enlace a las novedades y botón para apoyar en Ko‑fi.

**Mejorado**
- En la vigilancia de todo el PC, los programas en reposo (Discord, navegadores, paneles de Adobe…) salen aparte y ya no cuentan como tirones.

**Conviene saber**
- Si tenías VR Stream Tuner, tus datos se conservan. Desinstala la versión anterior desde Windows.
- La interfaz está solo en español.
- La causa de los tirones está poco probada con juegos reales. Si algo no cuadra, avisa en Issues.

**English**

First public release. The app is now called **Streamer Tuner Tool** (formerly VR Stream Tuner).

- New **Home** tab with your **FPS goal**: six ready-made profiles plus your own, even per game. It tells you whether you reach it and what stops you.
- Your goal is taken into account in the suggested OBS settings.
- **Your programs**: checks what you have open and suggests what to adjust.
- New icon, link to the changelog and Ko‑fi button.
- When monitoring the whole PC, idle programs (Discord, browsers, Adobe panels…) are listed separately and no longer count as stutters.
- If you had VR Stream Tuner, your data is kept. Uninstall the old version from Windows.
- The interface is in Spanish only. Stutter causes have had little testing with real games; please report anything odd in Issues.

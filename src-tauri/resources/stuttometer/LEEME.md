# Copia de Stuttometer para Streamer Tuner Tool

Origen: https://github.com/xdr0p/stuttometer, commit 54389b22f612b34c66dbcb27db8ad5e2819f0b76 (24-12-2026).
Autor: xdr0p. Licencia: GPL-3.0 (archivo `LICENSE`); los cambios de esta copia llevan la misma licencia.

Cambios (desde el 25-12-2026):
- Opción nueva `--run-while ARCHIVO`: termina si el archivo falta o lleva 15 s sin tocarse. Así la app,
  que no tiene permiso de administrador, puede pararlo (`src/main.cpp`, `src/cli_parser.cpp`, `cli_parser.hpp`).
- La versión de consola escribe también en `--session-file` el resumen de fluidez que antes solo daba la
  ventana (FPS medios, 1 %, 0,1 %, repetición periódica), cada 10 s y al terminar (`src/main.cpp`).
- También escribe cada segundo una línea con los FPS de ese segundo, `{"type":"fps","fps":…}`, mientras el juego
  elegido está abierto (1-1-2027: `src/main.cpp`, `src/session_bundle.cpp`, `session_bundle.hpp`, `session_benchmark.hpp`).
- No se incluyen las imágenes de `assets` ni la configuración de GitHub.

Los programas compilados (`stuttometer.exe` y la ventana original, `stuttometer_gui.exe`) están en `src-tauri/resources/stuttometer/`. Para rehacerlo: `COMPILAR-STUTTOMETER.bat`.

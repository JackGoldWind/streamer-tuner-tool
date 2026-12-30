@echo off
rem Compila Streamer Tuner Tool y deja el instalador en la carpeta "instalador".
rem Uso: doble clic.   Opciones: "rapido" salta las pruebas, "auto" no pregunta ni espera.
rem Sin acentos a proposito: asi se lee bien en cualquier consola.
setlocal EnableExtensions DisableDelayedExpansion
title Compilar Streamer Tuner Tool
cd /d "%~dp0"

rem Una comilla suelta en el PATH rompe npm.
set "PATH=%PATH:"=%"
set "PATH=%PATH%;%USERPROFILE%\.cargo\bin"
rem Los archivos temporales van a C: porque D: tiene poco espacio.
if not defined CARGO_TARGET_DIR set "CARGO_TARGET_DIR=%USERPROFILE%\.vr-stream-tuner-target"

set "RAPIDO="
set "AUTO="
for %%A in (%*) do (
  if /i "%%~A"=="rapido" set "RAPIDO=1"
  if /i "%%~A"=="auto" set "AUTO=1"
)

where node >nul 2>nul || (echo Falta Node.js. Instalalo desde https://nodejs.org y repite.& goto :fallo)
where cargo >nul 2>nul || (echo Falta Rust. Instalalo desde https://rustup.rs y repite.& goto :fallo)

for /f "usebackq delims=" %%V in (`node -p "require('./package.json').version"`) do set "VERSION=%%V"
if not defined VERSION (echo No se pudo leer la version en package.json.& goto :fallo)
echo.
echo  Streamer Tuner Tool %VERSION%
echo.

if not exist "node_modules\" (
  echo [1/4] Descargando las piezas que faltan...
  call npm ci || goto :fallo
) else (
  echo [1/4] Piezas listas.
)

if not defined RAPIDO if not defined AUTO (
  choice /c SN /t 15 /d S /m "Pasar las pruebas antes de compilar (recomendado)"
  if errorlevel 2 set "RAPIDO=1"
)
if defined RAPIDO (
  echo [2/4] Pruebas saltadas.
) else (
  echo [2/4] Pasando las pruebas...
  call npm test || goto :pruebas
  pushd src-tauri
  cargo test || (popd & goto :pruebas)
  popd
)

echo [3/4] Compilando. La primera vez puede tardar bastante...
call npm run tauri build || goto :fallo

echo [4/4] Copiando el instalador...
set "NOMBRE=Streamer Tuner Tool_%VERSION%_x64-setup.exe"
if not exist "instalador\" mkdir "instalador"
copy /y "%CARGO_TARGET_DIR%\release\bundle\nsis\%NOMBRE%" "instalador\%NOMBRE%" >nul || goto :fallo

echo.
echo  LISTO: instalador\%NOMBRE%
echo  Cierra la app si esta abierta y ejecuta ese archivo.
echo.
if not defined AUTO (
  explorer /select,"%~dp0instalador\%NOMBRE%"
  pause
)
exit /b 0

:pruebas
echo.
echo  Alguna prueba ha fallado: no se ha creado el instalador.
echo  El instalador anterior sigue en la carpeta "instalador".
goto :fin

:fallo
echo.
echo  No se ha podido compilar. El error esta un poco mas arriba.
echo  Copialo o hazle una captura para poder arreglarlo.

:fin
echo.
if not defined AUTO pause
exit /b 1

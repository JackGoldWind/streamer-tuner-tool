@echo off
rem Rehace stuttometer.exe y su ventana original desde vendor\stuttometer. Solo hace falta si cambia ese codigo.
rem Necesita CMake y las herramientas de C++ de Visual Studio 2022.
setlocal EnableExtensions
cd /d "%~dp0"
set "PATH=%PATH:"=%"
set "OBRA=%TEMP%\vst-stuttometer"
cmake -S vendor\stuttometer -B "%OBRA%" -G "Visual Studio 17 2022" -A x64 || goto :fallo
cmake --build "%OBRA%" --config Release --target stuttometer stuttometer_gui || goto :fallo
if not exist "src-tauri\resources\stuttometer\" mkdir "src-tauri\resources\stuttometer"
copy /y "%OBRA%\Release\stuttometer.exe" "src-tauri\resources\stuttometer\" >nul || goto :fallo
copy /y "%OBRA%\Release\stuttometer_gui.exe" "src-tauri\resources\stuttometer\" >nul || goto :fallo
copy /y "vendor\stuttometer\LICENSE" "src-tauri\resources\stuttometer\LICENSE.txt" >nul || goto :fallo
copy /y "vendor\stuttometer\LEEME-VR-STREAM-TUNER.md" "src-tauri\resources\stuttometer\LEEME.md" >nul || goto :fallo
echo LISTO
exit /b 0
:fallo
echo No se ha podido compilar.
exit /b 1

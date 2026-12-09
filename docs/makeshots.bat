@echo off
rem Retake the User Guide screenshots (docs\images\shots) with the release
rem build. Uses a neutral folder so no personal paths show in the pictures.
setlocal EnableExtensions
cd /d "%~dp0"

set "EXE=..\target\release\lwasm-editor.exe"
if not exist "%EXE%" (
    echo Build the release program first: cargo build --release
    exit /b 1
)
set "WORK=C:\LWASM-Guide"
if exist "%WORK%" rmdir /s /q "%WORK%"
mkdir "%WORK%\tmp" || exit /b 1
copy /y examples\*.asm "%WORK%\" >nul || exit /b 1

rem lwasm's temporary files go here too, so the lwasm tab shows this folder.
set "TEMP=%WORK%\tmp"
set "TMP=%WORK%\tmp"
start "" /wait "%EXE%" --doc-shots "%WORK%\hello.asm" "%~dp0images\shots"
set RESULT=%ERRORLEVEL%

rmdir /s /q "%WORK%"
if not "%RESULT%"=="0" (
    echo Screenshots FAILED
    exit /b 1
)
py tools\crop_shots.py || exit /b 1
echo Screenshots written to images\shots, pictures to images

@echo off
rem Build, test and package LWASM Editor (run from a plain cmd.exe window).
setlocal EnableExtensions
cd /d "%~dp0"

for /f "tokens=2 delims== " %%v in ('findstr /b /c:"version = " Cargo.toml') do (
    set VER=%%~v
    goto :gotver
)
:gotver
if "%VER%"=="" (echo Could not read the version from Cargo.toml & exit /b 1)
set NAME=LWASM-Editor-%VER%
set OUT=release\%NAME%
echo Building %NAME%

cargo test || exit /b 1
cargo build --release || exit /b 1

if exist "%OUT%" rmdir /s /q "%OUT%"
mkdir "%OUT%" || exit /b 1
copy /y target\release\lwasm-editor.exe "%OUT%\" >nul || exit /b 1
copy /y README.md "%OUT%\" >nul || exit /b 1
if exist docs\LWASM-Editor_UserGuide.pdf (
    copy /y docs\LWASM-Editor_UserGuide.pdf "%OUT%\" >nul || exit /b 1
) else (
    echo NOTE: docs\LWASM-Editor_UserGuide.pdf not built - run docs\makeit.bat to include it
)

echo Self-test of the packaged program (needs lwasm.exe)...
set LWED_SELFTEST_LOG=%TEMP%\lwasm-editor-selftest.log
start "" /wait "%OUT%\lwasm-editor.exe" --self-test
if errorlevel 1 (
    type "%LWED_SELFTEST_LOG%"
    echo Self-test FAILED
    exit /b 1
)
type "%LWED_SELFTEST_LOG%"

if exist "release\%NAME%.zip" del "release\%NAME%.zip"
pushd release
"%SystemRoot%\System32\tar.exe" -a -c -f "%NAME%.zip" "%NAME%" || (popd & exit /b 1)
popd
echo Done: release\%NAME%.zip

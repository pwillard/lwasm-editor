@echo off
rem Build the LWASM Editor User Guide (HTML and PDF) from book.adoc.
rem Needs Ruby with the asciidoctor and asciidoctor-pdf gems.
setlocal
cd /d "%~dp0"

set "OUT=LWASM-Editor_UserGuide.pdf"
set "HTML=LWASM-Editor_UserGuide.html"
set "TMP=%TEMP%\LWASM-Editor-guide-%RANDOM%-%RANDOM%.pdf"

echo Started: %date% %time%

call ruby -S asciidoctor -a imagesdir=images -a data-uri book.adoc -o "%HTML%"
if errorlevel 1 (
    echo Asciidoctor HTML build failed.
    exit /b 1
)
echo Wrote %HTML%

call ruby -S asciidoctor-pdf -a pdf-theme=resources/pdfstyles/screen-theme.yml -a pdf-fontsdir=fonts book.adoc -o "%TMP%"
if errorlevel 1 (
    echo Asciidoctor PDF build failed.
    if exist "%TMP%" del "%TMP%"
    exit /b 1
)

copy /Y "%TMP%" "%OUT%" >nul 2>nul
if errorlevel 1 (
    echo WARNING: Could not replace "%OUT%". It may be open in a PDF viewer.
    echo Fresh PDF left at "%TMP%"
    exit /b 1
)

del "%TMP%"
echo Wrote %OUT%
echo Ended: %date% %time%

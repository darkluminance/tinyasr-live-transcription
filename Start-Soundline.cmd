@echo off
setlocal
cd /d "%~dp0"
curl.exe --noproxy "*" -fs --max-time 2 http://127.0.0.1:8765/ | findstr /C:"<title>Soundline" >nul
if not errorlevel 1 (
    start "" http://127.0.0.1:8765/
    exit /b
)
py -3 -V >nul 2>&1
if not errorlevel 1 (
    py -3 live.py --open
) else (
    python -V >nul 2>&1
    if errorlevel 1 (
        echo Install Python 3 from https://www.python.org/downloads/windows/ and try again.
        pause
        exit /b 1
    )
    python live.py --open
)
if errorlevel 1 pause

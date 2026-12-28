@echo off
rem Start bili-routine-rs from the project root so it can read config\config.toml and .env
rem Usage: double-click this file, or run it from a terminal.
rem Keep this file ASCII-only: cmd.exe parses batch files in the OEM code page and
rem breaks on UTF-8 comments containing non-ASCII bytes.
cd /d "%~dp0"

rem ---- port: change here AND the [web] bind in config\config.toml ----------
set "PORT=23386"

if not exist "target\release\bili-routine-rs.exe" (
    echo [ERROR] target\release\bili-routine-rs.exe not found.
    echo Build it first:  cargo build --release
    echo.
    pause
    exit /b 1
)

if not exist "config\config.toml" (
    echo [INFO] config\config.toml not found in %CD%
    echo First start will generate it with built-in defaults
    echo ^(port %PORT%, all default-on tasks enabled^) and data\encryption.key.
    echo To start from the template instead:
    echo     mkdir config
    echo     copy config.example.toml config\config.toml
    echo.
)

rem .env is optional: WEBUI_TOKEN is the only useful value; the encryption key
rem is generated automatically in data\encryption.key on first start.
if not exist ".env" (
    echo [INFO] .env not found - optional. The WebUI runs without login unless
    echo you set WEBUI_TOKEN ^(see .env.example^).
    echo.
)

tasklist /FI "IMAGENAME eq bili-routine-rs.exe" 2>nul | find /I "bili-routine-rs.exe" >nul
if not errorlevel 1 (
    echo bili-routine-rs is already running. Opening the WebUI only.
    start "" "http://127.0.0.1:%PORT%"
    echo.
    pause
    exit /b 0
)

echo Starting bili-routine-rs on port %PORT% ...
start "bili-routine-rs" /min "target\release\bili-routine-rs.exe"

rem ping instead of timeout: timeout does not accept redirected input
ping -n 4 127.0.0.1 >nul

echo Opening http://127.0.0.1:%PORT%
start "" "http://127.0.0.1:%PORT%"

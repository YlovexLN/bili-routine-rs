@echo off
rem Start bili-routine-rs from the project root so it can read config.toml and .env
rem Usage: double-click this file, or run it from a terminal.
rem Keep this file ASCII-only: cmd.exe parses batch files in the OEM code page and
rem breaks on UTF-8 comments containing non-ASCII bytes.
cd /d "%~dp0"

rem ---- port: change here AND the [web] bind in config.toml -----------------
set "PORT=23386"

if not exist "target\release\bili-routine-rs.exe" (
    echo [ERROR] target\release\bili-routine-rs.exe not found.
    echo Build it first:  cargo build --release
    echo.
    pause
    exit /b 1
)

if not exist "config.toml" (
    echo [WARN] config.toml not found in %CD%
    echo Copy the template first:
    echo     copy config.example.toml config.toml
    echo Without it, built-in defaults are used
    echo ^(port %PORT%, db data\bili.db, all default-on tasks enabled^).
    echo.
    choice /C YN /N /M "Continue with built-in defaults? [Y/N] "
    if errorlevel 2 (
        echo Aborted. Create config.toml and run again.
        echo.
        pause
        exit /b 1
    )
    echo.
)

if not exist ".env" (
    echo [WARN] .env not found in %CD%
    echo ENCRYPTION_KEY is required and can only come from the environment.
    echo Copy .env.example to .env and fill ENCRYPTION_KEY,
    echo or set ENCRYPTION_KEY as a Windows environment variable.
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

rem ping instead of timeout: timeout does not accept redirected stdin
ping -n 4 127.0.0.1 >nul

echo Opening http://127.0.0.1:%PORT%
start "" "http://127.0.0.1:%PORT%"

echo.
echo If the page does not open, the process probably refused to start.
echo The most common cause is a missing or malformed ENCRYPTION_KEY --
echo run the exe in a terminal to see the error message.
echo.
echo The service runs in a separate minimized window titled "bili-routine-rs".
echo Run stop.bat to stop it.
echo.
pause

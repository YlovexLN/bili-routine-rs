@echo off
rem Stop bili-routine-rs
tasklist /FI "IMAGENAME eq bili-routine-rs.exe" 2>nul | find /I "bili-routine-rs.exe" >nul
if errorlevel 1 (
    echo bili-routine-rs is not running.
    ping -n 2 127.0.0.1 >nul
    exit /b 0
)

echo Stopping bili-routine-rs ...
taskkill /IM bili-routine-rs.exe >nul 2>&1
ping -n 3 127.0.0.1 >nul

tasklist /FI "IMAGENAME eq bili-routine-rs.exe" 2>nul | find /I "bili-routine-rs.exe" >nul
if errorlevel 1 (
    echo Stopped.
) else (
    echo Still running, forcing ...
    taskkill /F /IM bili-routine-rs.exe >nul 2>&1
    echo Stopped.
)
ping -n 2 127.0.0.1 >nul

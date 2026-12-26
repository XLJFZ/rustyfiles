@echo off
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0cargo-guard.ps1" %*
exit /b %errorlevel%

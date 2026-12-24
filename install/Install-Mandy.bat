@echo off
setlocal
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0install-vodka.ps1"
set "install_exit=%ERRORLEVEL%"
if not "%install_exit%"=="0" (
    echo.
    echo Installation did not complete. Review the message above.
) else (
    echo.
    echo Setup finished. Start VODKA and launch the game normally.
)
echo.
pause
exit /b %install_exit%

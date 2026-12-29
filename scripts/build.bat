@echo off
setlocal
set ROOT=%~dp0..
cd /d "%ROOT%"

call "%~dp0build-java.bat"
if errorlevel 1 exit /b 1

if not exist "%ROOT%\resources\jdbc-bridge.jar" (
    echo ERROR: resources\jdbc-bridge.jar missing, cannot package the JDBC bridge.
    exit /b 1
)

cargo build --release --locked
if errorlevel 1 exit /b 1

set DIST=%ROOT%\dist\RustDBWorkbench-windows-x64
if exist "%DIST%" rmdir /s /q "%DIST%"
mkdir "%DIST%"
copy /y "%ROOT%\target\release\rustdb-workbench.exe" "%DIST%\" >nul
copy /y "%ROOT%\resources\jdbc-bridge.jar" "%DIST%\" >nul
copy /y "%ROOT%\java\src\main\java\dev\jdbcworkbench\bridge\JdbcBridge.java" "%DIST%\JdbcBridge.java" >nul
copy /y "%ROOT%\README.md" "%DIST%\" >nul
if exist "%ROOT%\LICENSE" copy /y "%ROOT%\LICENSE" "%DIST%\" >nul
echo Packaged: %DIST%

rem The published artifact is an installable / uninstallable exe, not a zip.
powershell -NoProfile -ExecutionPolicy Bypass -File "%ROOT%\scripts\package-windows.ps1" -DistDir "%DIST%"
if errorlevel 1 exit /b 1
endlocal

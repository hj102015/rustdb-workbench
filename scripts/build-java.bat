@echo off
setlocal
for %%I in ("%~dp0..") do set "ROOT=%%~fI"
set JAVAC=%JAVAC%
if "%JAVAC%"=="" set JAVAC=javac
set JAR=%JAR%
if "%JAR%"=="" set JAR=jar
set BUILD=%ROOT%\java\build\classes
set OUT=%ROOT%\resources\jdbc-bridge.jar

if exist "%BUILD%" rmdir /s /q "%BUILD%"
mkdir "%BUILD%"
rem resources/ is not tracked by git (the jar is ignored), so create it on a fresh checkout.
if not exist "%ROOT%\resources" mkdir "%ROOT%\resources"

"%JAVAC%" -version >nul 2>&1
if errorlevel 1 (
    echo ERROR: javac not found, cannot build jdbc-bridge.jar.
    echo Install a JDK 8+ ^(a JRE 11+ is enough only at runtime^) or set JAVAC.
    echo For local debugging use scripts\dev.bat, which does not need the jar.
    exit /b 1
)
dir /s /b "%ROOT%\java\src\main\java\*.java" > "%BUILD%\sources.txt"
"%JAVAC%" --release 8 -encoding UTF-8 -d "%BUILD%" @"%BUILD%\sources.txt"
if errorlevel 1 exit /b 1
"%JAR%" --create --file "%OUT%" -C "%BUILD%" .
if errorlevel 1 exit /b 1
echo Built %OUT%
endlocal

@echo off
setlocal
set ROOT=%~dp0..
set JAVAC=%JAVAC%
if "%JAVAC%"=="" set JAVAC=javac
set JAR=%JAR%
if "%JAR%"=="" set JAR=jar
set BUILD=%ROOT%\java\build\classes
set OUT=%ROOT%\resources\jdbc-bridge.jar

if exist "%BUILD%" rmdir /s /q "%BUILD%"
mkdir "%BUILD%"

"%JAVAC%" -version >nul 2>&1
if errorlevel 1 (
    echo javac not found: skip jdbc-bridge.jar, Java 11+ source mode will be used.
    exit /b 0
)
dir /s /b "%ROOT%\java\src\main\java\*.java" > "%BUILD%\sources.txt"
"%JAVAC%" --release 8 -encoding UTF-8 -d "%BUILD%" @"%BUILD%\sources.txt"
if errorlevel 1 exit /b 1
"%JAR%" --create --file "%OUT%" -C "%BUILD%" .
if errorlevel 1 exit /b 1
echo Built %OUT%
endlocal

@echo off
setlocal
set ROOT=%~dp0..
cd /d "%ROOT%"
set BIN=%ROOT%\target\debug\rustdb-workbench.exe

set FORCE_BUILD=0
set QUIET=0
for %%A in (%*) do (
    if /i "%%~A"=="--build" set FORCE_BUILD=1
    if /i "%%~A"=="--quiet" set QUIET=1
    if /i "%%~A"=="--help" (
        echo 用法: scripts\dev.bat [--build] [--quiet]
        exit /b 0
    )
)

if "%FORCE_BUILD%"=="1" (
    echo [dev] 增量编译 debug 二进制（不打包 release / jar）...
    cargo build
    if errorlevel 1 exit /b 1
) else if not exist "%BIN%" (
    echo [dev] debug 二进制不存在，增量编译...
    cargo build
    if errorlevel 1 exit /b 1
)

if "%QUIET%"=="0" (
    set RUSTDBWORKBENCH_DEBUG=1
) else (
    set RUSTDBWORKBENCH_DEBUG=
)
echo [dev] 启动界面: %BIN%
"%BIN%"
exit /b %ERRORLEVEL%

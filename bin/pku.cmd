@echo off
setlocal
set "PKU_EXE=%~dp0..\target\release\pku-tui.exe"
if not exist "%PKU_EXE%" set "PKU_EXE=%~dp0..\dist\pku-tui.exe"
if not exist "%PKU_EXE%" (
    echo Run cargo build --release --locked -p pku-tui first. 1>&2
    exit /b 1
)
"%PKU_EXE%" %*
exit /b %errorlevel%

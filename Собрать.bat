@echo off
rem Builds EcoFlowDesk.exe. Needs Rust (https://rustup.rs). Build files go to %LOCALAPPDATA%\ecoflowdesk-target, outside OneDrive.
cd /d "%~dp0"
set CARGO_TARGET_DIR=%LOCALAPPDATA%\ecoflowdesk-target
rem Keep the user folder name out of the exe
set RUSTFLAGS=--remap-path-prefix=%USERPROFILE%=~
cargo build --release || (pause & exit /b 1)
rem A running copy locks its exe, but it can be renamed
if exist EcoFlowDesk.old.exe del /q EcoFlowDesk.old.exe 2>nul
if exist EcoFlowDesk.exe ren EcoFlowDesk.exe EcoFlowDesk.old.exe
copy /y "%CARGO_TARGET_DIR%\release\EcoFlowDesk.exe" "%~dp0EcoFlowDesk.exe" >nul || (echo Close EcoFlow Desk and try again & pause & exit /b 1)
echo Done: %~dp0EcoFlowDesk.exe
pause

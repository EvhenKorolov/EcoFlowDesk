@echo off
rem Builds EcoFlowDesk.exe and, if Inno Setup 6 is installed, EcoFlowDesk-Setup.exe. Needs Rust (https://rustup.rs). Build files go to %LOCALAPPDATA%\ecoflowdesk-target, outside OneDrive.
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
set ISCC=%LOCALAPPDATA%\Programs\Inno Setup 6\ISCC.exe
if not exist "%ISCC%" set ISCC=%ProgramFiles(x86)%\Inno Setup 6\ISCC.exe
if not exist "%ISCC%" (echo Inno Setup 6 not found, the installer is skipped & pause & exit /b 0)
"%ISCC%" /Q "/DExe=%CARGO_TARGET_DIR%\release\EcoFlowDesk.exe" installer.iss || (pause & exit /b 1)
echo Done: %~dp0EcoFlowDesk-Setup.exe
pause

@echo off
rem Builds EcoFlowDesk.exe (Python + pywebview). Build files go to %LOCALAPPDATA%\ecoflowdesk-build, outside OneDrive.
cd /d "%~dp0"
set B=%LOCALAPPDATA%\ecoflowdesk-build
if not exist "%B%\venv\Scripts\python.exe" python -m venv "%B%\venv" || (pause & exit /b 1)
"%B%\venv\Scripts\python" -m pip install -q -r requirements.txt pyinstaller || (pause & exit /b 1)
"%B%\venv\Scripts\pyinstaller" --noconfirm --clean --onefile --windowed --name EcoFlowDesk ^
  --icon icon.ico --add-data "ui;ui" --add-data "icon.ico;." --hidden-import pystray._win32 ^
  --workpath "%B%\work" --specpath "%B%" --distpath "%B%\dist" app.py || (pause & exit /b 1)
copy /y "%B%\dist\EcoFlowDesk.exe" "%~dp0EcoFlowDesk.exe" >nul
echo.
echo Done: %~dp0EcoFlowDesk.exe
pause

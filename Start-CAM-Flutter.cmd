@echo off
setlocal
cd /d "%~dp0"
if exist "release\CAM-2.2.0-win64\guizhen_cam.exe" (
  start "" "release\CAM-2.2.0-win64\guizhen_cam.exe"
  exit /b 0
)
echo The CAM portable build is missing.
echo Run: powershell -ExecutionPolicy Bypass -File scripts\package.ps1
pause

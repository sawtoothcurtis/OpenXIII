@echo off
rem Drop a PSA (exported from Blender) on this file: it is rewritten on the bones of a set of
rem animations of the game, in the set's order, the way XIIIEd appends it to that set.
cd /d "%~dp0"
if "%~1"=="" (
  echo Drop a .psa file on "Fit a PSA to a set.cmd".
  pause
  exit /b 1
)
echo PSA: %~1
echo.
echo Set of animations to append it to, as Package.Set
set /p SET=  (for example Package.SetName) :
if "%SET%"=="" (
  echo No set given.
  pause
  exit /b 1
)
"%~dp0XIIIModels.exe" psa-fit "%~1" %SET% "%~dpn1.%SET%.psa"
echo.
pause

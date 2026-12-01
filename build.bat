@echo off
setlocal enabledelayedexpansion
cd /d "%~dp0"

echo Building cleanloop (release)...
cargo build --release
if errorlevel 1 (
    echo.
    echo Build failed!
    pause
    exit /b 1
)

echo.
echo Checking for changes...
set "HAS_CHANGES="
for /f "delims=" %%i in ('git status --porcelain') do set "HAS_CHANGES=1"

if defined HAS_CHANGES (
    echo Uncommitted changes detected. Committing...
    git add -A
    git commit -m "Build: auto-commit changes"
)

git describe --tags --exact-match HEAD >nul 2>&1
if errorlevel 1 (
    for /f %%t in ('powershell -NoProfile -Command "Get-Date -Format 'yyyyMMdd-HHmmss'"') do set "TAG=build-%%t"
    echo Creating tag !TAG!...
    git tag "!TAG!"
    git push origin HEAD --tags
    echo Tagged and pushed: !TAG!
) else (
    echo No new changes since last tagged build.
)

echo.
echo Build succeeded: target\release\cleanloop.exe
pause

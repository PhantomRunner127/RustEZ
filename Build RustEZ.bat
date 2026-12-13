@echo off
rem Builds RustEZ and makes the shareable folder dist\RustEZ.
rem Double-click to run. Options (from a terminal):
rem   "Build RustEZ.bat" levels    also copy your Levels\ into the folder
rem   "Build RustEZ.bat" run       build, then open the editor instead
setlocal
cd /d "%~dp0"
title Building RustEZ

where cargo >nul 2>nul
if errorlevel 1 (
    echo Rust is not installed ^(cargo was not found^).
    echo Install it from https://rustup.rs, then run this again.
    goto :fail
)

if /i "%~1"=="run" (
    echo Building and starting the RustEZ editor...
    cargo run --release
    if errorlevel 1 goto :fail
    goto :eof
)

set "EXTRA="
if /i "%~1"=="levels" set "EXTRA=-- --with-levels"

echo Building RustEZ ^(release^). The first build takes a few minutes...
rem Delete the previous build (and copies older versions kept) so the new one
rem replaces it instead of being moved aside.
if exist "dist\RustEZ" (
    rmdir /s /q "dist\RustEZ"
    if exist "dist\RustEZ" (
        echo Could not delete the old dist\RustEZ. Close RustEZ ^(and any game made with it^) and try again.
        goto :fail
    )
)
for /d %%D in ("dist\RustEZ-old-*") do rmdir /s /q "%%D"

echo.
cargo run --release --example package %EXTRA%
if errorlevel 1 (
    echo.
    echo If it says "Access is denied", close RustEZ ^(and any game made with it^) and try again.
    goto :fail
)

echo.
echo Done! Build is in "dist\RustEZ"
pause
exit /b 0

:fail
echo.
echo Build failed. See the messages above.
pause
exit /b 1

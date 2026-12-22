@echo off
chcp 65001 >nul
echo ============================================
echo   Daen Launcher 编译发布脚本（Rust + GPUI Kit）
echo ============================================

cd /d "%~dp0"

where cargo >nul 2>nul
if %errorlevel% neq 0 (
    if exist "%USERPROFILE%\.cargo\bin\cargo.exe" (
        set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
    ) else (
        echo 未找到 cargo，请先安装 Rust 工具链（stable-x86_64-pc-windows-msvc）。
        pause
        exit /b 1
    )
)

echo.
echo [1/2] 编译发布版本（静态链接 C 运行库，单文件 exe）...
set "RUSTFLAGS=-C target-feature=+crt-static"
cargo build --release
if %errorlevel% neq 0 (
    echo 编译失败！
    pause
    exit /b 1
)

echo.
echo [2/2] 复制产物到 build\ 目录...
if not exist build mkdir build
copy /y "target\release\DaenLauncher.exe" "build\DaenLauncher.exe" >nul
if %errorlevel% neq 0 (
    echo 复制产物失败！
    pause
    exit /b 1
)

echo.
echo ============================================
echo   编译完成！产物位置：build\DaenLauncher.exe
echo ============================================
pause

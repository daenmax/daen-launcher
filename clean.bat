@echo off
chcp 65001 >nul
echo ============================================
echo   Daen Launcher 清理编译产物脚本
echo ============================================

cd /d "%~dp0"

echo 清理 target、build 等编译产物...
if exist "target" rmdir /s /q "target"
if exist "build" rmdir /s /q "build"
if exist ".artifacts" rmdir /s /q ".artifacts"

echo 清理完成！
pause

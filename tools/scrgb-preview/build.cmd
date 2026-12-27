@echo off
setlocal
pushd "%~dp0" || exit /b 1
where cl.exe >nul 2>nul || (
    echo Run this script from a Visual Studio Native Tools Command Prompt. 1>&2
    popd
    exit /b 1
)
if not exist out mkdir out
cl /nologo /std:c++17 /EHsc /O2 /MT /W4 /DUNICODE /D_UNICODE preview.cpp /Fo:out\preview.obj /Fe:out\scRGB-preview.exe d3d11.lib dxgi.lib user32.lib windowscodecs.lib ole32.lib bcrypt.lib
set "BUILD_STATUS=%ERRORLEVEL%"
popd
exit /b %BUILD_STATUS%

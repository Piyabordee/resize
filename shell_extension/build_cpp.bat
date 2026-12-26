@echo off
setlocal
set "VCVARS="
set "VSWHERE=%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe"
if exist "%VSWHERE%" (
    for /f "usebackq delims=" %%i in (`"%VSWHERE%" -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath`) do (
        if exist "%%i\VC\Auxiliary\Build\vcvarsall.bat" set "VCVARS=%%i\VC\Auxiliary\Build\vcvarsall.bat"
    )
)
if not defined VCVARS if exist "C:\Program Files (x86)\Microsoft Visual Studio\2019\BuildTools\VC\Auxiliary\Build\vcvarsall.bat" set "VCVARS=C:\Program Files (x86)\Microsoft Visual Studio\2019\BuildTools\VC\Auxiliary\Build\vcvarsall.bat"
if not defined VCVARS (
    echo ERROR: Visual Studio C++ Build Tools not found.
    exit /b 1
)
call "%VCVARS%" x64 >nul 2>&1
if errorlevel 1 (
    echo ERROR: vcvarsall.bat failed.
    exit /b 1
)

if exist CompressVideoExtension.dll del /q CompressVideoExtension.dll
echo Building CompressVideoExtension.dll (native C++)...
cl.exe /nologo /LD /MT /EHsc /O2 /W3 /D "NDEBUG" /D "UNICODE" /D "_UNICODE" CompressVideoExtension.cpp /link /DEF:exports.def /OUT:CompressVideoExtension.dll
if errorlevel 1 (
    echo Build FAILED
    exit /b 1
)
if not exist CompressVideoExtension.dll (
    echo Build FAILED
    exit /b 1
)
echo Build successful: CompressVideoExtension.dll

REM Clean up
if exist CompressVideoExtension.obj del /q CompressVideoExtension.obj
if exist CompressVideoExtension.exp del /q CompressVideoExtension.exp
if exist CompressVideoExtension.lib del /q CompressVideoExtension.lib
exit /b 0

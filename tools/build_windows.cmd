@echo off
rem The Windows build (MSVC): a static CPU-only ncnn, then the programs, then the tests.
rem   tools\build_windows.cmd NCNN_SOURCE NCNN_PREFIX
rem Needs Visual Studio 2022 Build Tools (C++, with its CMake) and rustup's MSVC toolchain.
rem Everything is linked with the static C and C++ runtime (/MT, +crt-static), so no Visual C++ Redistributable is
rem needed, except MSVC's OpenMP (vcomp140.dll, no static form): delay-loaded, shipped beside the programs and loaded
rem from there (plugin/src/clap.rs). The source paths are remapped, so that the build machine's do not end up in the
rem programs.
setlocal
set SRC=%~f1
set PREFIX=%~f2
rem Visual Studio with the C++ tools, wherever it is (Build Tools on our machines, Enterprise on GitHub's runners)
for /f "usebackq tokens=*" %%i in (`"%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath`) do set VS=%%i
call "%VS%\Common7\Tools\VsDevCmd.bat" -arch=amd64 -host_arch=amd64 >nul || exit /b 1
set CARGO=cargo
if exist "%USERPROFILE%\.cargo\bin\cargo.exe" set CARGO="%USERPROFILE%\.cargo\bin\cargo.exe"
if defined CARGO_HOME (set CH=%CARGO_HOME%) else (set CH=%USERPROFILE%\.cargo)
if defined RUSTUP_HOME (set RH=%RUSTUP_HOME%) else (set RH=%USERPROFILE%\.rustup)
if not exist "%PREFIX%\lib\ncnn.lib" (
  cmake -S "%SRC%" -B "%SRC%\build-mt" -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX="%PREFIX%" ^
    -DCMAKE_POLICY_DEFAULT_CMP0091=NEW -DCMAKE_MSVC_RUNTIME_LIBRARY=MultiThreaded ^
    -DNCNN_SHARED_LIB=OFF -DNCNN_VULKAN=OFF -DNCNN_OPENMP=ON -DNCNN_SIMPLEOMP=OFF -DNCNN_BUILD_TOOLS=OFF ^
    -DNCNN_BUILD_EXAMPLES=OFF -DNCNN_BUILD_BENCHMARK=OFF -DNCNN_BUILD_TESTS=OFF -DNCNN_PYTHON=OFF || exit /b 1
  cmake --build "%SRC%\build-mt" || exit /b 1
  cmake --install "%SRC%\build-mt" || exit /b 1
)
set NCNN_DIR=%PREFIX%
cd /d "%~dp0.."
set HERE=%CD%
set RUSTFLAGS=-C target-feature=+crt-static -C link-arg=/DELAYLOAD:VCOMP140.DLL -C link-arg=delayimp.lib --remap-path-prefix=%CH%\registry\src=/cargo --remap-path-prefix=%CH%=/cargo --remap-path-prefix=%RH%=/rustup --remap-path-prefix=%HERE%=/kotone
set CL=/experimental:deterministic /pathmap:%HERE%=\kotone /pathmap:%USERPROFILE%=\home
%CARGO% build --release -p kotone -p kotone-plugin || exit /b 1
%CARGO% test --release --workspace --exclude "ara2-bridge-*" || exit /b 1
rem the OpenMP runtime to ship beside the programs
for /r "%VCToolsRedistDir%x64" %%f in (vcomp140.dll) do if exist "%%f" copy /y "%%f" target\release\vcomp140.dll >nul
dumpbin /dependents target\release\kotone_plugin.dll

@echo off
rem The Windows build (MSVC): a static CPU-only ncnn (MSVC's own OpenMP, vcomp), then the programs.
rem   tools\build_windows.cmd NCNN_SOURCE NCNN_PREFIX
rem Needs Visual Studio 2022 Build Tools (C++, with its CMake) and rustup's MSVC toolchain.
setlocal
set SRC=%~f1
set PREFIX=%~f2
call "%ProgramFiles(x86)%\Microsoft Visual Studio\2022\BuildTools\Common7\Tools\VsDevCmd.bat" -arch=amd64 -host_arch=amd64 >nul || exit /b 1
if not exist "%PREFIX%\lib\ncnn.lib" (
  cmake -S "%SRC%" -B "%SRC%\build-static" -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX="%PREFIX%" ^
    -DNCNN_SHARED_LIB=OFF -DNCNN_VULKAN=OFF -DNCNN_OPENMP=ON -DNCNN_SIMPLEOMP=OFF -DNCNN_BUILD_TOOLS=OFF ^
    -DNCNN_BUILD_EXAMPLES=OFF -DNCNN_BUILD_BENCHMARK=OFF -DNCNN_BUILD_TESTS=OFF -DNCNN_PYTHON=OFF || exit /b 1
  cmake --build "%SRC%\build-static" || exit /b 1
  cmake --install "%SRC%\build-static" || exit /b 1
)
set NCNN_DIR=%PREFIX%
cd /d "%~dp0.."
"%USERPROFILE%\.cargo\bin\cargo.exe" build --release || exit /b 1
"%USERPROFILE%\.cargo\bin\cargo.exe" test --workspace || exit /b 1

@echo off
set "TOOLCHAIN=D:\work\program\.toolchain\rust"
set "CARGO_HOME=D:\work\program\.toolchain\cargo"
set "MINGW=D:\work\program\.toolchain\mingw\mingw64\bin"
set "PATH=%MINGW%;%TOOLCHAIN%\bin;%TOOLCHAIN%\lib\rustlib\x86_64-pc-windows-gnu\bin;%TOOLCHAIN%\lib\rustlib\x86_64-pc-windows-gnu\bin\self-contained;%PATH%"
cd /d "D:\work\program\RustMusicPlayer"
if "%~1"=="" goto shell
cargo %*
exit /b %errorlevel%
:shell
cmd /k "title RustMusicPlayer dev"

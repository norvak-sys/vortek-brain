@echo off
setlocal
set "D=%LOCALAPPDATA%\FERRUM LABS\Jarvis-AI03B"
call "C:\Program Files\Microsoft Visual Studio\2022\Community\Common7\Tools\VsDevCmd.bat" -arch=x64 -host_arch=x64
if errorlevel 1 exit /b 1
cl /nologo /std:c++17 /EHsc /O2 /MT /utf-8 /I"%D%\headers" "%~dp0..\native\worker.cpp" /Fo"%D%\worker-c.obj" /Fe"%D%\run\jarvis-c.exe" /link /DYNAMICBASE /NXCOMPAT
exit /b %errorlevel%


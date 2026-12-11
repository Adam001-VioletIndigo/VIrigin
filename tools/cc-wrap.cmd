@echo off
rem Android toolchain wrapper: drive letter in lower case, forward slashes.
rem The toolchain takes the drive letter in one case only; argv paths resolved
rem against the current directory carry the other one and are not found. Ring's
rem build reads every tool's --version through this wrapper too.
setlocal EnableDelayedExpansion
set A=%*
set B=!A:E:/=e:/!
set B=!B:D:/=d:/!
set B=!B:C:/=c:/!
set B=!B:F:/=f:/!
if not defined CC_UNDERLYING set CC_UNDERLYING=aarch64-linux-android30-clang.cmd
call %CC_UNDERLYING% !B!

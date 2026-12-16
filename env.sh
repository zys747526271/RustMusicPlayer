#!/usr/bin/env bash
# 在 Git Bash 中：source env.sh，然后即可使用 cargo
export TOOLCHAIN=/d/work/program/.toolchain/rust
export CARGO_HOME=/d/work/program/.toolchain/cargo
export MINGW=/d/work/program/.toolchain/mingw/mingw64/bin
export PATH="$MINGW:$TOOLCHAIN/bin:$TOOLCHAIN/lib/rustlib/x86_64-pc-windows-gnu/bin:$TOOLCHAIN/lib/rustlib/x86_64-pc-windows-gnu/bin/self-contained:$PATH"
cd /d/work/program/RustMusicPlayer

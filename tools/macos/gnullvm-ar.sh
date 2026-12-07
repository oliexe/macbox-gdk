#!/bin/sh
# COFF archives for C dependencies of the macOS-to-Windows cross build.
exec "${LLVM_PREFIX:-/opt/homebrew/opt/llvm}/bin/llvm-ar" "$@"

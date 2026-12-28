# Optional. Dot-source this before launcher commands on a PC without a Windows SDK:
#   . .\scripts\windows-env.ps1
# It selects the pinned Rust version with the LLVM-MinGW linker and keeps temporary files
# and npm's cache on the project's drive. See docs/KNOWN_ISSUES.md, "Build and environment".
$launcher = Split-Path -Parent $PSScriptRoot
$env:RUSTUP_TOOLCHAIN = '1.100.1-x86_64-pc-windows-gnullvm'
$env:npm_config_cache = Join-Path $launcher '.npm-cache'
$temporary = Join-Path $launcher 'src-tauri\target\tmp'
New-Item -ItemType Directory -Force $temporary | Out-Null
$env:TMP = $temporary
$env:TEMP = $temporary

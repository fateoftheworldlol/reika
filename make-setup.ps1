# For an update, a GitHub release needs the tag v<version> and the files reika.exe and ReikaSetup.exe.
# Builds the installer: ReikaSetup.exe is the program itself with another name (see src/setup.rs).
# Usage: .\make-setup.ps1 [folder for the file]
param([string]$Out = "$PSScriptRoot\target")
$ErrorActionPreference = 'Stop'
$old = $env:CARGO_ENCODED_RUSTFLAGS
Push-Location $PSScriptRoot
try {
    # Without this, messages about crashes contain the folder of the libraries, and so the name of the Windows user.
    # These flags replace the ones in .cargo\config.toml, so crt-static is here too.
    $cargo = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" }
    $env:CARGO_ENCODED_RUSTFLAGS = @('-C', 'target-feature=+crt-static', "--remap-path-prefix=$cargo=cargo", "--remap-path-prefix=$PSScriptRoot=reika") -join [char]0x1f
    cargo build --release --locked
    if ($LASTEXITCODE) { throw 'The build failed.' }
    $target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
    $exe = "$target\release\reika.exe"
    $bytes = [IO.File]::ReadAllBytes((Resolve-Path $exe))
    foreach ($e in [Text.Encoding]::GetEncoding(28591), [Text.Encoding]::Unicode) {
        if ($e.GetString($bytes).IndexOf("\$env:USERNAME\", [StringComparison]::OrdinalIgnoreCase) -ge 0) { throw 'The program contains the name of the Windows user.' }
    }
    New-Item -ItemType Directory -Force $Out | Out-Null
    Copy-Item $exe "$Out\ReikaSetup.exe"
    Copy-Item $exe "$Out\reika.exe"
    Get-Item "$Out\ReikaSetup.exe"
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $old
    Pop-Location
}
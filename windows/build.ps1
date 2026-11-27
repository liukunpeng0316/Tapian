[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
Push-Location (Join-Path $PSScriptRoot '..')
try {
    $target = 'x86_64-pc-windows-msvc'
    cargo build --locked --release --package tapian-windows --target $target
    if ($LASTEXITCODE -ne 0) { throw 'Windows build failed.' }
    $metadata = cargo metadata --format-version 1 --no-deps --locked | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw 'Cargo metadata failed.' }
    $version = ($metadata.packages | Where-Object name -eq 'tapian-windows').version
    $exe = Join-Path $metadata.target_directory "$target/release/Tapian.exe"
    $null = New-Item -ItemType Directory -Force build
    $archive = "build/Tapian-$version-Windows-x64.zip"
    Compress-Archive -Path $exe, LICENSE -DestinationPath $archive -Force
    Get-FileHash -Algorithm SHA256 $archive
} finally {
    Pop-Location
}

[CmdletBinding()]
param([string]$Archive)
$ErrorActionPreference = 'Stop'
Push-Location (Join-Path $PSScriptRoot '..')
try {
    if (-not $Archive) {
        $packages = @(Get-ChildItem 'build/Tapian-*-Windows-x64.zip')
        if ($packages.Count -ne 1) { throw 'Specify -Archive with the path to a single Windows x64 package.' }
        $Archive = $packages[0].FullName
    }
    $folder = Join-Path (Get-Location) ('build/probe-' + [guid]::NewGuid())
    Expand-Archive -LiteralPath $Archive -DestinationPath $folder
    # The synthetic instance mutex is keyed by image path. Keep it private to this run.
    $pattern = Join-Path $folder 'pattern.png'
    Copy-Item -LiteralPath 'windows/tests/pattern.png' -Destination $pattern
    $probe = Join-Path $folder 'PortableProbe.exe'
    $compiler = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
    & $compiler /nologo /codepage:65001 /platform:x64 "/out:$probe" windows\tests\PortableProbe.cs
    if ($LASTEXITCODE -ne 0) { throw 'Probe compile failed.' }
    & $probe (Join-Path $folder 'Tapian.exe') $pattern
    if ($LASTEXITCODE -ne 0) { throw 'Packaged app regression failed.' }
    # A private desktop in the interactive station can register F21–F23. It never reads a screen or clipboard.
    & $probe (Join-Path $folder 'Tapian.exe') $pattern keys
    if ($LASTEXITCODE -ne 0) { throw 'Isolated hotkey regression failed.' }
} finally {
    Pop-Location
}

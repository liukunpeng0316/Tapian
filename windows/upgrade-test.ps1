[CmdletBinding()]
param([string]$Archive)
$ErrorActionPreference = 'Stop'
Push-Location (Join-Path $PSScriptRoot '..')
try {
    $target = 'x86_64-pc-windows-msvc'
    if (!$env:TAPIAN_OCR_DIR) { $env:TAPIAN_OCR_DIR = Join-Path (Get-Location) 'build/ocr-static' }
    $manifest = [IO.File]::ReadAllText((Resolve-Path windows/Cargo.toml))
    $version = [regex]::Match($manifest,'(?m)^version = "([^"]+)"').Groups[1].Value
    if (-not $Archive) { $Archive = "build/Tapian-$version-Windows-x64.zip" }
    $Archive = (Resolve-Path -LiteralPath $Archive).Path
    $root = Join-Path (Get-Location) ('build/update-probe-' + [guid]::NewGuid())
    $src = Join-Path $root 'source'
    $null = New-Item -ItemType Directory -Path "$src/windows"
    Copy-Item -Recurse .cargo,core,Cargo.toml,Cargo.lock $src
    Copy-Item -Recurse windows/src,windows/resources,windows/build.rs,windows/Cargo.toml,windows/prepare-ocr.ps1 "$src/windows"
    # No build feature, runtime switch, mirror URL or unsigned-package path in the distributable.
    function Edit-ProbeSource([string]$file, [string]$pattern, [string]$replacement) {
        $path = Join-Path $src $file
        $before = [IO.File]::ReadAllText($path)
        $after = $before -creplace $pattern,$replacement
        if ($after -ceq $before) { throw "Probe patch no longer matches $file" }
        [IO.File]::WriteAllText($path, $after)
    }
    $pattern = [regex]::Escape('version = "' + $version + '"')
    Edit-ProbeSource 'windows/Cargo.toml' $pattern 'version = "0.0.0-preview.1"'
    Edit-ProbeSource 'Cargo.lock' ('(?m)(name = "tapian-windows"\r?\n)' + $pattern) '$1version = "0.0.0-preview.1"'
    Edit-ProbeSource 'windows/src/update.rs' 'let delay = [^;]+;' 'let delay = 0;'
    Edit-ProbeSource 'windows/src/update/feed.rs' 'fn fetch\(' 'include!("fixture.rs"); fn unused_network('
    # Simulate the new process failing to acknowledge startup, after a real launch.
    Edit-ProbeSource 'windows/src/update/install.rs' 'parent\.to_string\(\)' 'if self.root.ends_with("unready") { "0".into() } else { parent.to_string() }'
    # Exercise the open-file window on fast and slow disks alike. Quit must
    # finish staging; the rollback probe must wait before modifying the file.
    Edit-ProbeSource 'windows/src/update/install.rs' 'file\.write_all\(bytes\)\?;' 'if (root.ends_with("quit") || root.ends_with("rollback")) && *name == "Tapian.exe" { std::thread::sleep(Duration::from_millis(800)); } file.write_all(bytes)?;'
    Copy-Item windows/tests/support/fixture.rs "$src/windows/src/update"
    $build = Join-Path (Get-Location) 'build/updater-test-target'
    cargo build --locked --offline --release --manifest-path "$src/Cargo.toml" --target $target --target-dir $build -p tapian-windows
    if ($LASTEXITCODE -ne 0) { throw 'Low build failed.' }
    $probe = Join-Path $root 'UpgradeProbe.exe'
    $compiler = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
    & $compiler /nologo /codepage:65001 /define:UPDATE_PROBE /platform:x64 "/out:$probe" windows\tests\PortableProbe.cs windows\tests\UpgradeProbe.cs
    if ($LASTEXITCODE -ne 0) { throw 'Probe compile failed.' }
    $api = 'https://api.github.com/repos/liukunpeng0316/Tapian/releases'
    $web = 'https://github.com/liukunpeng0316/Tapian/releases'
    $name = "Tapian-$version-Windows-x64.zip"
    $hash = (Get-FileHash -LiteralPath $Archive -Algorithm SHA256).Hash.ToLowerInvariant()
    Write-Host "Probe directory $root"
    Write-Host "Candidate $version $hash"
    foreach ($case in 'optout','invalid','quit','cancel','rollback','unready','locked','upgrade') {
        $dir = Join-Path $root $case
        Expand-Archive -LiteralPath $Archive -DestinationPath $dir
        Copy-Item "$dir/Tapian.exe" "$dir/expected.bin"
        Copy-Item "$build/$target/release/Tapian.exe" "$dir/Tapian.exe" -Force
        Copy-Item -LiteralPath $Archive -Destination "$dir/fixture.zip"
        $digest = if ($case -eq 'invalid') { '0' * 64 } else { $hash }
        $asset = @{name=$name; id=2; url="$api/assets/2"; browser_download_url="$web/download/v$version/$name"; state='uploaded'; size=(Get-Item -LiteralPath $Archive).Length; digest="sha256:$digest"}
        $release = @{id=1; url="$api/1"; html_url="$web/tag/v$version"; tag_name="v$version"; draft=$false; prerelease=$version.Contains('-'); assets=@($asset)}
        [IO.File]::WriteAllText("$dir/feed.json", (ConvertTo-Json -InputObject @($release) -Depth 5))
        & $probe "$dir/Tapian.exe" (Resolve-Path 'windows/tests/pattern.png').Path $case
        if ($LASTEXITCODE -ne 0) { throw "Updater test failed: $case" }
    }
} finally {
    Pop-Location
}

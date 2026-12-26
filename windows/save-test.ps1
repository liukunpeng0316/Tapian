# Offline, private-station test. Only a disposable source copy simulates slow storage.
# -Samples 10 runs the current source; add -BaselineRoot <clean source tree> to compare.
# -MeasureExe <Tapian.exe> -Samples 10 runs real 4K saves without modifying the binary.
[CmdletBinding(DefaultParameterSetName='Test')]
param(
    [Parameter(ParameterSetName='Test')][string]$BaselineRoot,
    [Parameter(ParameterSetName='Measure',Mandatory)][string]$MeasureExe,
    [ValidateRange(1,50)][int]$Samples=1
)
$ErrorActionPreference = 'Stop'
function Build-SaveProbeApp {
    $source = if ($BaselineRoot) { (Resolve-Path -LiteralPath $BaselineRoot).Path } else { $project }
    if (!$env:TAPIAN_OCR_DIR) { $env:TAPIAN_OCR_DIR = Join-Path $project 'build/ocr-static' }
    foreach ($file in 'build-tess/Release/tesseract55.lib','install/lib/leptonica-1.87.0.lib','eng.traineddata') {
        if (!(Test-Path -PathType Leaf -LiteralPath (Join-Path $env:TAPIAN_OCR_DIR $file))) { throw "Missing local OCR input $file" }
    }
    $copy = Join-Path $dir 'source'
    $null = New-Item -ItemType Directory -Path "$copy/windows"
    foreach ($item in '.cargo','core','Cargo.toml','Cargo.lock','windows/src','windows/resources','windows/build.rs','windows/Cargo.toml','windows/prepare-ocr.ps1') {
        Copy-Item -Recurse -LiteralPath "$source/$item" -Destination "$copy/$item"
    }
    function Add-ProbeMarker([string]$file,[string]$anchor,[string]$code) {
        $path = Join-Path $copy "windows/src/$file"
        $text = [IO.File]::ReadAllText($path)
        if (!$text.Contains($anchor)) { throw "Probe anchor missing in $file" }
        [IO.File]::WriteAllText($path,$text.Replace($anchor,($anchor + $code)))
    }
    Add-ProbeMarker 'overlay/marks.rs' 'fn export(&self) -> Result<Frame, String> {' 'std::fs::write(std::env::current_exe().unwrap().with_file_name("exported"), b"1").unwrap();'
    Add-ProbeMarker 'bitmap.rs' 'writer.finish()?;' 'if path.file_stem().unwrap().to_string_lossy().starts_with("slow") { std::fs::write(path.with_extension("writing"), b"1")?; std::thread::sleep(Duration::from_millis(1200)); }'
    $target = 'x86_64-pc-windows-msvc'
    $build = Join-Path $project 'build/save-test-target'
    cargo build --jobs 1 --locked --offline --release --manifest-path "$copy/Cargo.toml" --target $target --target-dir $build -p tapian-windows
    if ($LASTEXITCODE) { throw 'Probe build failed' }
    Copy-Item -LiteralPath "$build/$target/release/Tapian.exe" -Destination $dir
}
Push-Location (Join-Path $PSScriptRoot '..')
try {
    $project = (Get-Location).Path
    $dir = Join-Path $project ('build/save-probe-' + [guid]::NewGuid())
    $null = New-Item -ItemType Directory -Path $dir
    if ($MeasureExe) {
        Copy-Item -LiteralPath $MeasureExe -Destination "$dir/Tapian.exe"
        $mode = 'measure'
    } else {
        Build-SaveProbeApp
        Copy-Item -LiteralPath windows/tests/pattern.png -Destination $dir
        $mode = if ($BaselineRoot) { 'baseline' } else { 'candidate' }
    }
    $compiler = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
    & $compiler /nologo /codepage:65001 /define:SAVE_PROBE /platform:x64 "/out:$dir\SaveProbe.exe" windows\tests\PortableProbe.cs windows\tests\SaveProbe.cs
    if ($LASTEXITCODE) { throw 'Probe compile failed' }
    Write-Host "Probe directory $dir"
    & "$dir/SaveProbe.exe" "$dir/Tapian.exe" "$dir/pattern.png" $mode $Samples
    if ($LASTEXITCODE) { throw 'Save or pin regression failed' }
} finally { Pop-Location }

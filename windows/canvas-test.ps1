# Replay both renderers in full-size off-screen DIBs without changing desktop settings.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$BaselineRoot,
    [Parameter(Mandatory)][string]$Output
)
$ErrorActionPreference='Stop'
$oldCsv=$env:CANVAS_CSV
$oldOcr=$env:TAPIAN_OCR_DIR
$project=(Resolve-Path "$PSScriptRoot/..").Path
$baseline=(Resolve-Path -LiteralPath $BaselineRoot).Path
$dir=(New-Item -ItemType Directory -Path $Output).FullName
$work=(New-Item -ItemType Directory -Path "$project/build/canvas-$([guid]::NewGuid())").FullName
$triple='x86_64-pc-windows-msvc'
$programs=@{}
Push-Location $project
try {
    if (!$oldOcr) { $env:TAPIAN_OCR_DIR="$project/build/ocr-static" }
    foreach ($name in 'old','new') {
        $source=if ($name -eq 'old') {$baseline} else {$project}
        $copy="$work/$name"
        $null=New-Item -ItemType Directory -Path "$copy/windows/tests"
        foreach ($item in '.cargo','core','Cargo.toml','Cargo.lock','windows/src','windows/resources','windows/build.rs','windows/Cargo.toml','windows/prepare-ocr.ps1','windows/tests/pattern.png') {
            Copy-Item -Recurse -LiteralPath "$source/$item" -Destination "$copy/$item"
        }
        [IO.File]::AppendAllText("$copy/windows/src/overlay.rs",[Environment]::NewLine+[IO.File]::ReadAllText("$PSScriptRoot/tests/support/full-canvas.rs"))
        [IO.File]::AppendAllText("$copy/windows/src/update.rs",[Environment]::NewLine+'#[cfg(test)] pub(crate) fn probe_hash(b:&[u8])->Result<String,String>{package::sha256(b)}')
        $messages=cargo test --offline --locked --release --jobs 1 --no-run --target $triple --manifest-path "$copy/Cargo.toml" --target-dir "$project/build/save-test-target" -p tapian-windows --message-format=json-render-diagnostics
        if ($LASTEXITCODE){throw 'Failed to build full-canvas test'}
        $programs[$name]="$work/$name.exe"
        $exe=$messages | ConvertFrom-Json | Where-Object {$_.executable -and $_.profile.test} | Select-Object -ExpandProperty executable
        Copy-Item -LiteralPath $exe -Destination $programs[$name]
    }
    foreach ($n in 1..4) {
        $order=if($n%2){'old','new'}else{'new','old'}
        foreach ($name in $order) {
            $env:CANVAS_CSV="$dir/r$n-$name.csv"
            # The test EXE uses the Windows GUI subsystem. Keep it in a
            # pipeline so PowerShell waits for it before reading the CSV.
            & $programs[$name] --exact overlay::full_canvas::complete_monitor 2>&1 | Write-Output
            if ($LASTEXITCODE -or !(Test-Path -LiteralPath $env:CANVAS_CSV)) { throw "Full canvas failed $name" }
        }
        $a=(Import-Csv -LiteralPath "$dir/r$n-old.csv").sha256 -join ','
        $b=(Import-Csv -LiteralPath "$dir/r$n-new.csv").sha256 -join ','
        if(!$a -or $a -ne $b) {throw 'Rendered RGB mismatch'}
    }
} finally {
    $env:CANVAS_CSV=$oldCsv
    $env:TAPIAN_OCR_DIR=$oldOcr
    Pop-Location
}

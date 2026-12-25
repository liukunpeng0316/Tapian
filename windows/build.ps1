[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
$previousFlags = $env:CARGO_ENCODED_RUSTFLAGS
Push-Location (Join-Path $PSScriptRoot '..')
try {
    $target = 'x86_64-pc-windows-msvc'
    # Keep build-machine profile paths out of Rust panic locations in release binaries.
    $env:CARGO_ENCODED_RUSTFLAGS = @('-Ctarget-feature=+crt-static',"--remap-path-prefix=$HOME=/build","--remap-path-prefix=$($HOME.Replace('\','/'))=/build") -join [char]31
    cargo build --locked --release --package tapian-windows --target $target
    if ($LASTEXITCODE -ne 0) { throw 'Windows build failed.' }
    $env:CARGO_ENCODED_RUSTFLAGS = $previousFlags
    $metadata = cargo metadata --format-version 1 --filter-platform $target --locked --offline | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw 'Cargo metadata failed.' }
    $version = ($metadata.packages | Where-Object name -eq 'tapian-windows').version
    $exe = Join-Path $metadata.target_directory "$target/release/Tapian.exe"
    $null = New-Item -ItemType Directory -Force build
    $archive = "build/Tapian-$version-Windows-x64.zip"
    # Keep dependency notices with the standalone executable, including Unicode data.
    $notices = foreach ($package in $metadata.packages | Where-Object source | Sort-Object name,version) {
        $dir = Split-Path -Parent $package.manifest_path
        $files = @('LICENSE-MIT','LICENSE-MIT.md','LICENSE-MIT0','LICENSE','LICENSE.md') |
            ForEach-Object { Join-Path $dir $_ } | Where-Object { Test-Path -LiteralPath $_ }
        $license = $files | Select-Object -First 1
        if (-not $license) { throw "Missing license for $($package.name)" }
        "$($package.name) $($package.version)"
        [IO.File]::ReadAllText($license)
        $unicode = Join-Path $dir 'LICENSE-UNICODE'
        if (Test-Path -LiteralPath $unicode) { [IO.File]::ReadAllText($unicode) }
    }
    $noticeFile = Join-Path (Get-Location) 'build/THIRD-PARTY-NOTICES.txt'
    $ocr = if ($env:TAPIAN_OCR_DIR) { $env:TAPIAN_OCR_DIR } else { Join-Path (Get-Location) 'build/ocr-static' }
    $notices += @(
        'Tesseract 5.5.2 (https://github.com/tesseract-ocr/tesseract) and English tessdata_fast OCR data (https://github.com/tesseract-ocr/tessdata_fast). Apache License 2.0.'
        [IO.File]::ReadAllText((Join-Path $ocr 'Tesseract-LICENSE'))
        'Leptonica 1.87.0 (https://github.com/DanBloomberg/leptonica)'
        [IO.File]::ReadAllText((Join-Path $ocr 'leptonica-license.txt'))
    )
    [IO.File]::WriteAllLines($noticeFile, [string[]]$notices)
    Compress-Archive -Path $exe, LICENSE, $noticeFile -DestinationPath $archive -Force
    cargo test --locked --offline --package tapian-windows --target $target update::package::tests::published_zip -- --ignored --exact
    if ($LASTEXITCODE -ne 0) { throw 'The updater rejected the packaged application.' }
    Get-FileHash -Algorithm SHA256 $archive
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $previousFlags
    Pop-Location
}

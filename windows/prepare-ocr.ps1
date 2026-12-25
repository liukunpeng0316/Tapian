# Build the English-only OCR fallback into the executable. No runtime downloads.
[CmdletBinding()]
param([string]$Cache = (Join-Path $PSScriptRoot '../build/ocr-static'))
$ErrorActionPreference = 'Stop'
$null = New-Item -ItemType Directory -Force -Path $Cache
Push-Location -LiteralPath $Cache
try {
    function Get-VerifiedInput([string]$Name,[string]$Url,[string]$Digest) {
        if (-not (Test-Path -LiteralPath $Name)) {
            & curl.exe --proto '=https' --proto-redir '=https' -fsSL --max-time 180 --retry 2 $Url -o $Name
            if ($LASTEXITCODE) { throw "Could not fetch $Name" }
        }
        # Cargo may launch Windows PowerShell with a PowerShell Core module
        # path. Use framework APIs for both verification and extraction.
        $stream = [IO.File]::OpenRead((Join-Path (Get-Location) $Name))
        $sha = [Security.Cryptography.SHA256]::Create()
        try {
            $actual = [BitConverter]::ToString($sha.ComputeHash($stream)).Replace('-', '')
        } finally {
            $sha.Dispose()
            $stream.Dispose()
        }
        if ($actual -ne $Digest) {
            throw "Wrong SHA-256 for $Name"
        }
    }
    $lept = '13275a278eb55b5746e33f95fbf5a2c8f604b3ab' # 1.87.0
    $tess = '9c516f4c6dc5b3a962dc7a2a39b5c3e21ce27466' # 5.5.2
    $data = '87416418657359cb625c412a48b6e1d6d41c29bd'
    Get-VerifiedInput 'leptonica.zip' "https://codeload.github.com/DanBloomberg/leptonica/zip/$lept" '0febcd4fc5cdc9c52d59509b45483d107f9f40922899e3f134ea615094ecbc77'
    Get-VerifiedInput 'tesseract.zip' "https://codeload.github.com/tesseract-ocr/tesseract/zip/$tess" '5a4996638e1bb3b1149bd90d35f894ef323d18af32f3ef78f72d34361d9b5a83'
    Get-VerifiedInput 'eng.traineddata' "https://raw.githubusercontent.com/tesseract-ocr/tessdata_fast/$data/eng.traineddata" '7d4322bd2a7749724879683fc3912cb542f19906c83bcc1a52132556427170b2'
    if ($PSVersionTable.PSVersion.Major -lt 6) {
        $null = [Reflection.Assembly]::Load('System.IO.Compression.FileSystem, Version=4.0.0.0, Culture=neutral, PublicKeyToken=b77a5c561934e089')
    }
    foreach ($name in @("leptonica-$lept", "tesseract-$tess")) {
        if (!(Test-Path "$name/CMakeLists.txt")) {
            $archive = Join-Path (Get-Location) ($name.Split('-')[0] + '.zip')
            [IO.Compression.ZipFile]::ExtractToDirectory($archive, (Get-Location).Path)
        }
    }
    $prefix=Join-Path (Get-Location) 'install'
    $base=@('-G','Visual Studio 17 2022','-A','x64',"-DCMAKE_INSTALL_PREFIX=$prefix",'-DSW_BUILD=OFF','-DBUILD_SHARED_LIBS=OFF','-DCMAKE_POLICY_DEFAULT_CMP0091=NEW','-DCMAKE_MSVC_RUNTIME_LIBRARY=MultiThreaded')
    & cmake -S "leptonica-$lept" -B build-lept @base -DBUILD_PROG=OFF -DENABLE_ZLIB=OFF -DENABLE_PNG=OFF -DENABLE_GIF=OFF -DENABLE_JPEG=OFF -DENABLE_TIFF=OFF -DENABLE_WEBP=OFF -DENABLE_OPENJPEG=OFF
    if($LASTEXITCODE){throw 'Leptonica configuration failed'}
    & cmake --build build-lept --config Release --target INSTALL --parallel 4
    if($LASTEXITCODE){throw 'Leptonica build failed'}
    & cmake -S "tesseract-$tess" -B build-tess @base "-DCMAKE_PREFIX_PATH=$prefix" -DWIN32_MT_BUILD=ON -DBUILD_TRAINING_TOOLS=OFF -DBUILD_TESTS=OFF -DGRAPHICS_DISABLED=ON -DDISABLE_TIFF=ON -DDISABLE_ARCHIVE=ON -DDISABLE_CURL=ON -DENABLE_NATIVE=OFF -DENABLE_CCACHE=OFF -DINSTALL_CONFIGS=OFF
    if($LASTEXITCODE){throw 'Tesseract configuration failed'}
    & cmake --build build-tess --config Release --target libtesseract --parallel 4
    if($LASTEXITCODE){throw 'Tesseract build failed'}
    Copy-Item -LiteralPath "tesseract-$tess/LICENSE" -Destination 'Tesseract-LICENSE'
    Copy-Item -LiteralPath "leptonica-$lept/leptonica-license.txt" -Destination 'leptonica-license.txt'
} finally { Pop-Location }

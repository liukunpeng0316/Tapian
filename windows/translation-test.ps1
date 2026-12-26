[CmdletBinding()]
param([Parameter(Mandatory)][string]$Executable,[switch]$SkipCredentialChanges)
$ErrorActionPreference = 'Stop'
$exe = (Resolve-Path -LiteralPath $Executable).Path
Push-Location (Join-Path $PSScriptRoot '..')
try {
    $folder = Join-Path (Get-Location) ('build/remember-test-' + [guid]::NewGuid())
    if (!$env:TAPIAN_OCR_DIR) { $env:TAPIAN_OCR_DIR = Join-Path (Get-Location) 'build/ocr-static' }
    $src = Join-Path $folder 'source'
    $null = New-Item -ItemType Directory -Path "$src/windows"
    Write-Host "DeepSeek test output $folder"
    # The packaged tray executable can open a synthetic image in preview-only
    # mode. Only a separate build can use mock HTTP or write a test credential.
    $bytes=[IO.File]::ReadAllBytes($exe)
    $binary=[Text.Encoding]::UTF8.GetString($bytes)
    if(!$binary.Contains('api.deepseek.com') -or !$binary.Contains('deepseek-flash') -or !$binary.Contains('/chat/completions')) {
        throw 'DeepSeek route not found in candidate.'
    }
    if($binary -match '127\.0\.0\.1|loopback\.port|fixture-not-a-key|Tapian\.Probe\.|fault\.case|example-model|mock-model|/v1/chat/completions|openai|ctranslate2|python\.exe|model\.bin') {
        throw 'Test route or unexpected dependency in candidate.'
    }
    $realTarget = 'Tapian.Translation.DeepSeek.ApiKey.v1'
    if (!$binary.Contains($realTarget)) { throw 'Missing release credential target.' }
    $testTarget = 'Tapian.Probe.DeepSeek.' + [guid]::NewGuid().ToString('N')
    Copy-Item -Recurse .cargo,core,Cargo.toml,Cargo.lock $src
    Copy-Item -Recurse windows/src,windows/resources,windows/build.rs,windows/Cargo.toml,windows/prepare-ocr.ps1 "$src/windows"
    $dialog = Join-Path $src 'windows/src/translate/dialog.rs'
    $original = [IO.File]::ReadAllText($dialog)
    $interactive = $original.Replace('let preview_only = crate::fixture().is_some();', 'let preview_only = false;')
    if ($interactive -ceq $original) { throw 'Missing preview-only boundary.' }
    [IO.File]::WriteAllText($dialog,$interactive)
    $api = Join-Path $src 'windows/src/translate/api.rs'
    $original = [IO.File]::ReadAllText($api)
    $marker = 'let session = check(WinHttpOpen('
    $loopback = $original.Replace($marker, 'let (host, port, flags, proxy, timeout) = include!("deepseek-loopback.rs"); '+$marker)
    if ($original -ceq $loopback) { throw 'Missing transport test boundary.' }
    Copy-Item -LiteralPath 'windows/tests/support/deepseek-loopback.rs' -Destination (Split-Path $api)
    [IO.File]::WriteAllText($api,$loopback)
    # Exercise the actual Windows APIs under one new name only. Invalid flags
    # force OS errors in the private build, never in the delivered executable.
    $vault = Join-Path $src 'windows/src/translate/vault.rs'
    $isolated = [IO.File]::ReadAllText($vault).Replace($realTarget,$testTarget)
    $isolated = $isolated.Replace('CRED_TYPE_GENERIC, 0, &mut raw','CRED_TYPE_GENERIC, probe_flags("read"), &mut raw')
    $isolated = $isolated.Replace('CredWriteW(&entry, 0)','CredWriteW(&entry, probe_flags("write"))')
    $isolated = $isolated.Replace('CRED_TYPE_GENERIC, 0) != 0','CRED_TYPE_GENERIC, probe_flags("forget")) != 0')
    if (!$isolated.Contains($testTarget) -or $isolated.Contains($realTarget) -or ([regex]::Matches($isolated,'probe_flags\(')).Count -ne 3) {
        throw 'Credential probe source isolation failed.'
    }
    $isolated += @'

fn probe_flags(operation:&str)->u32 {
    let file=std::env::current_exe().unwrap().with_file_name("fault.case");
    if std::fs::read_to_string(file).unwrap_or_default()==operation { u32::MAX } else { 0 }
}
'@
    [IO.File]::WriteAllText($vault,$isolated)
    $target='x86_64-pc-windows-msvc'
    $build=Join-Path (Get-Location) 'build/api-test-target'
    cargo build --locked --offline --release --manifest-path "$src/Cargo.toml" --target $target --target-dir $build -p tapian-windows
    if ($LASTEXITCODE) { throw 'Mock build failed.' }
    $mock = Join-Path $folder 'LoopbackOnly.exe'
    Copy-Item -LiteralPath "$build/$target/release/Tapian.exe" -Destination $mock
    $testBytes=[Text.Encoding]::UTF8.GetString([IO.File]::ReadAllBytes($mock))
    if ($testBytes.Contains($realTarget)) { throw 'Refusing to run a probe with production credential access.' }
    foreach ($marker in @('127.0.0.1','loopback.port',$testTarget,'fault.case')) {
        if (!$testBytes.Contains($marker)) { throw 'Mock is not isolated.' }
    }
    $candidate=Join-Path $folder 'Tapian.exe'
    Copy-Item -LiteralPath $exe -Destination $candidate
    [IO.File]::WriteAllText("$folder/Tapian.hotkey","0 134")
    [IO.File]::WriteAllText("$folder/Tapian.update","false 0")
    $probe=Join-Path $folder 'TranslationProbe.exe'
    $compiler=Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
    $credentialTests=Join-Path $folder 'RememberProbe.cs'
    $fixture=[IO.File]::ReadAllText((Resolve-Path windows/tests/RememberProbe.cs)).Replace('__UNIQUE_PROBE_TARGET__',$testTarget)
    [IO.File]::WriteAllText($credentialTests,$fixture)
    & $compiler /nologo /codepage:65001 /r:System.Web.Extensions.dll /define:TRANSLATION_PROBE /platform:x64 "/out:$probe" windows\tests\PortableProbe.cs windows\tests\TranslationProbe.cs $credentialTests
    if ($LASTEXITCODE) { throw 'Compile probe failed.' }
    & $probe $candidate "$folder/form.png" form screens $mock | Tee-Object -FilePath "$folder/form.log"
    if ($LASTEXITCODE) { throw 'DeepSeek dialog checks failed.' }
    if (!$SkipCredentialChanges) {
        & $probe $mock "$folder/remember.png" remember screens | Tee-Object -FilePath "$folder/remember.log"
        if ($LASTEXITCODE) { throw 'Remembering the DeepSeek key failed.' }
    }
    & $probe $candidate "$folder/basics.png" basics | Tee-Object -FilePath "$folder/basics.log"
    if ($LASTEXITCODE) { throw 'Original features failed.' }
    & $probe $mock "$folder/private.png" all | Tee-Object -FilePath "$folder/private.log"
    $status=$LASTEXITCODE
    & $probe $mock "$folder/display.png" all screens | Tee-Object -FilePath "$folder/display.log"
    if ($status -ne 0 -or $LASTEXITCODE) { throw 'DeepSeek API regression failed.' }
    if (Get-ChildItem -LiteralPath $folder -Filter '*.log' | Select-String -SimpleMatch -Pattern 'fixture-not-a-key','private-clipboard','Please sign in','HIDDEN SAMPLE','Authorization:','config.json','0x80070005') {
        throw 'Private data in test logs.'
    }
} finally {
    Pop-Location
}

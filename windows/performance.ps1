# Runs only freshly copied, synthetic instances. Requires a signed-in desktop.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$BaselineExe,
    [Parameter(Mandatory)][string]$Archive,
    [ValidateRange(0,20)][int]$Rounds=4,
    [ValidateRange(1,100)][int]$Cycles=5,
    [ValidateRange(0,10000)][int]$Stress=1000,
    [ValidateSet('all','compare','stress','checks','copy')][string]$Phase='all',
    [string]$Output
)
$ErrorActionPreference='Stop'
$BaselineExe=(Resolve-Path -LiteralPath $BaselineExe).Path
$Archive=(Resolve-Path -LiteralPath $Archive).Path
if ((Get-FileHash -LiteralPath $BaselineExe).Hash -ne '4c4973bd0d74e0e5c0e9c0802f28080a0e1a46d7c1a798426e9ca39c62534966') {
    throw 'Expected the original preview.5 x64 executable.'
}
if (!$Output) { $Output=Join-Path $PSScriptRoot ("../build/perf-"+[guid]::NewGuid()) }
$root=(New-Item -ItemType Directory -Path $Output).FullName
$work=(New-Item -ItemType Directory -Path (Join-Path $PSScriptRoot ("../build/perf-input-"+[guid]::NewGuid()))).FullName
Write-Host "Results $root"
$compiler=Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
$probe=Join-Path $work 'Measure.exe'
& $compiler /nologo /codepage:65001 /define:PERF_PROBE /platform:x64 "/out:$probe" "$PSScriptRoot\tests\PortableProbe.cs" "$PSScriptRoot\tests\PerformanceProbe.cs"
if ($LASTEXITCODE){throw 'Probe compilation failed'}
Expand-Archive -LiteralPath $Archive -DestinationPath "$work/new"
$bins=@{old=$BaselineExe;new="$work/new/Tapian.exe"}
@{
    baseline=(Get-FileHash -LiteralPath $BaselineExe).Hash
    candidate=(Get-FileHash -LiteralPath $bins.new).Hash
    zip=(Get-FileHash -LiteralPath $Archive).Hash
    probe=(Get-FileHash -LiteralPath "$PSScriptRoot/tests/PerformanceProbe.cs").Hash
    os=[Environment]::OSVersion.Version.ToString()
    cores=[Environment]::ProcessorCount
    date=(Get-Date -Format o)
    rounds=$Rounds;cycles=$Cycles;stress=$Stress;phase=$Phase
} | ConvertTo-Json | Set-Content -LiteralPath "$root/inputs.json" -Encoding UTF8
function Invoke-TapianSample([string]$name,[string]$version,[int]$width,[string]$mode,[int]$count){
    $id="$name-$version-$width-$mode"
    $dir=(New-Item -Path "$work/$id" -ItemType Directory).FullName
    Copy-Item -LiteralPath $bins[$version] -Destination "$dir/Tapian.exe"
    Write-Output "$(Get-Date -Format o) $id" | Tee-Object -FilePath "$root/run.log" -Append
    & $probe "$dir/Tapian.exe" "$dir/fixture.png" $mode $width $count "$root/$id.csv" | Tee-Object -FilePath "$root/run.log" -Append
    if($LASTEXITCODE){
        if($version -eq 'old' -and $mode -eq 'outside' -and
            (Select-String -LiteralPath "$root/run.log" -SimpleMatch 'FAIL outside click lost the selection')){
            Write-Output 'Known preview.5 outside-click failure reproduced' | Tee-Object -FilePath "$root/run.log" -Append
        }else{throw "Failed $id"}
    }
}
if($Phase -in 'all','checks'){
    foreach($mode in 'integrity','outside','cancelJobs'){
        foreach($v in 'old','new'){Invoke-TapianSample checks $v 1920 $mode 1}
    }
}
if($Phase -in 'all','compare','copy'){
    $widths=if($Phase -eq 'copy'){1920}else{1920,3840}
    $modes=if($Phase -eq 'copy'){'bench'}else{'paint','bench','hotkey'}
    for($i=1;$i -le $Rounds;$i++){
        $order=if($i%2){'old','new'}else{'new','old'}
        foreach($width in $widths){
            foreach($mode in $modes){
                foreach($v in $order){Invoke-TapianSample "r$i" $v $width $mode $Cycles}
            }
        }
    }
}
if($Phase -in 'all','stress' -and $Stress){
    foreach($mode in 'burst','stress'){
        foreach($v in 'old','new'){Invoke-TapianSample long $v 1920 $mode $Stress}
    }
}
Write-Output "Finished $(Get-Date -Format o)" | Tee-Object -FilePath "$root/run.log" -Append

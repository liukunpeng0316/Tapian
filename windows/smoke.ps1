# Run only on a disposable Windows desktop. This test deliberately writes an image to its clipboard.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class DesktopProbe {
    [DllImport("user32.dll", CharSet=CharSet.Unicode)]
    private static extern IntPtr FindWindow(string className, string windowName);
    public static IntPtr FindByClass(string className) { return FindWindow(className, null); }
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr wnd, out uint pid);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr wnd, uint msg, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] public static extern uint GetClipboardSequenceNumber();
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
}
'@
$null = [DesktopProbe]::SetThreadDpiAwarenessContext([IntPtr](-4))
function Wait-For([scriptblock]$Condition, [string]$Description) {
    $deadline = [DateTime]::UtcNow.AddSeconds(10)
    do {
        [Windows.Forms.Application]::DoEvents()
        $result = & $Condition
        if ($result) { return $result }
        Start-Sleep -Milliseconds 60
    } while ([DateTime]::UtcNow -lt $deadline)
    throw "Timed out: $Description"
}
function Find-AppWindow([string]$Class) {
    $window = [DesktopProbe]::FindByClass($Class)
    [uint32]$ownerPid = 0
    $null = [DesktopProbe]::GetWindowThreadProcessId($window, [ref]$ownerPid)
    if ($window -ne [IntPtr]::Zero -and $ownerPid -eq $app.Id) { return $window }
}
function Send-WindowMessage($Window, [uint32]$Message, [int]$W, [int]$L) {
    if (-not [DesktopProbe]::PostMessage($Window, $Message, [IntPtr]$W, [IntPtr]$L)) {
        throw "PostMessage failed for message $Message"
    }
}
function Open-Capture {
    Send-WindowMessage $tray 0x8001 0 0x10400 # NIN_SELECT, tray icon ID 1
    Wait-For { Find-AppWindow 'TapianCaptureOverlay' } 'capture overlay'
}
function Select-Region($Overlay) {
    # The test window starts at (64,64); the selected area is 80 x 60 pixels.
    Send-WindowMessage $Overlay 0x201 1 ((80 -shl 16) -bor 84)
    Send-WindowMessage $Overlay 0x200 1 ((139 -shl 16) -bor 163)
    Send-WindowMessage $Overlay 0x202 0 ((139 -shl 16) -bor 163)
}
$root = Split-Path $PSScriptRoot -Parent
$zip = @(Get-ChildItem "$root/build/Tapian-*-Windows-x64.zip")
if ($zip.Count -ne 1) { throw 'Expected precisely one freshly built Windows package' }
$temp = Join-Path ([IO.Path]::GetTempPath()) ('tapian-test-' + [guid]::NewGuid())
$reference = New-Object Windows.Forms.Form
$app = $null
try {
    Expand-Archive -LiteralPath $zip[0].FullName -DestinationPath $temp
    if (-not (Test-Path "$temp/LICENSE")) { throw 'Missing MIT license in package' }
    $screen = [Windows.Forms.Screen]::FromPoint([Windows.Forms.Cursor]::Position).Bounds
    $reference.FormBorderStyle = 'None'
    $reference.StartPosition = 'Manual'
    $reference.TopMost = $true
    $reference.BackColor = [Drawing.Color]::FromArgb(32, 144, 224)
    $reference.Bounds = [Drawing.Rectangle]::new(($screen.X + 64), ($screen.Y + 64), 180, 110)
    $reference.Show()
    $reference.Refresh()
    [Windows.Forms.Application]::DoEvents()
    $app = Start-Process "$temp/Tapian.exe" -PassThru
    $tray = Wait-For { Find-AppWindow 'Tapian.Portable.Tray' } 'tray host'
    $overlay = Open-Capture
    # Change the source after capture. The clipboard should still contain the frozen blue pixels.
    $reference.BackColor = [Drawing.Color]::LimeGreen
    $reference.Refresh()
    Select-Region $overlay
    # Move the selection six pixels right/four down, then grow its right edge by ten pixels.
    Send-WindowMessage $overlay 0x201 1 ((102 -shl 16) -bor 110)
    Send-WindowMessage $overlay 0x202 0 ((106 -shl 16) -bor 116)
    Send-WindowMessage $overlay 0x201 1 ((114 -shl 16) -bor 169)
    Send-WindowMessage $overlay 0x202 0 ((114 -shl 16) -bor 179)
    $previous = [DesktopProbe]::GetClipboardSequenceNumber()
    Send-WindowMessage $overlay 0x100 13 0 # Enter
    $null = Wait-For { [DesktopProbe]::GetClipboardSequenceNumber() -ne $previous -and [Windows.Forms.Clipboard]::ContainsImage() } 'clipboard image'
    $image = [Windows.Forms.Clipboard]::GetImage()
    try {
        if ($image.Width -ne 90 -or $image.Height -ne 60) { throw "Unexpected crop $($image.Width)x$($image.Height)" }
        $pixel = $image.GetPixel(20, 20)
        if ([math]::Abs($pixel.R - 32) -gt 3 -or [math]::Abs($pixel.G - 144) -gt 3 -or [math]::Abs($pixel.B - 224) -gt 3) {
            throw "Cropped image did not contain the test window: $pixel"
        }
    } finally { $image.Dispose() }
    Write-Host 'PASS: captured a known screen region and verified its dimensions and pixels on the Windows clipboard.'
    Send-WindowMessage $tray 0x312 1 0x00530003 # WM_HOTKEY, Ctrl+Alt+S
    $overlay = Wait-For { Find-AppWindow 'TapianCaptureOverlay' } 'hotkey capture overlay'
    Select-Region $overlay
    Send-WindowMessage $overlay 0x100 80 0 # P
    $pin = Wait-For { Find-AppWindow 'Tapian.Pin' } 'pinned window'
    Send-WindowMessage $pin 0x10 0 0
    $null = Wait-For { -not (Find-AppWindow 'Tapian.Pin') } 'closing pinned window'
    $overlay = Open-Capture
    $previous = [DesktopProbe]::GetClipboardSequenceNumber()
    Send-WindowMessage $overlay 0x205 0 0 # right mouse up
    $null = Wait-For { -not (Find-AppWindow 'TapianCaptureOverlay') } 'cancelled selection'
    if ([DesktopProbe]::GetClipboardSequenceNumber() -ne $previous) { throw 'Cancel changed the clipboard' }
    Send-WindowMessage $tray 0x10 0 0
    if (-not $app.WaitForExit(5000) -or $app.ExitCode -ne 0) { throw 'Tray app did not exit cleanly' }
    Write-Host 'PASS: pin, close, cancel and quit.'
} finally {
    if ($app -and -not $app.HasExited) { $app.Kill(); $app.WaitForExit() }
    $reference.Dispose()
    if (Test-Path $temp) { Remove-Item -LiteralPath $temp -Recurse -Force }
}

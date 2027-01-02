# Unpack the Windows zip, start Flint and use it like a person would. For CI (a throwaway runner, PowerShell 7).
# Called by .github/workflows/windows.yml.
#
#   scripts/try-windows.ps1 -Zip <flint-X.Y.Z-windows-x86_64.zip> [-OpenGL <folder with Mesa's opengl32.dll>]
#
# A runner has no graphics card, and Windows itself only brings OpenGL 1.1, so Mesa's software OpenGL is put next to the
# program for the test. It is not in the package. A picture of the screen and Flint's own output are left in shots/.
param([Parameter(Mandatory)][string]$Zip, [string]$OpenGL = '')
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Win { [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr window); }
'@
$Shots = (New-Item -ItemType Directory -Force shots).FullName
$Work = Join-Path ([IO.Path]::GetTempPath()) "flint-try-$([Guid]::NewGuid().ToString('N'))"
$Proof = Join-Path $Work 'typed.txt'
$env:FLINT_NO_TELEMETRY = '1'

function Step($text) { Write-Host "`n==> $text" }
function Ok($text) { Write-Host "    ok: $text" }
function Picture($name) {
    $bounds = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $image = New-Object System.Drawing.Bitmap $bounds.Width, $bounds.Height
    [System.Drawing.Graphics]::FromImage($image).CopyFromScreen(0, 0, 0, 0, $image.Size)
    $image.Save("$Shots\$name.png")
    return $image
}
function Fail($text) {
    Write-Host "::error::$text"
    Picture 'failed' | Out-Null
    Get-Content "$Shots\flint-err.log" -ErrorAction SilentlyContinue | Write-Host
    exit 1
}

Step "Unpacking on $((Get-CimInstance Win32_OperatingSystem).Caption)"
Expand-Archive -Path $Zip -DestinationPath $Work
$exe = (Get-ChildItem -Path $Work -Recurse -Filter flint.exe | Select-Object -First 1).FullName
if (-not $exe) { Fail 'the zip has no flint.exe' }
Ok $exe

Step 'What it needs from Windows'
$dumpbin = Get-ChildItem "$env:ProgramFiles\Microsoft Visual Studio", "${env:ProgramFiles(x86)}\Microsoft Visual Studio" -Recurse -Filter dumpbin.exe -ErrorAction SilentlyContinue | Select-Object -First 1
if ($dumpbin) {
    $dlls = @(& $dumpbin.FullName /nologo /dependents $exe | ForEach-Object { $_.Trim() } | Where-Object { $_ -match '^\S+\.dll$' })
    Write-Host "    $($dlls -join ', ')"
    # Not part of Windows: they come with Microsoft's Visual C++ package, which a runner has and a clean computer may lack.
    if ($dlls -match '^(vcruntime|msvcp)') { Fail "flint.exe needs $($dlls -match '^(vcruntime|msvcp)'), which a clean Windows lacks" }
    Ok 'nothing a clean Windows lacks'
} else { Fail 'no dumpbin here to look into flint.exe' }

Step 'Starting it'
(New-Object -ComObject Shell.Application).MinimizeAll()
if ($OpenGL) {
    Copy-Item "$OpenGL\*.dll" (Split-Path $exe)
    # Its other way to draw, over Direct3D 12, ends the program on a runner.
    $env:GALLIUM_DRIVER = 'llvmpipe'
}
$app = Start-Process $exe -PassThru -RedirectStandardError "$Shots\flint-err.log" -RedirectStandardOutput "$Shots\flint-out.log"
for ($i = 0; $i -lt 60; $i++) {
    $app.Refresh()
    if ($app.HasExited) { Fail "Flint ended with $($app.ExitCode) and no window" }
    if ($app.MainWindowHandle -ne 0) { break }
    Start-Sleep 1
}
if ($app.MainWindowHandle -eq 0) { Fail 'no window after a minute' }
Start-Sleep 15
$app.Refresh()
if ($app.HasExited) { Fail "Flint ended within 15 s, with $($app.ExitCode)" }
Ok "up for 15 s, the window is named '$($app.MainWindowTitle)'"

Step 'Using it'
[Win]::SetForegroundWindow($app.MainWindowHandle) | Out-Null
Start-Sleep 1
# The same line works in PowerShell and in cmd. SendKeys reads ~ as Enter and + ^ % ( ) { } as its own.
[System.Windows.Forms.SendKeys]::SendWait("echo hello > `"$Proof`"~")
Start-Sleep 5
$image = Picture 'flint'
$typed = if (Test-Path $Proof) { (Get-Content -Raw $Proof).Trim() } else { '' }
if ($typed -ne 'hello') { Fail "the command typed in the window did not run (got '$typed')" }
Ok 'a command typed in the window ran in its shell'
# An empty window has a handful of colours, a drawn one many.
$colours = New-Object System.Collections.Generic.HashSet[int]
for ($x = 0; $x -lt $image.Width; $x += 2) { for ($y = 0; $y -lt $image.Height; $y += 2) { $colours.Add($image.GetPixel($x, $y).ToArgb()) | Out-Null } }
if ($colours.Count -le 100) { Fail "the window is empty ($($colours.Count) colours)" }
Ok "the window is drawn ($($colours.Count) colours)"
if (Select-String -Path "$Shots\flint-err.log" -Pattern 'panicked' -Quiet) { Fail 'errors while running' }

Step 'Quitting it'
$app.CloseMainWindow() | Out-Null
Start-Sleep 2
# It asks first; Enter is the highlighted button.
[System.Windows.Forms.SendKeys]::SendWait('~')
if (-not $app.WaitForExit(20000)) { Fail 'still running 20 s after Quit' }
if ($app.ExitCode -ne 0) { Fail "it ended with $($app.ExitCode)" }
Ok 'quits cleanly'
Write-Host "`nFlint passed."

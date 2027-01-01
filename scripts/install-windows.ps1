# Install Flint for the current user on Windows x86_64 (no administrator rights needed):
#   %LOCALAPPDATA%\Programs\Flint\flint.exe and a Start menu shortcut.
#
#   irm https://raw.githubusercontent.com/vuhpquang/flint-terminal/main/scripts/install-windows.ps1 | iex
#
# It takes flint-X.Y.Z-windows-x86_64.zip from the newest release that has one (a version can be out for the Mac
# first), checks it against the .sha256 file published with it, and installs it. To remove Flint, run the same command with $env:FLINT_UNINSTALL = '1' first.
$ErrorActionPreference = 'Stop'
$Repo = 'vuhpquang/flint-terminal'
$InstallDir = Join-Path $env:LOCALAPPDATA 'Programs\Flint'
$StartMenu = Join-Path ([Environment]::GetFolderPath('Programs')) 'Flint.lnk'

if ($env:FLINT_UNINSTALL -eq '1') {
    Remove-Item -Recurse -Force -ErrorAction SilentlyContinue $InstallDir, $StartMenu
    Write-Host 'Flint removed.'
    return
}

if ($env:PROCESSOR_ARCHITECTURE -ne 'AMD64') {
    throw "Only 64-bit Windows (x86_64) is built for now ($env:PROCESSOR_ARCHITECTURE)."
}

Write-Host 'Looking up the newest Flint release...'
$headers = @{ Accept = 'application/vnd.github+json'; 'User-Agent' = 'flint-installer' }
# Newest first, so the first match is the newest Windows build.
$releases = Invoke-RestMethod -Uri "https://api.github.com/repos/$Repo/releases?per_page=30" -Headers $headers
$release = $releases | Where-Object { $_.assets.name -like 'flint-*-windows-x86_64.zip' } | Select-Object -First 1
if (-not $release) { throw 'No release has a Windows build.' }
$zipAsset = $release.assets | Where-Object { $_.name -like 'flint-*-windows-x86_64.zip' } | Select-Object -First 1
$shaAsset = $release.assets | Where-Object { $_.name -eq "$($zipAsset.name).sha256" } | Select-Object -First 1
if (-not $shaAsset) { throw 'The release has no checksum file for the Windows build.' }

$work = Join-Path ([IO.Path]::GetTempPath()) ("flint-install-" + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $work | Out-Null
try {
    $zip = Join-Path $work $zipAsset.name
    $sha = Join-Path $work $shaAsset.name
    Write-Host "Downloading $($zipAsset.name)..."
    Invoke-WebRequest -Uri $zipAsset.browser_download_url -OutFile $zip -Headers @{ 'User-Agent' = 'flint-installer' }
    Invoke-WebRequest -Uri $shaAsset.browser_download_url -OutFile $sha -Headers @{ 'User-Agent' = 'flint-installer' }

    $expected = ((Get-Content -Raw $sha).Trim() -split '\s+')[0].ToLower()
    $actual = (Get-FileHash -Algorithm SHA256 $zip).Hash.ToLower()
    if ($expected -ne $actual) { throw 'Checksum does not match. Nothing installed.' }

    $extract = Join-Path $work 'extract'
    Expand-Archive -Path $zip -DestinationPath $extract
    $exe = Get-ChildItem -Path $extract -Recurse -Filter 'flint.exe' | Select-Object -First 1
    if (-not $exe) { throw 'The archive has no flint.exe.' }

    New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
    try {
        Copy-Item -Force $exe.FullName (Join-Path $InstallDir 'flint.exe')
    } catch {
        throw 'Could not replace flint.exe. Close Flint and run the installer again.'
    }

    $shell = New-Object -ComObject WScript.Shell
    $link = $shell.CreateShortcut($StartMenu)
    $link.TargetPath = Join-Path $InstallDir 'flint.exe'
    $link.WorkingDirectory = $env:USERPROFILE
    $link.IconLocation = Join-Path $InstallDir 'flint.exe'
    $link.Description = 'Flint terminal'
    $link.Save()

    Write-Host "Flint installed to $InstallDir. Start it from the Start menu."
} finally {
    Remove-Item -Recurse -Force -ErrorAction SilentlyContinue $work
}

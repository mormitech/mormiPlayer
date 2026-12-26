# Builds mormiPlayer-windows-x64-setup.exe in the repo root from the package folder.
# Usage: pwsh packaging/windows/make-installer.ps1 [-Source dist/mormiPlayer]
param([string]$Source = "dist/mormiPlayer")
$ErrorActionPreference = "Stop"
$root = (Resolve-Path "$PSScriptRoot/../..").Path
$version = (Select-String -Path "$root/Cargo.toml" -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
# formats.iss: the file types from packaging/formats.tsv
$lines = @()
$exe = '"{app}\mormiplayer.exe"'
foreach ($k in @(@("video", "Video file"), @("audio", "Audio file"), @("playlist", "Playlist"))) {
  $id = "Software\Classes\mormiPlayer.$($k[0])"
  # Inno writes "" for each " inside a value
  $open = ($exe + ' "%1"').Replace('"', '""')
  $add = ($exe + ' --add "%1"').Replace('"', '""')
  $icon = ($exe + ',0').Replace('"', '""')
  $lines += "Root: HKA; Subkey: ""$id""; ValueType: string; ValueData: ""$($k[1])""; Flags: uninsdeletekey"
  $lines += "Root: HKA; Subkey: ""$id\DefaultIcon""; ValueType: string; ValueData: ""$icon"""
  $lines += "Root: HKA; Subkey: ""$id\shell\open""; ValueType: string; ValueName: ""FriendlyAppName""; ValueData: ""mormiPlayer"""
  $lines += "Root: HKA; Subkey: ""$id\shell\open\command""; ValueType: string; ValueData: ""$open"""
  $lines += "Root: HKA; Subkey: ""$id\shell\enqueue""; ValueType: string; ValueData: ""Add to mormiPlayer playlist"""
  $lines += "Root: HKA; Subkey: ""$id\shell\enqueue\command""; ValueType: string; ValueData: ""$add"""
}
foreach ($row in Get-Content "$root/packaging/formats.tsv") {
  if ($row -match '^#' -or $row.Trim() -eq '') { continue }
  $ext, $kind, $mime = $row -split "`t"
  $lines += "Root: HKA; Subkey: ""Software\Classes\.$ext\OpenWithProgids""; ValueType: string; ValueName: ""mormiPlayer.$kind""; ValueData: """"; Flags: uninsdeletevalue"
  $lines += "Root: HKA; Subkey: ""Software\Classes\Applications\mormiplayer.exe\SupportedTypes""; ValueType: string; ValueName: "".$ext""; ValueData: """""
  $lines += "Root: HKA; Subkey: ""Software\mormiPlayer\Capabilities\FileAssociations""; ValueType: string; ValueName: "".$ext""; ValueData: ""mormiPlayer.$kind"""
}
Set-Content -Path "$PSScriptRoot/formats.iss" -Value $lines -Encoding UTF8
$iscc = @("${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:ProgramFiles\Inno Setup 6\ISCC.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) {
  choco install innosetup -y --no-progress | Out-Null
  $iscc = "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
}
$src = (Resolve-Path "$root/$Source").Path
& $iscc "/DVersion=$version" "/DSource=$src" "$PSScriptRoot/mormiplayer.iss"
if ($LASTEXITCODE -ne 0) { throw "ISCC failed" }
Get-Item "$root/mormiPlayer-windows-x64-setup.exe"

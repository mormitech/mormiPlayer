# Puts Mesa's software OpenGL (llvmpipe, from pal1000/mesa-dist-win) next to the player, so the
# Windows smoke test can draw on a CI machine that has no GPU driver. Only for CI: the package
# does not carry it. Usage: pwsh scripts/fetch-mesa.ps1 -Dest dist/mormiPlayer
param([string]$Dest = "target/release", [string]$Version = "26.3.3")
$ErrorActionPreference = "Stop"
$name = "mesa3d-$Version-release-msvc.7z"
$tmp = Join-Path ([System.IO.Path]::GetTempPath()) "mormiplayer-mesa"
New-Item -ItemType Directory -Force $tmp | Out-Null
$archive = Join-Path $tmp $name
Invoke-WebRequest -Uri "https://github.com/pal1000/mesa-dist-win/releases/download/$Version/$name" -OutFile $archive
& 7z x -y "-o$tmp" $archive | Out-Null
if ($LASTEXITCODE -ne 0) { throw "7z failed" }
foreach ($f in "opengl32.dll", "libgallium_wgl.dll", "libglapi.dll") {
  $src = Join-Path $tmp "x64/$f"
  if (Test-Path $src) { Copy-Item $src $Dest -Force; Write-Host "mesa: $f" }
}
if (-not (Test-Path (Join-Path $Dest "opengl32.dll"))) { throw "opengl32.dll not in $name" }

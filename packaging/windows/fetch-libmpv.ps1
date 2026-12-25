# Downloads libmpv-2.dll (with FFmpeg and libass built in) from shinchiro's mpv-winbuild-cmake
# releases on GitHub and puts it next to mormiplayer.exe. Usage:
#   pwsh packaging/windows/fetch-libmpv.ps1 -Dest target/release
param([string]$Dest = "target/release")
$ErrorActionPreference = "Stop"
$headers = @{ "User-Agent" = "mormiPlayer-build" }
if ($env:GITHUB_TOKEN) { $headers["Authorization"] = "Bearer $env:GITHUB_TOKEN" }
$rel = Invoke-RestMethod -Headers $headers "https://api.github.com/repos/shinchiro/mpv-winbuild-cmake/releases/latest"
# the plain x86_64 build (not -v3, which needs AVX2)
$asset = $rel.assets | Where-Object { $_.name -match '^mpv-dev-x86_64-\d{8}-git-[0-9a-f]+\.7z$' } | Select-Object -First 1
if (-not $asset) { throw "no mpv-dev-x86_64 asset in $($rel.tag_name)" }
Write-Host "libmpv: $($asset.name) from $($rel.tag_name)"
$tmp = Join-Path ([System.IO.Path]::GetTempPath()) "mormiplayer-libmpv"
New-Item -ItemType Directory -Force $tmp | Out-Null
$archive = Join-Path $tmp $asset.name
Invoke-WebRequest -Headers $headers -Uri $asset.browser_download_url -OutFile $archive
& 7z x -y "-o$tmp" $archive | Out-Null
if ($LASTEXITCODE -ne 0) { throw "7z failed" }
$dll = Get-ChildItem -Recurse $tmp -Filter "libmpv-2.dll" | Select-Object -First 1
if (-not $dll) { throw "libmpv-2.dll not in the archive" }
New-Item -ItemType Directory -Force $Dest | Out-Null
Copy-Item $dll.FullName (Join-Path $Dest "libmpv-2.dll") -Force
Set-Content -Path (Join-Path $Dest "libmpv-source.txt") -Value "$($asset.name) ($($rel.html_url))"

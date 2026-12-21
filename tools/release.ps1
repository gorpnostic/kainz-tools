# Builds a release KainzTools.exe with no local paths baked in (panic locations, C __FILE__ strings),
# checks it, and prints its SHA-256. Usage: pwsh tools\release.ps1 [-TargetDir D:\kt-release-build]
param([string]$TargetDir = (Join-Path $PSScriptRoot '..\target\dist'))
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$cargo = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
$fso = New-Object -ComObject Scripting.FileSystemObject

# C code (aws-lc via cmake) embeds source paths, sometimes as 8.3 short names: trim both spellings
$trim = foreach ($d in Get-ChildItem (Join-Path $cargo 'registry\src') -Directory) { "/d1trimfile:$($d.FullName)\"; "/d1trimfile:$($fso.GetFolder($d.FullName).ShortPath)\" }
$env:CFLAGS = $trim -join ' '
$env:CXXFLAGS = $env:CFLAGS
$env:RUSTFLAGS = @(
    "--remap-path-prefix=$cargo\registry\src=/cargo", "--remap-path-prefix=$cargo\git=/cargo-git",
    "--remap-path-prefix=$env:USERPROFILE\.rustup=/rustup", "--remap-path-prefix=$root=/kainz-tools") -join ' '
$env:CARGO_TARGET_DIR = $TargetDir
$env:CARGO_PROFILE_RELEASE_DEBUG = '0'   # no PDB path in the exe

Push-Location $root
try { cargo build --release; if ($LASTEXITCODE) { throw "cargo build failed" } } finally { Pop-Location }

$exe = Join-Path $TargetDir 'release\KainzTools.exe'
$text = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($exe))
foreach ($leak in @($env:USERNAME, $root) | Where-Object { $_ }) {
    $n = ([regex]::Matches($text, [regex]::Escape($leak))).Count
    if ($n) { throw "$exe still contains a local path ($n hits)" }
}
"{0}  {1:N1} MB" -f $exe, ((Get-Item $exe).Length / 1MB)
"SHA-256 " + (Get-FileHash $exe -Algorithm SHA256).Hash.ToLower()

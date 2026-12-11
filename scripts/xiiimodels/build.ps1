# Builds the stand-alone XIIIModels tool (model browser and exporter) and its zip:
#   powershell -ExecutionPolicy Bypass -File scripts\xiiimodels\build.ps1 [-Out <folder>] [-NoBuild]
# XIIIModels.exe is the `oxiii` command-line tool under another name: started as XIIIModels.exe
# it opens the model browser (see docs/model-export.md). No game file is included.
# -NoBuild packages a binary already built with the same settings (target\xiiimodels-build).
param([string]$Out = "", [switch]$NoBuild)

$ErrorActionPreference = "Stop"
$root = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
if ($Out -eq "") { $Out = Join-Path $root "target\xiiimodels" }

# Keep the paths of this computer out of the binary (panic locations of the crates).
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE ".cargo" }
$env:RUSTFLAGS = "--remap-path-prefix=$cargoHome=cargo --remap-path-prefix=$root=openxiii"
$env:CARGO_TARGET_DIR = Join-Path $root "target\xiiimodels-build"
if (-not $NoBuild) {
    Push-Location $root
    try {
        cargo build --release -p openxiii-cli
        if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
    } finally {
        Pop-Location
    }
}

$folder = Join-Path $Out "XIIIModels"
if (Test-Path -LiteralPath $folder) { Remove-Item -LiteralPath $folder -Recurse -Force }
New-Item -ItemType Directory -Force -Path $folder | Out-Null
Copy-Item (Join-Path $env:CARGO_TARGET_DIR "release\oxiii.exe") (Join-Path $folder "XIIIModels.exe")
Copy-Item (Join-Path $PSScriptRoot "README.txt") (Join-Path $folder "README.txt")
Copy-Item -LiteralPath (Join-Path $PSScriptRoot "Fit a PSA to a set.cmd") -Destination (Join-Path $folder "Fit a PSA to a set.cmd")

$exe = [IO.File]::ReadAllBytes((Join-Path $folder "XIIIModels.exe"))
$text = [Text.Encoding]::ASCII.GetString($exe)
if ($text.Contains($env:USERPROFILE) -or $text.Contains($root)) { throw "XIIIModels.exe still contains a path of this computer" }

$zip = Join-Path $Out "XIIIModels-windows.zip"
if (Test-Path -LiteralPath $zip) { Remove-Item -LiteralPath $zip -Force }
Compress-Archive -Path $folder -DestinationPath $zip
Write-Host "Written: $zip"

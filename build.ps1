$ErrorActionPreference = 'Stop'
$repoRoot = $PSScriptRoot
$sourceDir = Join-Path $repoRoot 'tools\shader_dump_proxy'
$buildDir = Join-Path $repoRoot 'build'
New-Item -ItemType Directory -Path $buildDir -Force | Out-Null

$rustc = (& rustup which rustc).Trim()
if ($LASTEXITCODE -ne 0 -or -not $rustc) { throw 'rustc was not found through rustup.' }
$toolchainDir = Split-Path -Parent (Split-Path -Parent $rustc)
$lld = Join-Path $toolchainDir 'lib\rustlib\x86_64-pc-windows-msvc\bin\rust-lld.exe'
if (-not (Test-Path -LiteralPath $lld)) { throw "rust-lld not found: $lld" }

$importLib = Join-Path $buildDir 'kernel32_imports.lib'
$objectFile = Join-Path $buildDir 'd3d12_proxy.obj'
$outputDll = Join-Path $buildDir 'd3d12.dll'

& $rustc --edition=2021 --target x86_64-pc-windows-msvc --crate-type lib --emit=obj -C opt-level=2 -C panic=abort (Join-Path $sourceDir 'd3d12_proxy.rs') -o $objectFile
if ($LASTEXITCODE -ne 0) { throw "rustc failed with exit code $LASTEXITCODE" }

& $lld -flavor link /lib /machine:x64 ("/def:" + (Join-Path $sourceDir 'kernel32_imports.def')) ("/out:" + $importLib)
if ($LASTEXITCODE -ne 0) { throw "Kernel32 import library generation failed with exit code $LASTEXITCODE" }

& $lld -flavor link /dll /entry:DllMain /nodefaultlib /machine:x64 ("/def:" + (Join-Path $sourceDir 'd3d12_release.def')) ("/out:" + $outputDll) $objectFile $importLib
if ($LASTEXITCODE -ne 0) { throw "DLL link failed with exit code $LASTEXITCODE" }

Get-FileHash -Algorithm SHA256 -LiteralPath $outputDll | Select-Object Path, Hash


param(
    [switch]$RebuildNopShaders
)

$ErrorActionPreference = 'Stop'
$repoRoot = $PSScriptRoot
$sourceDir = Join-Path $repoRoot 'tools\shader_dump_proxy'
$candidatesDir = Join-Path $sourceDir 'candidates'
$nopCsHlsl = Join-Path $candidatesDir 'nop_compute.hlsl'
$nopCsDxil = Join-Path $candidatesDir 'nop_compute.dxil'
$nopPsHlsl = Join-Path $candidatesDir 'nop_pixel.hlsl'
$nopPsDxil = Join-Path $candidatesDir 'nop_pixel.dxil'
$buildDir = Join-Path $repoRoot 'build'
New-Item -ItemType Directory -Path $buildDir -Force | Out-Null

function Resolve-DxcPath {
    if ($env:DXC_PATH -and (Test-Path -LiteralPath $env:DXC_PATH)) {
        return (Resolve-Path -LiteralPath $env:DXC_PATH).Path
    }
    $cmd = Get-Command dxc.exe -ErrorAction SilentlyContinue
    if ($cmd -and $cmd.Source) {
        return $cmd.Source
    }
    $kitsRoot = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\bin'
    if (Test-Path -LiteralPath $kitsRoot) {
        $found = Get-ChildItem -Path (Join-Path $kitsRoot '*\x64\dxc.exe') -ErrorAction SilentlyContinue |
            Sort-Object FullName -Descending |
            Select-Object -First 1
        if ($found) {
            return $found.FullName
        }
    }
    return $null
}

if ($RebuildNopShaders -or -not (Test-Path -LiteralPath $nopCsDxil) -or -not (Test-Path -LiteralPath $nopPsDxil)) {
    $dxc = Resolve-DxcPath
    if (-not $dxc) {
        throw 'dxc.exe was not found. Set DXC_PATH, add dxc.exe to PATH, or install the Windows 10/11 SDK.'
    }
    $dxilDll = Join-Path (Split-Path -Parent $dxc) 'dxil.dll'
    if (-not (Test-Path -LiteralPath $dxilDll)) {
        throw "dxil.dll was not found beside dxc.exe: $dxilDll"
    }
    Write-Host "Using dxc: $dxc"
    & $dxc --version
    if ($LASTEXITCODE -ne 0) { throw "dxc --version failed with exit code $LASTEXITCODE" }

    & $dxc -T cs_6_0 -E main -Fo $nopCsDxil $nopCsHlsl
    if ($LASTEXITCODE -ne 0) { throw "nop_compute.hlsl compile failed with exit code $LASTEXITCODE" }

    & $dxc -T ps_6_0 -E main -Fo $nopPsDxil $nopPsHlsl
    if ($LASTEXITCODE -ne 0) { throw "nop_pixel.hlsl compile failed with exit code $LASTEXITCODE" }
}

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


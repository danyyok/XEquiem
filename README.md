<img width="2600" height="744" alt="XEquiem" src="https://github.com/user-attachments/assets/c94dc709-1577-496b-b98b-0e45985eb9fc" />
# XEquiem - RE9 Iris Xe D3D12 compatibility proxy

A Windows x64 `d3d12.dll` proxy for Resident Evil Requiem on Intel Iris Xe.

## What it does

The proxy forwards the normal D3D12 exports to Windows and intercepts selected graphics-pipeline creation calls. For a small allowlist of observed shader hashes, it rewrites selected DXIL operations at runtime, compiles a replacement visibility pixel shader, validates the generated containers, and repairs their DXBC checksums. Unrecognized shaders pass through unchanged.


## Compatibility

- Windows x64 and your legal copy of full game; tested with executable version `1.1.2.0` on Intel Iris Xe.
- Matching uses exact shader hashes. Other game updates or shader variants may not match.
- A delayed game crash was observed during extended play. Stability across all scenes and a full playthrough is not confirmed. Project is still WIP.

## Requirements

- Windows x64.
- Rust target `x86_64-pc-windows-msvc` and its `rust-lld.exe` linker to build.
- `dxcompiler.dll` and `dxil.dll` beside the proxy at runtime. Obtain them from an official Microsoft DirectX Shader Compiler distribution; they are not included here!

## Build

Run from the repository root in PowerShell(or RMB on the build file in explorer and choose "Execute in PowerShell"):

```powershell
.\build.ps1
```

The resulting proxy is `build\d3d12.dll`.

## Install

1. Back up the existing `d3d12.dll` in the directory containing `re9.exe`.
2. Copy `build\d3d12.dll` beside `re9.exe`.
3. Copy the required DXC runtime files `dxcompiler.dll` and `dxil.dll` beside it.
4. Start the game. 
To remove the proxy, close the game and restore the backup.


## License

The source code in this repository is provided under the MIT License. This does not grant rights to the game or its assets, and does not cover the separately obtained DXC runtime files.

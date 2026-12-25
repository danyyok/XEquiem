# XEquiem - REquiem Iris Xe D3D12 compatibility proxy (Xe-LP)
<img width="2600" height="744" alt="XEquiem" src="https://github.com/user-attachments/assets/c94dc709-1577-496b-b98b-0e45985eb9fc" />
A Windows x64 d3d12.dll proxy for Resident Evil Requiem on Intel Iris Xe

## What it does

The proxy forwards the normal D3D12 exports to Windows and intercepts selected graphics-pipeline creation calls. For a small allowlist of observed shader hashes, it rewrites selected DXIL operations at runtime, compiles a replacement visibility pixel shader, validates the generated containers, and repairs their DXBC checksums. Unrecognized shaders pass through unchanged.


## Compatibility

- Windows x64 and your legal copy of full game; tested with executable version `1.1.2.0` and latest `1.3.2.0` on Intel Iris Xe (i7-1165G7)
- Matching uses exact shader hashes. Other game updates or shader variants may not match.


## Requirements

- Intel Xe-LP GPU (targeted at 11th–14th gen Intel Core integrated graphics; primarily tested on Iris Xe)
- Windows x64
- `dxcompiler.dll` and `dxil.dll` placed next to `d3d12.dll` (not included; obtain them from an official Microsoft DirectX Shader Compiler Distribution release)
- `rustup` with the `x86_64-pc-windows-msvc` target and its `rust-lld.exe` linker to build
- `dxc.exe` with `dxil.dll` beside it (via `DXC_PATH`, `PATH`) when passing `-RebuildNopShaders` or when precompiled `.dxil` files are absent


## Build

Run from the repository root in PowerShell(or RMB on the build file in explorer and choose "Execute in PowerShell"):

```powershell
.\build.ps1
```

The resulting proxy is `build\d3d12.dll`.

## Install

1. Copy `build\d3d12.dll` beside `re9.exe`.
2. Copy the required DXC runtime files `dxcompiler.dll` and `dxil.dll` beside it.
3. Start the game. 
To remove the proxy, close the game and delete `d3d12.dll`.



## License

Starting with version 1.2, this project is licensed under the terms in [LICENSE](LICENSE). Versions released prior to 1.2 remain under the MIT License. See [THIRD_PARTY_NOTICES](THIRD_PARTY_NOTICES) for third-party component details.

Direct links to the official GitHub Releases and NexusMods pages are permitted. Re-uploads, mirrors, mod packs, derivative binary distributions, and commercial use are not permitted without prior written permission. This does not grant rights to the game or its assets, and does not cover the separately obtained DXC runtime files.

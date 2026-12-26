# XEquiem - REquiem Iris Xe D3D12 compatibility proxy (Xe-LP)
<img width="2600" height="744" alt="XEquiem" src="https://github.com/user-attachments/assets/c94dc709-1577-496b-b98b-0e45985eb9fc" />
A Windows x64 d3d12.dll proxy for Resident Evil Requiem on Intel Iris Xe.

> Note: If you only want to play the game, you do not need to build from source - use a prebuilt binary from an official release. The Build section is only for developers.


## What it does

The proxy forwards standard D3D12 calls to Windows while intercepting pipeline creation. At runtime, it patches incompatible DXIL shaders, validates and repairs the modified containers, replaces unsupported shaders with safe fallbacks, and falls back to direct pipeline creation when needed.

## Compatibility

- Windows x64 and a legal copy of the full game; tested with executable version `1.1.2.0` and `1.3.2.0` on Intel Iris Xe (i7-1165G7)


## Requirements

### For players 
- Intel Xe-LP GPU (targeted at 11th–14th gen Intel Core integrated graphics; primarily tested on Iris Xe)
- dxc_*.zip\bin\x64\dxcompiler.dll & dxil.dll placed next to d3d12.dll (not included; download them from an official [Microsoft DirectX Shader Compiler Distribution release](https://github.com/microsoft/DirectXShaderCompiler/releases/latest))


### For building from source
- rustup with the x86_64-pc-windows-msvc target and its rust-lld.exe linker
- dxc.exe with dxil.dll beside it (via DXC_PATH or PATH) when passing -RebuildNopShaders or when precompiled .dxil files are absent

## Install

1. Copy `d3d12.dll` (from an official release, or `build\d3d12.dll` if you built it) next to `re9.exe`
2. Copy the required DXC runtime files dxcompiler.dll and dxil.dll next to it
3. Start the game.
To remove the proxy, close the game and delete `d3d12.dll`

## Build

Run from the repository root in PowerShell (or RMB on the build file in explorer and choose "Run with PowerShell"):

```powershell
.\build.ps1
```

The resulting proxy is `build\d3d12.dll`.


## License

Starting with version 1.2, this project is licensed under the terms in [LICENSE](LICENSE). Versions released prior to 1.2 remain under the MIT License. See [THIRD_PARTY_NOTICES](THIRD_PARTY_NOTICES) for third-party component details.

Direct links to the official GitHub Releases and NexusMods pages are permitted. Re-uploads, mirrors, mod packs, derivative binary distributions, and commercial use are not permitted without prior written permission. This does not grant rights to the game or its assets, and does not cover the separately obtained DXC runtime files.

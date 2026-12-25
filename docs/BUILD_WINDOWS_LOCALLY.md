# Build VoicePilot AI on your Windows PC (no paid GitHub Actions)

The installer is compiled locally on your Windows computer. GitHub Actions is not used.

## One-time prerequisites

- Windows 10/11 64-bit
- Git for Windows
- Node.js 22
- Rust stable with the `x86_64-pc-windows-msvc` target
- Visual Studio 2022 Build Tools with **Desktop development with C++**
- Microsoft Edge WebView2 Runtime (normally present on current Windows 10/11 systems)

Install links:

- Git: https://git-scm.com/download/win
- Node.js 22: https://nodejs.org/en/download
- Rust: https://rustup.rs/
- Visual Studio C++ Build Tools: https://visualstudio.microsoft.com/visual-cpp-build-tools/

The script checks prerequisites first and does not silently install large developer toolchains.

## Build

Open PowerShell and run:

```powershell
Set-ExecutionPolicy -Scope Process Bypass
.scriptsuild-windows-local.ps1
```

The script clones the latest `main` branch into `$HOME\VoicePilotAI` if needed, or fast-forward updates that checkout. It installs npm dependencies, builds the frontend, runs Rust safety tests, builds the Tauri NSIS installer, verifies the EXE, and opens the output folder.

Expected output folder:

`src-tauri\target\release\bundle\nsis\`

## Cost and privacy

- No GitHub Actions runner is started and no Actions usage is consumed.
- No paid build service is used.
- The source remains in the existing repository; this does not make the repository public.
- Internet is still needed to download source dependencies and toolchain components.

## Troubleshooting

If prerequisite checks fail, install the named prerequisite and rerun. If a build step fails, share the full error and the last 30-50 lines of output. Do not repeatedly rerun without examining the error.

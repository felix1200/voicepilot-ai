$ErrorActionPreference = "Stop"

$RepoUrl = "https://github.com/felix1200/voicepilot-ai.git"
$RepoRoot = Join-Path $HOME "VoicePilotAI"

Write-Host ""
Write-Host "VoicePilot AI - Local Windows Builder" -ForegroundColor Cyan
Write-Host "Builds on this PC. No GitHub Actions runner or paid build service is used."
Write-Host ""

function Stop-WithGuide([string]$Message) {
  Write-Host $Message -ForegroundColor Red
  Write-Host ""
  Write-Host "Install the missing prerequisites, then run this script again:"
  Write-Host "1. Git for Windows: https://git-scm.com/download/win"
  Write-Host "2. Node.js 22: https://nodejs.org/en/download"
  Write-Host "3. Rust stable: https://rustup.rs/"
  Write-Host "4. Visual Studio 2022 Build Tools with 'Desktop development with C++': https://visualstudio.microsoft.com/visual-cpp-build-tools/"
  Write-Host ""
  throw "Prerequisites are incomplete. No build was started."
}

if (-not (Get-Command git -ErrorAction SilentlyContinue)) { Stop-WithGuide "Git was not found." }
if (-not (Get-Command node -ErrorAction SilentlyContinue)) { Stop-WithGuide "Node.js was not found." }
if (-not (Get-Command npm -ErrorAction SilentlyContinue)) { Stop-WithGuide "npm was not found." }
if (-not (Get-Command rustc -ErrorAction SilentlyContinue)) { Stop-WithGuide "Rust was not found." }
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { Stop-WithGuide "Cargo was not found." }

$NodeMajor = [int]((node -p "process.versions.node.split('.')[0]") | Out-String).Trim()
if ($NodeMajor -ne 22) { Stop-WithGuide "This build requires Node.js 22. Detected major version: $NodeMajor." }

$RustHost = (rustc -vV | Select-String "^host:").ToString()
if ($RustHost -notmatch "x86_64-pc-windows-msvc") {
  Stop-WithGuide "Rust must use x86_64-pc-windows-msvc. Detected: $RustHost"
}

$VsWhere = "C:\Program Files (x86)\Microsoft Visual Studio\Installer\vswhere.exe"
if (-not (Test-Path $VsWhere)) { Stop-WithGuide "Visual Studio C++ Build Tools were not detected." }
$VsInstall = & $VsWhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if (-not $VsInstall) { Stop-WithGuide "The Visual Studio C++ build tools workload is missing." }

if (-not (Test-Path (Join-Path $RepoRoot ".git"))) {
  if (Test-Path $RepoRoot) {
    $RepoRoot = Join-Path $HOME ("VoicePilotAI-" + (Get-Date -Format "yyyyMMdd-HHmmss"))
  }
  Write-Host "Downloading the latest main branch..."
  git clone --branch main --single-branch $RepoUrl $RepoRoot
  if ($LASTEXITCODE -ne 0) { throw "Git clone failed." }
} else {
  Write-Host "Updating the existing VoicePilot AI source..."
  git -C $RepoRoot pull --ff-only origin main
  if ($LASTEXITCODE -ne 0) { throw "Git update failed. Resolve local changes before building." }
}

Set-Location $RepoRoot
Write-Host ""
Write-Host "Installing JavaScript dependencies..."
npm install
if ($LASTEXITCODE -ne 0) { throw "npm install failed." }

Write-Host ""
Write-Host "Building the frontend..."
npm run build
if ($LASTEXITCODE -ne 0) { throw "Frontend build failed." }

Write-Host ""
Write-Host "Running Rust safety tests..."
cargo test --manifest-path src-tauri/Cargo.toml
if ($LASTEXITCODE -ne 0) { throw "Rust tests failed." }

Write-Host ""
Write-Host "Building the Windows installer..."
npm run tauri build
if ($LASTEXITCODE -ne 0) { throw "Tauri installer build failed." }

$InstallerDir = Join-Path $RepoRoot "src-tauri\target\release\bundle\nsis"
$Installer = Get-ChildItem $InstallerDir -Filter "*.exe" -File | Sort-Object LastWriteTime -Descending | Select-Object -First 1
if (-not $Installer) { throw "Build finished but no NSIS installer was found." }
if ($Installer.Length -lt 1MB) { throw "Installer is unexpectedly small ($($Installer.Length) bytes)." }

Write-Host ""
Write-Host "BUILD SUCCESSFUL" -ForegroundColor Green
Write-Host ("Installer: " + $Installer.FullName) -ForegroundColor Green
Write-Host ("Size: " + [math]::Round($Installer.Length / 1MB, 2) + " MB")
Start-Process explorer.exe -ArgumentList $InstallerDir

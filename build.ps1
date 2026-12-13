param(
    [switch]$Run,
    [switch]$UpdateLock
)

$ErrorActionPreference = 'Stop'
$root = $PSScriptRoot
$tools = Join-Path $root '.tools'
$cargoHome = Join-Path $tools 'cargo'
$rustupHome = Join-Path $tools 'rustup'
$cargo = Join-Path $cargoHome 'bin\cargo.exe'
$rustupInit = Join-Path $tools 'downloads\rustup-init-1.29.0-x86_64-pc-windows-msvc.exe'
$rustupInitSha256 = '86478e53f769379d7f0ebfa7c9aa97cb76ca92233f79aa2cc0dbee2efaac73c7'

$previousCargoHome = $env:CARGO_HOME
$previousRustupHome = $env:RUSTUP_HOME
$previousRustupPathCheck = $env:RUSTUP_INIT_SKIP_PATH_CHECK

try {
    New-Item -ItemType Directory -Force -Path (Split-Path -Parent $rustupInit) | Out-Null
    $env:CARGO_HOME = $cargoHome
    $env:RUSTUP_HOME = $rustupHome
    $env:RUSTUP_INIT_SKIP_PATH_CHECK = '1'

    if (-not (Test-Path -LiteralPath $cargo)) {
        if (-not (Test-Path -LiteralPath $rustupInit)) {
            Invoke-WebRequest `
                -Uri 'https://static.rust-lang.org/rustup/archive/1.29.0/x86_64-pc-windows-msvc/rustup-init.exe' `
                -OutFile $rustupInit
        }

        $actualSha256 = (Get-FileHash -Algorithm SHA256 -LiteralPath $rustupInit).Hash.ToLowerInvariant()
        if ($actualSha256 -ne $rustupInitSha256) {
            throw "rustup-init SHA-256 mismatch: expected $rustupInitSha256, got $actualSha256"
        }

        & $rustupInit -y --no-modify-path --profile minimal --default-host x86_64-pc-windows-msvc --default-toolchain stable
        if ($LASTEXITCODE -ne 0) {
            throw "rustup-init failed with exit code $LASTEXITCODE"
        }
    }

    $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
    if (-not (Test-Path -LiteralPath $vswhere)) {
        throw 'Visual Studio Installer vswhere.exe was not found.'
    }

    $vsInstall = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    if (-not $vsInstall) {
        throw 'Visual Studio C++ x64 build tools were not found.'
    }

    $vsDevCmd = Join-Path $vsInstall 'Common7\Tools\VsDevCmd.bat'
    if (-not (Test-Path -LiteralPath $vsDevCmd)) {
        throw "VsDevCmd.bat was not found under $vsInstall"
    }

    $cargoArgs = if ($Run) { 'run' } else { 'build' }
    if ((Test-Path -LiteralPath (Join-Path $root 'Cargo.lock')) -and -not $UpdateLock) {
        $cargoArgs += ' --locked'
    }

    $vswhereDirectory = Split-Path -Parent $vswhere
    $command = 'set "PATH={0};%PATH%" && call "{1}" -no_logo -arch=x64 -host_arch=x64 >nul && "{2}" {3}' -f $vswhereDirectory, $vsDevCmd, $cargo, $cargoArgs
    & $env:ComSpec /d /s /c $command
    if ($LASTEXITCODE -ne 0) {
        throw "cargo $cargoArgs failed with exit code $LASTEXITCODE"
    }
}
finally {
    $env:CARGO_HOME = $previousCargoHome
    $env:RUSTUP_HOME = $previousRustupHome
    $env:RUSTUP_INIT_SKIP_PATH_CHECK = $previousRustupPathCheck
}

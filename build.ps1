# Build NetRust + installer (Windows, Rust toolchain GNU atau MSVC).
# Pemakaian:  powershell -ExecutionPolicy Bypass -File build.ps1
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"

$host_triple = (rustc -vV | Select-String '^host: ').ToString().Split(' ')[1]
if ($host_triple -like '*-gnu') {
    # Toolchain GNU minimal tidak membawa libshlwapi.a; impor yang sama tersedia di windows-targets.
    $sysroot = (rustc --print sysroot).Trim()
    $env:Path = "$sysroot\lib\rustlib\$host_triple\bin\self-contained;$env:Path"
    $gnuLibs = Join-Path $PSScriptRoot 'target\gnu-libs'
    New-Item -ItemType Directory -Force $gnuLibs | Out-Null
    $winlib = Get-ChildItem "$env:USERPROFILE\.cargo\registry\src\*\windows_x86_64_gnu-0.52.*\lib\libwindows.0.52.0.a" | Select-Object -First 1
    if (-not $winlib) { cargo fetch; $winlib = Get-ChildItem "$env:USERPROFILE\.cargo\registry\src\*\windows_x86_64_gnu-0.52.*\lib\libwindows.0.52.0.a" | Select-Object -First 1 }
    Copy-Item $winlib.FullName (Join-Path $gnuLibs 'libshlwapi.a') -Force
    $env:CARGO_ENCODED_RUSTFLAGS = "-L" + [char]0x1f + $gnuLibs
}

cargo build --release --bin netrust
if ($LASTEXITCODE -ne 0) { throw 'Build netrust gagal' }
cargo build --release --manifest-path installer\Cargo.toml --target-dir target
if ($LASTEXITCODE -ne 0) { throw 'Build installer gagal' }

New-Item -ItemType Directory -Force dist | Out-Null
Copy-Item target\release\netrust.exe dist\NetRust.exe -Force
Copy-Item target\release\netrust-setup.exe dist\NetRust-Setup.exe -Force
Get-ChildItem dist | ForEach-Object { '{0,-20} {1,8:N0} KB' -f $_.Name, ($_.Length / 1KB) }

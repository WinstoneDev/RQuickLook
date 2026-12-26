<#
.SYNOPSIS
  Compile RQuickLook et produit le setup et l'archive portable d'une architecture.
.EXAMPLE
  ./scripts/package.ps1 -Arch x64
#>
param(
    [Parameter(Mandatory)] [ValidateSet('x64', 'arm64', 'x86')] [string] $Arch,
    [string] $Output = 'dist'
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$target = @{
    x64   = 'x86_64-pc-windows-msvc'
    arm64 = 'aarch64-pc-windows-msvc'
    x86   = 'i686-pc-windows-msvc'
}[$Arch]

Push-Location $root
try {
    $version = [regex]::Match((Get-Content Cargo.toml -Raw), '(?m)^version = "([^"]+)"').Groups[1].Value
    New-Item -ItemType Directory -Force $Output | Out-Null
    $Output = (Resolve-Path $Output).Path

    cargo build --release --locked --target $target
    if ($LASTEXITCODE) { throw 'La compilation a échoué.' }
    $built = Join-Path $root "target\$target\release"

    # Archive portable : l'application et l'outil de diagnostic.
    $stage = Join-Path $root "target\package\$Arch"
    if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
    New-Item -ItemType Directory -Force $stage | Out-Null
    Copy-Item "$built\rquicklook-host.exe" "$stage\RQuickLook.exe"
    Copy-Item "$built\rquicklook.exe" "$stage\rquicklook-cli.exe"
    Copy-Item LICENSE "$stage\LICENSE.txt"
    Copy-Item README.md, CHANGELOG.md $stage
    Compress-Archive "$stage\*" "$Output\RQuickLook-$version-portable-$Arch.zip" -Force

    $iscc = @(
        (Get-Command iscc -ErrorAction SilentlyContinue).Source
        "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
        "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
        "$env:ProgramFiles\Inno Setup 6\ISCC.exe"
    ) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
    if (-not $iscc) { throw 'Inno Setup 6 est requis : winget install JRSoftware.InnoSetup' }
    & $iscc /Qp "/DAppVersion=$version" "/DArch=$Arch" "/DSourceExe=$built\rquicklook-host.exe" "/DOutputDir=$Output" installer\rquicklook.iss
    if ($LASTEXITCODE) { throw 'La création du setup a échoué.' }
    Get-ChildItem $Output -Filter "*-$Arch.*" | Select-Object Name, Length
} finally {
    Pop-Location
}

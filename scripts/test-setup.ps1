<#
.SYNOPSIS
  Vérifie un setup sur cette machine : installation, mise à jour application ouverte,
  désinstallation sans résidu. Refuse de toucher à une installation existante.
#>
param([Parameter(Mandatory)] [string] $Setup)
$ErrorActionPreference = 'Stop'
$folder = Join-Path ([IO.Path]::GetTempPath()) "rquicklook setup $PID"
$exe = "$folder\RQuickLook.exe"
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$entry = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{6E0C2C0B-5B0E-4E0B-9C57-2F6D3A8B71D4}_is1'
$container = "$env:LOCALAPPDATA\Packages\RQuickLook.Decoder"
$links = @(
    (Join-Path ([Environment]::GetFolderPath('Programs')) 'RQuickLook.lnk')
    (Join-Path ([Environment]::GetFolderPath('DesktopDirectory')) 'RQuickLook.lnk')
)
function Assert([bool] $condition, [string] $text) {
    if (-not $condition) { throw "ÉCHEC : $text" }
    Write-Host "ok : $text"
}
function Invoke-Checked([string] $program, [string[]] $arguments) {
    $process = Start-Process $program $arguments -PassThru -Wait
    if ($process.ExitCode) { throw "$program : code $($process.ExitCode)" }
}
function Test-Autostart { [bool](Get-ItemProperty $run -Name RQuickLook -ErrorAction SilentlyContinue) }

if (Test-Path $entry) { throw 'RQuickLook est déjà installé : test refusé.' }
$options = '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', "/DIR=`"$folder`"", '/TASKS="startmenu,desktop"'

Invoke-Checked $Setup $options
Assert (Test-Path $exe) 'programme installé dans le dossier choisi'
Assert (@($links | Where-Object { Test-Path $_ }).Count -eq 2) 'raccourcis du menu Démarrer et du Bureau'
Assert (-not (Test-Autostart)) 'démarrage automatique désactivé par défaut'

$app = Start-Process $exe -PassThru
Start-Sleep 2
Assert (-not $app.HasExited) 'application en attente'
Invoke-Checked $Setup $options
Assert $app.HasExited 'instance fermée pendant la mise à jour'

# Comme le fait l'application elle-même : elle doit revenir toute seule.
# « -Wait » attendrait aussi l'application rouverte, donc sans fin.
$update = Start-Process $Setup ($options + '/UPDATEFROM=0.0.1') -PassThru
$null = $update.Handle
Assert $update.WaitForExit(120000) 'mise à jour automatique terminée'
Assert ($update.ExitCode -eq 0) 'mise à jour automatique réussie'
Start-Sleep 3
$app = Get-Process RQuickLook -ErrorAction SilentlyContinue | Where-Object Path -eq $exe
Assert (@($app).Count -eq 1) 'application rouverte après une mise à jour automatique'
$null = $app.Handle
Invoke-Checked $exe '--autostart', 'on'
Assert (Test-Autostart) 'démarrage activé depuis le menu'
Invoke-Checked $exe '--self-test'
Assert (Test-Path $container) 'décodage confiné vérifié sur la copie installée'
Invoke-Checked "$folder\unins000.exe" '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART'
# Le désinstalleur se termine dans une copie temporaire.
for ($i = 0; $i -lt 50 -and (Test-Path $folder); $i++) { Start-Sleep -Milliseconds 200 }
Assert $app.HasExited 'instance fermée pendant la désinstallation'
Assert (-not (Test-Path $folder)) 'dossier supprimé'
Assert (-not ($links | Where-Object { Test-Path $_ })) 'aucun raccourci résiduel'
Assert (-not (Test-Autostart)) 'aucun démarrage automatique résiduel'
Assert (-not (Test-Path $entry)) 'entrée des Paramètres supprimée'
Assert (-not (Test-Path $container)) 'aucun conteneur résiduel'

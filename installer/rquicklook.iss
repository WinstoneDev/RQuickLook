; Programme d'installation. Appelé par scripts/package.ps1, qui définit :
;   AppVersion  version lue dans Cargo.toml
;   Arch        x64, arm64 ou x86
;   SourceExe   exécutable compilé pour cette architecture
;   OutputDir   dossier de sortie
#ifndef AppVersion
  #error Lancer scripts/package.ps1
#endif

[Setup]
AppId={{6E0C2C0B-5B0E-4E0B-9C57-2F6D3A8B71D4}
AppName=RQuickLook
AppVersion={#AppVersion}
AppVerName=RQuickLook {#AppVersion}
AppPublisher=WinstoneDev
AppPublisherURL=https://github.com/WinstoneDev/RQuickLook
AppSupportURL=https://github.com/WinstoneDev/RQuickLook/issues
AppUpdatesURL=https://github.com/WinstoneDev/RQuickLook/releases
VersionInfoVersion={#AppVersion}
; Pour l'utilisateur courant : aucun droit d'administrateur demandé.
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\RQuickLook
; Assistant complet : accueil, licence, dossier, options, récapitulatif, fin.
DisableWelcomePage=no
DisableDirPage=no
DisableReadyPage=no
DisableProgramGroupPage=yes
MinVersion=10.0.17763
#if Arch == "arm64"
ArchitecturesAllowed=arm64
ArchitecturesInstallIn64BitMode=arm64
#elif Arch == "x64"
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
#endif
LicenseFile=..\LICENSE
SetupIconFile=..\assets\rquicklook.ico
UninstallDisplayIcon={app}\RQuickLook.exe
OutputDir={#OutputDir}
OutputBaseFilename=RQuickLook-{#AppVersion}-setup-{#Arch}
Compression=lzma2/max
SolidCompression=yes
; Images produites par art.py, claires ou sombres selon le thème de Windows.
WizardStyle=modern dynamic
WizardImageFile=images\side-light-100.png,images\side-light-150.png,images\side-light-200.png
WizardImageFileDynamicDark=images\side-dark-100.png,images\side-dark-150.png,images\side-dark-200.png
WizardSmallImageFile=images\icon-58.png,images\icon-87.png,images\icon-116.png
WizardSmallImageFileDynamicDark=images\icon-58.png,images\icon-87.png,images\icon-116.png
CloseApplications=no

[Languages]
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
fr.Shortcuts=Raccourcis :
en.Shortcuts=Shortcuts:
fr.StartMenu=Ajouter RQuickLook au menu Démarrer
en.StartMenu=Add RQuickLook to the Start menu
fr.Desktop=Créer un raccourci sur le Bureau
en.Desktop=Create a desktop shortcut
fr.Startup=Démarrage :
en.Startup=Startup:
fr.Autostart=Lancer RQuickLook au démarrage de Windows
en.Autostart=Start RQuickLook when Windows starts
fr.StillRunning=RQuickLook est encore ouvert. Fermez-le depuis la zone de notification, puis réessayez.
en.StillRunning=RQuickLook is still running. Quit it from the notification area, then try again.

[Tasks]
Name: "startmenu"; Description: "{cm:StartMenu}"; GroupDescription: "{cm:Shortcuts}"
Name: "desktop"; Description: "{cm:Desktop}"; GroupDescription: "{cm:Shortcuts}"; Flags: unchecked
Name: "autostart"; Description: "{cm:Autostart}"; GroupDescription: "{cm:Startup}"; Flags: unchecked

[Files]
Source: "{#SourceExe}"; DestDir: "{app}"; DestName: "RQuickLook.exe"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\RQuickLook"; Filename: "{app}\RQuickLook.exe"; Tasks: startmenu
Name: "{userdesktop}\RQuickLook"; Filename: "{app}\RQuickLook.exe"; Tasks: desktop

[Registry]
; Reprend une copie installée par « rquicklook-host --install ».
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Uninstall\RQuickLook"; Flags: deletekey dontcreatekey
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "RQuickLook"; ValueData: """{app}\RQuickLook.exe"""; Tasks: autostart
; Retirée même si le démarrage a été activé plus tard depuis le menu de l'application.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "RQuickLook"; Flags: dontcreatekey uninsdeletevalue

[Run]
Filename: "{app}\RQuickLook.exe"; Description: "{cm:LaunchProgram,RQuickLook}"; Flags: nowait postinstall skipifsilent

[Code]
{ Ferme l'instance active ; vrai s'il n'en reste aucune. }
function QuitRunning(): Boolean;
var
  Code: Integer;
  Exe: String;
begin
  Exe := ExpandConstant('{app}\RQuickLook.exe');
  Result := True;
  if FileExists(Exe) then
    Result := Exec(Exe, '--quit', '', SW_HIDE, ewWaitUntilTerminated, Code) and (Code = 0);
  { Le processus rend son fichier un instant après sa fenêtre. }
  Sleep(300);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  if not QuitRunning() then
    Result := CustomMessage('StillRunning');
end;

{ Mise à jour demandée par l'application : la rouvrir, même si l'installation a échoué. }
procedure DeinitializeSetup();
var
  From: String;
  Code: Integer;
begin
  From := ExpandConstant('{param:UPDATEFROM}');
  if From <> '' then
  try
    Exec(ExpandConstant('{app}\RQuickLook.exe'), '--updated ' + AddQuotes(From), '', SW_SHOWNORMAL, ewNoWait, Code);
  except
    { Dossier encore inconnu : l'installation n'a pas commencé. }
  end;
end;

function InitializeUninstall(): Boolean;
begin
  Result := QuitRunning();
  if not Result then
    SuppressibleMsgBox(CustomMessage('StillRunning'), mbError, MB_OK, IDOK);
end;

{ Le conteneur du décodage isolé appartient à Windows : le retirer avant le programme. }
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Code: Integer;
begin
  if CurUninstallStep = usUninstall then
    Exec(ExpandConstant('{app}\RQuickLook.exe'), '--clean', '', SW_HIDE, ewWaitUntilTerminated, Code);
end;

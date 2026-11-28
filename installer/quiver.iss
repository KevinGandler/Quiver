; quiver.iss — Bauplan für den Quiver-Installer (Inno Setup 6)
;
; Bauen: im Projektordner  .\setup-bauen.ps1  ausführen
;        (baut erst quiver.exe, dann target\installer\QuiverSetup.exe)
;
; Die Version wird automatisch aus quiver.exe gelesen (kommt aus der Cargo.toml).

#if Ver < EncodeVer(6,6,0)
  #error Inno Setup 6.6 oder neuer nötig (für das dunkle Design). Aktualisieren: winget upgrade JRSoftware.InnoSetup
#endif

#define AppExe AddBackslash(SourcePath) + "..\target\release\quiver.exe"
#define AppVersion GetStringFileInfo(AppExe, "ProductVersion")

[Setup]
; Feste Kennung — NIE ändern, sonst erkennt Windows Updates nicht als dasselbe Programm
AppId={{2E1DD8B0-F4AC-49BD-B785-14E6D43295C3}
AppName=Quiver
AppVersion={#AppVersion}
AppVerName=Quiver {#AppVersion}
AppPublisher=Kevin Gandler
AppPublisherURL=https://github.com/KevinGandler/quiver
AppSupportURL=https://github.com/KevinGandler/quiver/issues
AppUpdatesURL=https://github.com/KevinGandler/quiver/releases
VersionInfoVersion={#AppVersion}
; Standard: "Für alle Benutzer" → C:\Program Files\Quiver (wie andere Programme, braucht Admin).
; Im ersten Dialog kann man stattdessen "Nur für mich" wählen (ohne Admin, in AppData).
PrivilegesRequired=admin
PrivilegesRequiredOverridesAllowed=dialog commandline
DefaultDirName={autopf}\Quiver
DisableDirPage=no
DisableProgramGroupPage=yes
UninstallDisplayName=Quiver
UninstallDisplayIcon={app}\quiver.exe
SetupIconFile=..\assets\quiver.ico
; Dunkles Design wie das Quiver-Einstellungsfenster
WizardStyle=modern dark hidebevels
WizardBackColor=#101116
WizardSizePercent=110
WizardImageFile=gross-100.bmp,gross-200.bmp
WizardSmallImageFile=klein-100.bmp,klein-200.bmp
OutputDir=..\target\installer
OutputBaseFilename=QuiverSetup
Compression=lzma2/ultra64
SolidCompression=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
; Quiver beenden wir selbst (siehe [Code]) — nicht den Windows-Neustart-Manager fragen
CloseApplications=no
RestartApplications=no

[Languages]
Name: "german"; MessagesFile: "compiler:Languages\German.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
german.Autostart=Mit Windows starten
english.Autostart=Start with Windows
german.EinstellungenLoeschen=Auch deine Docks und Einstellungen löschen?%n%nMit „Nein“ bleiben sie erhalten, falls du Quiver später wieder installierst.
english.EinstellungenLoeschen=Also delete your docks and settings?%n%nChoose "No" to keep them in case you install Quiver again later.

[Tasks]
Name: "autostart"; Description: "{cm:Autostart}"
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Quiver"; Filename: "{app}\quiver.exe"
Name: "{autodesktop}\Quiver"; Filename: "{app}\quiver.exe"; Tasks: desktopicon

[Run]
; Autostart wie im Setup gewählt — nur bei einer normalen Installation, nicht bei stillen
; Updates (sonst würde ein Update deine Einstellung im Task-Manager überschreiben)
Filename: "{app}\quiver.exe"; Parameters: "--autostart an"; Tasks: autostart; Flags: runasoriginaluser waituntilterminated; Check: not WizardSilent
Filename: "{app}\quiver.exe"; Parameters: "--autostart aus"; Tasks: not autostart; Flags: runasoriginaluser waituntilterminated; Check: not WizardSilent
; Normale Installation: Häkchen "Quiver starten" am Ende
Filename: "{app}\quiver.exe"; Description: "{cm:LaunchProgram,Quiver}"; Flags: nowait postinstall skipifsilent runasoriginaluser
; Stilles Update (aus Quiver heraus): gleich wieder starten und die Einstellungen öffnen
Filename: "{app}\quiver.exe"; Parameters: "--nach-update"; Flags: nowait runasoriginaluser; Check: WizardSilent

[UninstallDelete]
Type: files; Name: "{app}\quiver.exe.alt"
Type: files; Name: "{app}\quiver.exe.neu"

[Code]
const
  WM_CLOSE = $0010;

{ Laufendes Quiver beenden (das schließt auch ein offenes Einstellungsfenster) }
procedure QuiverBeenden();
var
  Fenster: HWND;
  I: Integer;
begin
  Fenster := FindWindowByClassName('QuiverSteuerung');
  if Fenster <> 0 then
  begin
    PostMessage(Fenster, WM_CLOSE, 0, 0);
    I := 0;
    while (FindWindowByClassName('QuiverSteuerung') <> 0) and (I < 50) do
    begin
      Sleep(100);
      I := I + 1;
    end;
  end;
  { Das Einstellungsfenster ist ein eigener Prozess — kurz warten, bis es zu ist }
  I := 0;
  while (FindWindowByWindowName('Quiver – Einstellungen') <> 0) and (I < 30) do
  begin
    Sleep(100);
    I := I + 1;
  end;
  Sleep(300);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  QuiverBeenden();
  Result := '';
end;

function InitializeUninstall(): Boolean;
begin
  QuiverBeenden();
  Result := True;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
  begin
    { Autostart-Eintrag (inkl. Schalter aus dem Task-Manager) entfernen }
    RegDeleteValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Run', 'Quiver');
    RegDeleteValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run', 'Quiver');
    { Docks + Einstellungen nur auf Wunsch löschen }
    if not UninstallSilent then
      if MsgBox(CustomMessage('EinstellungenLoeschen'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
        DelTree(ExpandConstant('{userappdata}\Quiver'), True, True, True);
  end;
end;

#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif

[Setup]
AppId={{56A81E0C-FB18-43DB-9F74-D9FCFCAD9A30}
AppName=Launcher RP
AppVersion={#AppVersion}
AppPublisher=Launcher RP
DefaultDirName={autopf}\Launcher RP
DefaultGroupName=Launcher RP
OutputBaseFilename=LauncherRP-Setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=yes
RestartApplications=yes
UninstallDisplayName=Launcher RP

[Files]
Source: "..\target\release\launcher-rp.exe"; DestDir: "{app}"; DestName: "LauncherRP.exe"; Flags: ignoreversion

[InstallDelete]
Type: files; Name: "{app}\NorthsideLauncher.exe"

[Icons]
Name: "{autoprograms}\Launcher RP"; Filename: "{app}\LauncherRP.exe"
Name: "{autodesktop}\Launcher RP"; Filename: "{app}\LauncherRP.exe"; Tasks: desktopicon

[Tasks]
Name: "desktopicon"; Description: "Criar atalho na área de trabalho"; GroupDescription: "Atalhos:"; Flags: unchecked

[Run]
Filename: "{app}\LauncherRP.exe"; Description: "Abrir Launcher RP"; Flags: postinstall nowait skipifsilent

[Code]
procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssInstall then
  begin
    DeleteFile(ExpandConstant('{autoprograms}\Northside Launcher.lnk'));
    DeleteFile(ExpandConstant('{autodesktop}\Northside Launcher.lnk'));
  end;
end;

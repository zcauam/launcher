#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif

[Setup]
AppId={{56A81E0C-FB18-43DB-9F74-D9FCFCAD9A30}
AppName=Northside Launcher
AppVersion={#AppVersion}
AppPublisher=Northside Roleplay
DefaultDirName={autopf}\Northside Launcher
DefaultGroupName=Northside Launcher
OutputBaseFilename=NorthsideLauncher-Setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=yes
RestartApplications=yes
UninstallDisplayName=Northside Launcher

[Files]
Source: "..\target\release\northside-launcher.exe"; DestDir: "{app}"; DestName: "NorthsideLauncher.exe"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Northside Launcher"; Filename: "{app}\NorthsideLauncher.exe"
Name: "{autodesktop}\Northside Launcher"; Filename: "{app}\NorthsideLauncher.exe"; Tasks: desktopicon

[Tasks]
Name: "desktopicon"; Description: "Criar atalho na área de trabalho"; GroupDescription: "Atalhos:"; Flags: unchecked

[Run]
Filename: "{app}\NorthsideLauncher.exe"; Description: "Abrir Northside Launcher"; Flags: postinstall nowait skipifsilent

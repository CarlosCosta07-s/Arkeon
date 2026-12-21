; Arkeon Windows x64 diagnostic installer.
; This package does NOT contain a playable Pokémon Platinum build.

#define AppName "Arkeon PC Test"
#define AppVersion "0.1.0-test"
#define AppPublisher "Arkeon Project"
#define AppExeHost "arkeon-window-host.exe"

[Setup]
AppId={{8A2F67E1-3A51-4A9C-9D9B-2B2C8E77F0A1}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher={#AppPublisher}
DefaultDirName={autopf}\Arkeon PC Test
DefaultGroupName=Arkeon PC Test
OutputDir=..\dist
OutputBaseFilename=Arkeon-PC-Test-Setup-x64
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
UninstallDisplayName={#AppName}
PrivilegesRequired=admin
CloseApplications=yes

[Files]
Source: "..\\dist\\arkeon-window-host.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\\dist\\arkeon.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\\dist\\README-TESTE.txt"; DestDir: "{app}"; Flags: isreadme

[Icons]
Name: "{group}\Arkeon - Janela de diagnóstico"; Filename: "{app}\arkeon-window-host.exe"
Name: "{group}\Arkeon - Pasta de instalação"; Filename: "{app}"

[Run]
Filename: "{app}\arkeon-window-host.exe"; Description: "Abrir a janela de diagnóstico do Arkeon"; Flags: postinstall nowait skipifsilent

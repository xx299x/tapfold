[Setup]
AppId=Tapfold
AppName=Tapfold
SetupIconFile=tapfold.ico
AppVersion=0.2.5
DefaultDirName={localappdata}\Programs\Tapfold
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
UninstallDisplayIcon={app}\tapfold.ico
OutputDir=..\target
OutputBaseFilename=Tapfold-windows-x64-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern

[Files]
Source: "..\LICENSE"; DestDir: "{app}"
Source: "..\docs\*.md"; DestDir: "{app}\docs"
Source: "..\target\release\tapfold.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\vendor\kanata\LICENSE"; DestDir: "{app}\kanata"
Source: "..\vendor\kanata\GPL-3"; DestDir: "{app}\kanata"
Source: "..\vendor\kanata\manifest.json"; DestDir: "{app}\kanata"
Source: "..\README.md"; DestDir: "{app}"
Source: "..\THIRD-PARTY-NOTICES.txt"; DestDir: "{app}"
Source: "..\packaging\tapfold.ico"; DestDir: "{app}"
Source: "..\docs\*.png"; DestDir: "{app}\docs"
Source: "..\assets\*.png"; DestDir: "{app}\assets"

[Icons]
Name: "{autoprograms}\Tapfold"; Filename: "{app}\tapfold.exe"; IconFilename: "{app}\tapfold.ico"

[Run]
Filename: "{app}\tapfold.exe"; Description: "Launch Tapfold"; Flags: nowait postinstall skipifsilent

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueName: "Tapfold"; ValueType: none; Flags: uninsdeletevalue dontcreatekey

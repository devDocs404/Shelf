#ifndef AppVersion
  #error AppVersion must be supplied by package.ps1
#endif
#ifndef AppBinary
  #define AppBinary AddBackslash(SourcePath) + "..\target\release\shelf.exe"
#endif

[Setup]
AppId=devDocs404.Shelf
AppName=Shelf
AppVersion={#AppVersion}
AppVerName=Shelf {#AppVersion}
AppPublisher=devDocs404
AppPublisherURL=https://github.com/devDocs404/Shelf
AppUpdatesURL=https://github.com/devDocs404/Shelf/releases
AppSupportURL=https://github.com/devDocs404/Shelf/issues
DefaultDirName={localappdata}\Programs\Shelf
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
MinVersion=10.0
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
LicenseFile=..\LICENSE
SetupIconFile=..\assets\shelf.ico
UninstallDisplayIcon={app}\shelf.exe
UninstallDisplayName=Shelf
OutputDir=..\dist
OutputBaseFilename=Shelf-v{#AppVersion}-windows-x86_64-setup
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern dynamic
VersionInfoVersion={#AppVersion}
VersionInfoProductName=Shelf
VersionInfoProductVersion={#AppVersion}
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "{#AppBinary}"; DestDir: "{app}"; DestName: "shelf.exe"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\Shelf"; Filename: "{app}\shelf.exe"; WorkingDir: "{app}"; Comment: "Ultra-light native Rust app launcher"
Name: "{userdesktop}\Shelf"; Filename: "{app}\shelf.exe"; WorkingDir: "{app}"; Comment: "Ultra-light native Rust app launcher"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\App Paths\shelf.exe"; ValueType: string; ValueName: ""; ValueData: "{app}\shelf.exe"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\App Paths\shelf.exe"; ValueType: string; ValueName: "Path"; ValueData: "{app}"

[Run]
Filename: "{app}\shelf.exe"; Description: "{cm:LaunchProgram,Shelf}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
Type: files; Name: "{app}\shelf.exe.old"
Type: files; Name: "{app}\shelf.exe.new"

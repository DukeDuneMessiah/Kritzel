[Setup]
AppId=ch.kritzel.desktop
AppName=Kritzel
AppVersion={#ReleaseVersion}
AppPublisher=Kritzel
AppPublisherURL=https://github.com/DukeDuneMessiah/Kritzel
DefaultDirName={localappdata}\Programs\Kritzel
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=yes
RestartApplications=no
UninstallDisplayIcon={app}\Kritzel.exe
SetupIconFile=kritzel.ico
OutputDir=..\..\release
OutputBaseFilename=Kritzel-Setup
WizardStyle=modern
Compression=lzma2

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "german"; MessagesFile: "compiler:Languages\German.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "..\..\release\kritzel-windows-x64.exe"; DestDir: "{app}"; DestName: "Kritzel.exe"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\Kritzel"; Filename: "{app}\Kritzel.exe"
Name: "{userdesktop}\Kritzel"; Filename: "{app}\Kritzel.exe"; Tasks: desktopicon

; Установщик приложения mus-term для Windows (Inno Setup 6).
; iscc /DAppVersion=0.4.0 /DAppExe=путь\к\mus-term.exe packaging\windows\mus-term.iss

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef AppExe
  #define AppExe "..\..\target\release\mus-term.exe"
#endif

[Setup]
AppId={{8F3C2A1E-6B4D-4E8A-9C7F-2D5B1A0E3C47}
AppName=mus-term
AppVersion={#AppVersion}
AppPublisher=uncelsem
AppPublisherURL=https://github.com/uncelsem/mus-term
DefaultDirName={localappdata}\Programs\mus-term
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
OutputDir=..\..\release-assets
OutputBaseFilename=mus-term-setup
SetupIconFile=..\..\assets\app\icon.ico
UninstallDisplayIcon={app}\mus-term.exe
Compression=lzma2
SolidCompression=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
WizardStyle=modern
CloseApplications=yes

[Languages]
Name: "ru"; MessagesFile: "compiler:Languages\Russian.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#AppExe}"; DestDir: "{app}"; DestName: "mus-term.exe"; Flags: ignoreversion
Source: "..\..\assets\app\DejaVu-LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\mus-term"; Filename: "{app}\mus-term.exe"
Name: "{autodesktop}\mus-term"; Filename: "{app}\mus-term.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\mus-term.exe"; Description: "{cm:LaunchProgram,mus-term}"; Flags: nowait postinstall skipifsilent

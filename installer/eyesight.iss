; Built with tools\make-installer.ps1, which needs Inno Setup 6.
; Installs for the current user only, so it needs no administrator rights.

#define Exe "..\target\release\eyesight.exe"

; A test in src\files.rs checks that every type Eyesight opens is in here.
#define PhotoCount 17
#dim Photos[PhotoCount] {"jpg", "jpeg", "jfif", "jpe", "png", "webp", "bmp", "tif", "tiff", "ico", "gif", "heic", "heif", "avif", "jxl", "tga", "qoi"}
#define VideoCount 16
#dim Videos[VideoCount] {"mp4", "m4v", "mov", "mkv", "webm", "avi", "wmv", "flv", "mpg", "mpeg", "ts", "m2ts", "mts", "3gp", "ogv", "vob"}
#define I

[Setup]
AppId={{6C3E1D0A-5B7F-4E0B-9C62-7D1F3A84E5B1}
AppName=Eyesight
AppVersion={#GetFileProductVersion(Exe)}
AppPublisher=Eyesight
DefaultDirName={autopf}\Eyesight
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
DisableProgramGroupPage=yes
DisableDirPage=yes
ChangesAssociations=yes
SetupIconFile=..\design\kit\eyesight.ico
UninstallDisplayIcon={app}\eyesight.exe
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
OutputDir=..\target\installer
OutputBaseFilename=Eyesight setup

[Files]
Source: "{#Exe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\vendor\mpv\libmpv-2.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\target\THIRD-PARTY-LICENSES.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Eyesight"; Filename: "{app}\eyesight.exe"

[Registry]
#define Classes "Software\Classes"
#define Command '""{app}\eyesight.exe"" ""%1""'

; The two kinds of file, and what opening one does.
Root: HKCU; Subkey: "{#Classes}\Eyesight.Photo"; ValueType: string; ValueData: "Photo"; Flags: uninsdeletekey
Root: HKCU; Subkey: "{#Classes}\Eyesight.Photo\DefaultIcon"; ValueType: string; ValueData: "{app}\eyesight.exe,0"
Root: HKCU; Subkey: "{#Classes}\Eyesight.Photo\shell\open\command"; ValueType: string; ValueData: "{#Command}"
Root: HKCU; Subkey: "{#Classes}\Eyesight.Video"; ValueType: string; ValueData: "Video"; Flags: uninsdeletekey
Root: HKCU; Subkey: "{#Classes}\Eyesight.Video\DefaultIcon"; ValueType: string; ValueData: "{app}\eyesight.exe,0"
Root: HKCU; Subkey: "{#Classes}\Eyesight.Video\shell\open\command"; ValueType: string; ValueData: "{#Command}"

; Puts Eyesight in Windows Settings under "Default apps".
Root: HKCU; Subkey: "Software\RegisteredApplications"; ValueType: string; ValueName: "Eyesight"; ValueData: "Software\Eyesight\Capabilities"; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Eyesight"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Eyesight\Capabilities"; ValueType: string; ValueName: "ApplicationName"; ValueData: "Eyesight"
Root: HKCU; Subkey: "Software\Eyesight\Capabilities"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "Views photos and videos"

; Puts Eyesight under "Open with" for each type. Windows only lets the user choose the default.
#sub AddPhoto
Root: HKCU; Subkey: "{#Classes}\.{#Photos[I]}\OpenWithProgids"; ValueType: string; ValueName: "Eyesight.Photo"; ValueData: ""; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Eyesight\Capabilities\FileAssociations"; ValueType: string; ValueName: ".{#Photos[I]}"; ValueData: "Eyesight.Photo"
#endsub
#for {I = 0; I < PhotoCount; I++} AddPhoto
#sub AddVideo
Root: HKCU; Subkey: "{#Classes}\.{#Videos[I]}\OpenWithProgids"; ValueType: string; ValueName: "Eyesight.Video"; ValueData: ""; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Eyesight\Capabilities\FileAssociations"; ValueType: string; ValueName: ".{#Videos[I]}"; ValueData: "Eyesight.Video"
#endsub
#for {I = 0; I < VideoCount; I++} AddVideo

[Run]
Filename: "{app}\eyesight.exe"; Description: "Open Eyesight"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
Type: files; Name: "{userappdata}\Eyesight\settings.txt"
Type: files; Name: "{userappdata}\Eyesight\sent.txt"
Type: files; Name: "{userappdata}\Eyesight\lock"
Type: dirifempty; Name: "{userappdata}\Eyesight"

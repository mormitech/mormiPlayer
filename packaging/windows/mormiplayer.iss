; The Windows installer (Inno Setup 6). Build it with packaging/windows/make-installer.ps1,
; which writes formats.iss (the file types, from packaging/formats.tsv) and passes the
; version. It installs for the current user without admin rights (or for everyone, if asked),
; adds a Start menu entry, puts mormiPlayer in "Open with" and Settings → Default apps for
; every type, and an "Add to mormiPlayer playlist" entry on their right-click menu. It does
; not take over any type: the user chooses mormiPlayer as the default in Windows.

#ifndef Version
  #define Version "0.0.0"
#endif
#ifndef Source
  #define Source "..\..\dist\mormiPlayer"
#endif

[Setup]
AppId={{6B2C3F7E-9A41-4F0B-8E7C-6D0A1C9B2E55}
AppName=mormiPlayer
AppVersion={#Version}
AppVerName=mormiPlayer {#Version}
AppPublisher=mormitech
AppPublisherURL=https://github.com/mormitech/mormiPlayer
AppSupportURL=https://github.com/mormitech/mormiPlayer/issues
DefaultDirName={autopf}\mormiPlayer
DefaultGroupName=mormiPlayer
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
LicenseFile={#Source}\LICENSE
SetupIconFile=..\icon\mormiplayer.ico
UninstallDisplayIcon={app}\mormiplayer.exe
OutputDir=..\..
OutputBaseFilename=mormiPlayer-windows-x64-setup
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ChangesAssociations=yes
CloseApplications=yes

[Tasks]
Name: desktopicon; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#Source}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{autoprograms}\mormiPlayer"; Filename: "{app}\mormiplayer.exe"
Name: "{autodesktop}\mormiPlayer"; Filename: "{app}\mormiplayer.exe"; Tasks: desktopicon

[Registry]
; the program, for "Open with"
Root: HKA; Subkey: "Software\Classes\Applications\mormiplayer.exe"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "mormiPlayer"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\mormiplayer.exe\DefaultIcon"; ValueType: string; ValueData: """{app}\mormiplayer.exe"",0"
Root: HKA; Subkey: "Software\Classes\Applications\mormiplayer.exe\shell\open\command"; ValueType: string; ValueData: """{app}\mormiplayer.exe"" ""%1"""
; Settings → Default apps
Root: HKA; Subkey: "Software\mormiPlayer"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\mormiPlayer\Capabilities"; ValueType: string; ValueName: "ApplicationName"; ValueData: "mormiPlayer"
Root: HKA; Subkey: "Software\mormiPlayer\Capabilities"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "An MPC-HC style video player"
Root: HKA; Subkey: "Software\mormiPlayer\Capabilities"; ValueType: string; ValueName: "ApplicationIcon"; ValueData: """{app}\mormiplayer.exe"",0"
Root: HKA; Subkey: "Software\RegisteredApplications"; ValueType: string; ValueName: "mormiPlayer"; ValueData: "Software\mormiPlayer\Capabilities"; Flags: uninsdeletevalue
; one ProgID per kind and each file type (formats.iss: OpenWithProgids, SupportedTypes,
; FileAssociations)
#include "formats.iss"

[Run]
Filename: "{app}\mormiplayer.exe"; Description: "{cm:LaunchProgram,mormiPlayer}"; Flags: nowait postinstall skipifsilent

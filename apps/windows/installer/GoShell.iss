; Installer GoShell untuk Windows (Inno Setup 6.3+).
; Build:
;   iscc /DAppVersion=0.1.0 /DArch=x64 /DSourceDir=..\publish\win-x64 /DOutputDir=..\dist GoShell.iss
; Hasil: GoShell-<versi>-Windows-<arch>-Setup.exe
; Dipasang per user (tanpa admin) di %LOCALAPPDATA%\Programs\GoShell.

#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif
#ifndef Arch
  #define Arch "x64"
#endif
#ifndef SourceDir
  #define SourceDir "..\publish\win-" + Arch
#endif
#ifndef OutputDir
  #define OutputDir "..\dist"
#endif
; x64 juga boleh dipasang di Windows ARM (lewat emulasi)
#if Arch == "x64"
  #define ArchAllowed "x64compatible"
#else
  #define ArchAllowed "arm64"
#endif
; Skema URL login Google (sama dengan GoogleAuth.Scheme di app)
#ifndef OAuthScheme
  #define OAuthScheme ""
#endif

[Setup]
AppId={{B2F0C7A4-3E59-4C1D-8A6B-5D9E2F41C7E3}
AppName=GoShell
AppVersion={#AppVersion}
AppVerName=GoShell {#AppVersion}
AppPublisher=GoShell
AppPublisherURL=https://github.com/goshell-app/goshell
AppSupportURL=https://github.com/goshell-app/goshell/issues
AppUpdatesURL=https://github.com/goshell-app/goshell/releases/latest
DefaultDirName={localappdata}\Programs\GoShell
DefaultGroupName=GoShell
DisableProgramGroupPage=yes
DisableDirPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed={#ArchAllowed}
ArchitecturesInstallIn64BitMode={#ArchAllowed}
MinVersion=10.0.19041
OutputDir={#OutputDir}
OutputBaseFilename=GoShell-{#AppVersion}-Windows-{#Arch}-Setup
SetupIconFile=..\GoShell\Assets\goshell.ico
UninstallDisplayIcon={app}\GoShell.exe
UninstallDisplayName=GoShell
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
CloseApplications=force
RestartApplications=no
VersionInfoVersion={#AppVersion}
VersionInfoProductName=GoShell

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[InstallDelete]
; Bersihkan versi lama supaya tidak ada DLL sisa
Type: filesandordirs; Name: "{app}\*"

[Files]
Source: "{#SourceDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\GoShell"; Filename: "{app}\GoShell.exe"; WorkingDir: "{app}"
Name: "{autodesktop}\GoShell"; Filename: "{app}\GoShell.exe"; WorkingDir: "{app}"; Tasks: desktopicon

[Registry]
#if OAuthScheme != ""
; Supaya browser bisa kembali ke app setelah login Google
Root: HKCU; Subkey: "Software\Classes\{#OAuthScheme}"; ValueType: string; ValueName: ""; ValueData: "URL:GoShell"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\{#OAuthScheme}"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\{#OAuthScheme}\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\GoShell.exe"" ""%1"""
#endif

[Run]
Filename: "{app}\GoShell.exe"; Description: "{cm:LaunchProgram,GoShell}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; Hanya file sementara; vault & pengaturan di %APPDATA%\GoShell tetap aman
Type: filesandordirs; Name: "{localappdata}\GoShell\session-keys"

; Installer GoShell untuk Windows (Inno Setup 6.7+, tampilan bertema GoShell).
; Build:
;   iscc /DAppVersion=0.1.0 /DArch=x64 /DSourceDir=..\publish\win-x64 /DOutputDir=..\dist GoShell.iss
; Hasil: GoShell-<versi>-Windows-<arch>-Setup.exe
; Dipasang per user (tanpa admin) di %LOCALAPPDATA%\Programs\GoShell.

#ifndef AppVersion
  #define AppVersion "0.7.2"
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
; Tampilan bertema GoShell: gelap (GoShell Night), logo # neon ungu-magenta-oranye.
; Gambar dibuat oleh make_images.py (folder images\). Butuh Inno Setup 6.7+.
WizardStyle=modern dark includetitlebar hidebevels
WizardBackColor=#0B0E13
WizardBackImageFile=images\wizard-back.png
WizardImageFile=images\wizard-side.png
WizardImageStretch=yes
WizardSmallImageFile=images\wizard-small-147.png,images\wizard-small-294.png
WizardSmallImageBackColor=none
DisableWelcomePage=no
DisableReadyPage=no
CloseApplications=force
RestartApplications=no
VersionInfoVersion={#AppVersion}
VersionInfoProductName=GoShell

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"

[Messages]
; Teks wizard dalam Bahasa Indonesia (menimpa bawaan bahasa Inggris)
SetupAppTitle=Instal GoShell
SetupWindowTitle=Instal %1
UninstallAppTitle=Hapus GoShell
UninstallAppFullTitle=Hapus %1
SetupAlreadyRunning=Installer GoShell sedang berjalan.
OnlyOnTheseArchitectures=Installer ini khusus Windows {#Arch} dan tidak cocok dengan prosesor komputer ini.%n%nArsitektur yang didukung installer ini:%n%1%n%nUnduh installer GoShell yang sesuai: x64 untuk PC Intel/AMD, ARM64 untuk PC ARM (mis. Snapdragon).
ExitSetupTitle=Batalkan instalasi
ExitSetupMessage=Instalasi belum selesai. Bila dibatalkan sekarang, GoShell tidak akan terpasang.%n%nAnda bisa menjalankan installer ini lagi kapan saja.%n%nBatalkan instalasi?
ButtonBack=< &Kembali
ButtonNext=&Lanjut >
ButtonInstall=&Pasang
ButtonOK=OK
ButtonCancel=Batal
ButtonYes=&Ya
ButtonNo=&Tidak
ButtonFinish=&Selesai
WelcomeLabel1=Selamat datang di GoShell
ClickNext=Klik Lanjut untuk meneruskan, atau Batal untuk keluar.
WelcomeLabel2=Installer ini akan memasang [name/ver] di komputer Anda.%n%nGoShell adalah SSH client dengan SFTP, database, API client, dan Team. Host, SSH key, dan password tersimpan terenkripsi di vault milik Anda sendiri.%n%nDipasang hanya untuk akun Windows ini, tanpa hak administrator. Vault dan pengaturan dari versi sebelumnya tetap aman.
WizardSelectTasks=Opsi tambahan
SelectTasksDesc=Pilih pintasan yang ingin dibuat.
SelectTasksLabel2=Centang opsi yang diinginkan, lalu klik Lanjut.
WizardReady=Siap dipasang
ReadyLabel1=GoShell siap dipasang di komputer Anda.
ReadyLabel2a=Klik Pasang untuk mulai, atau Kembali untuk mengubah pilihan.
ReadyLabel2b=Klik Pasang untuk mulai.
ReadyMemoDir=Lokasi instalasi:
ReadyMemoTasks=Opsi tambahan:
WizardPreparing=Menyiapkan instalasi
PreparingDesc=Menyiapkan pemasangan [name].
ApplicationsFound=GoShell yang sedang berjalan perlu ditutup agar bisa diperbarui. Disarankan biarkan installer menutupnya otomatis (sesi terminal yang terbuka akan terputus).
ApplicationsFound2=GoShell yang sedang berjalan perlu ditutup agar bisa diperbarui. Disarankan biarkan installer menutupnya otomatis (sesi terminal yang terbuka akan terputus).
CloseApplications=&Tutup GoShell secara otomatis
DontCloseApplications=&Jangan tutup
WizardInstalling=Memasang GoShell
InstallingLabel=Mohon tunggu, [name] sedang dipasang…
StatusClosingApplications=Menutup GoShell…
StatusExtractFiles=Menyalin berkas…
StatusCreateIcons=Membuat pintasan…
StatusSavingUninstall=Menyimpan informasi uninstall…
StatusRunProgram=Menyelesaikan instalasi…
StatusRestartingApplications=Memulai ulang aplikasi…
StatusRollback=Membatalkan perubahan…
FinishedHeadingLabel=GoShell siap dipakai
FinishedLabelNoIcons=[name] sudah terpasang di komputer Anda.
FinishedLabel=[name] sudah terpasang. Buka lewat menu Start atau pintasan yang dibuat.
ClickFinish=Klik Selesai untuk menutup installer.
ConfirmUninstall=Hapus %1 dari komputer ini?%n%nVault terenkripsi dan pengaturan di %%APPDATA%%\GoShell tidak ikut dihapus.
UninstallStatusLabel=Mohon tunggu, %1 sedang dihapus…
UninstalledAll=%1 sudah dihapus dari komputer Anda.
UninstalledMost=%1 sudah dihapus.%n%nBeberapa berkas tidak bisa dihapus dan dapat dihapus manual.

[CustomMessages]
AdditionalIcons=Pintasan:
CreateDesktopIcon=Buat pintasan di &desktop
LaunchProgram=Buka %1 sekarang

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


[Run]
Filename: "{app}\GoShell.exe"; Description: "{cm:LaunchProgram,GoShell}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; Hanya file sementara; vault & pengaturan di %APPDATA%\GoShell tetap aman
Type: filesandordirs; Name: "{localappdata}\GoShell\session-keys"

[Code]
// Ringkasan di halaman "Siap dipasang": lokasi program, lokasi data (tidak diubah), dan opsi yang dipilih
function UpdateReadyMemo(Space, NewLine, MemoUserInfoInfo, MemoDirInfo, MemoTypeInfo, MemoComponentsInfo, MemoGroupInfo, MemoTasksInfo: String): String;
begin
  Result := 'Versi:' + NewLine + Space + 'GoShell {#AppVersion} (' + '{#Arch}' + ')' + NewLine + NewLine +
            'Lokasi program:' + NewLine + Space + ExpandConstant('{app}') + NewLine + NewLine +
            'Vault & pengaturan (tidak diubah):' + NewLine + Space + ExpandConstant('{userappdata}\GoShell') + NewLine + NewLine;
  if MemoTasksInfo <> '' then
    Result := Result + MemoTasksInfo
  else
    Result := Result + 'Opsi tambahan:' + NewLine + Space + 'Tanpa pintasan desktop (menu Start tetap dibuat)';
end;

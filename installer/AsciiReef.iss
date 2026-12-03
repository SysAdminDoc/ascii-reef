; ASCII Reef installer.
; build.ps1 compiles this after the release build:
;   ISCC /DAppVersion=1.0.0 /O..\dist installer\AsciiReef.iss
; It expects dist\AsciiReef.scr (x64) and dist\AsciiReef-arm64.scr.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif

[Setup]
AppId={{6C5B1E0A-8F7D-4E5B-9B2C-4F1D7A3E9A21}
AppName=ASCII Reef
AppVersion={#AppVersion}
AppVerName=ASCII Reef {#AppVersion}
AppPublisher=SysAdminDoc
AppCopyright=Copyright (c) 2026 SysAdminDoc and a0s. MIT License.
AppPublisherURL=https://github.com/SysAdminDoc/ascii-reef
AppSupportURL=https://github.com/SysAdminDoc/ascii-reef/issues
AppUpdatesURL=https://github.com/SysAdminDoc/ascii-reef/releases
VersionInfoVersion={#AppVersion}
VersionInfoProductName=ASCII Reef
VersionInfoDescription=ASCII Reef screen saver setup
; Windows looks for screen savers in System32, so this needs admin rights.
PrivilegesRequired=admin
; x64 PCs, and ARM64 PCs, which get their own native build
ArchitecturesAllowed=x64compatible or arm64
ArchitecturesInstallIn64BitMode=x64compatible or arm64
MinVersion=10.0
; There's nothing to choose: one file goes into System32.
CreateAppDir=no
; without an app folder the uninstaller would land in C:\Windows
UninstallFilesDir={autopf}\ASCII Reef
DisableProgramGroupPage=yes
DisableReadyPage=yes
DisableWelcomePage=yes
WizardStyle=modern dark
SetupIconFile=..\res\AsciiReef.ico
UninstallDisplayIcon={sys}\AsciiReef.scr
UninstallDisplayName=ASCII Reef screen saver
OutputBaseFilename=AsciiReef-Setup-{#AppVersion}
Compression=lzma2/max
SolidCompression=yes
LicenseFile=..\LICENSE
; The settings and the log live under the user's own profile.
UsedUserAreasWarning=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Files]
Source: "..\dist\AsciiReef.scr"; DestDir: "{sys}"; Flags: ignoreversion restartreplace uninsrestartdelete; Check: not IsArm64
Source: "..\dist\AsciiReef-arm64.scr"; DestDir: "{sys}"; DestName: "AsciiReef.scr"; Flags: ignoreversion restartreplace uninsrestartdelete; Check: IsArm64

[Registry]
; removes the settings on uninstall; never creates the key
Root: HKCU; Subkey: "Software\AsciiReef"; Flags: uninsdeletekey dontcreatekey

[UninstallDelete]
Type: filesandordirs; Name: "{localappdata}\AsciiReef"

[Run]
; The same thing as right-clicking a .scr and choosing Install: Screen Saver
; Settings opens with ASCII Reef picked. Run as the signed-in user, so the
; choice lands in their profile.
Filename: "{sys}\rundll32.exe"; Parameters: "desk.cpl,InstallScreenSaver {sys}\AsciiReef.scr"; Description: "Open Screen Saver Settings with ASCII Reef selected"; Flags: postinstall nowait skipifsilent runasoriginaluser

[Code]
// Uninstalling: where the installed copy is someone's screen saver, turn the
// screen saver setting off instead of leaving it pointing at a missing file.
// Only the copy in System32 counts; an AsciiReef.scr in another folder stays
// someone's choice. Screen Saver Settings saves the 8.3 short path
// (...\ASCIIR~1.SCR), so compare short paths as well. usUninstall comes
// before any file is removed, so the installed file's short name still
// resolves (64-bit install mode turns off WOW64 redirection for GetShortName).
function IsInstalledCopy(Path: String): Boolean;
var
  Installed: String;
begin
  Installed := ExpandConstant('{sys}\AsciiReef.scr');
  Result := (CompareText(Path, Installed) = 0) or
    (CompareText(GetShortName(Path), GetShortName(Installed)) = 0);
end;

procedure ClearScreenSaver(RootKey: Integer; Desktop: String);
var
  Current: String;
begin
  if RegQueryStringValue(RootKey, Desktop, 'SCRNSAVE.EXE', Current) then
    if IsInstalledCopy(Current) then
      RegDeleteValue(RootKey, Desktop, 'SCRNSAVE.EXE');
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Users: TArrayOfString;
  I: Integer;
begin
  if CurUninstallStep = usUninstall then
  begin
    ClearScreenSaver(HKCU, 'Control Panel\Desktop');
    // HKCU belongs to whoever approved the elevation, which can be another
    // admin account, so also look in every signed-in user's settings
    if RegGetSubkeyNames(HKU, '', Users) then
      for I := 0 to GetArrayLength(Users) - 1 do
        if Pos('_Classes', Users[I]) = 0 then
          ClearScreenSaver(HKU, Users[I] + '\Control Panel\Desktop');
  end;
end;

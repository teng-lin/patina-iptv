; Release-only, per-user installer. The stable AppId makes upgrades replace the app.
#ifndef AppVersion
  #error AppVersion is required
#endif
#ifndef StageDir
  #error StageDir is required
#endif
#ifndef OutputDir
  #error OutputDir is required
#endif
; Every running Patina.exe holds this mutex (INSTALL_MUTEX in
; crates/iptv-runtime/src/native/app_updates/windows.rs).
#define PatinaMutex "Local\com.hantekllc.iptvrs.running"
[Setup]
AppId=com.hantekllc.iptvrs
AppName=Patina
AppVersion={#AppVersion}
AppPublisher=Patina maintainers
AppPublisherURL=https://github.com/teng-lin/patina-iptv
DefaultDirName={localappdata}\Programs\Patina
DefaultGroupName=Patina
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir={#OutputDir}
OutputBaseFilename=Patina-{#AppVersion}-windows-x86_64-setup
SetupIconFile={#StageDir}\icon.ico
UninstallDisplayIcon={app}\Patina.exe
LicenseFile={#StageDir}\LICENSE
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
RestartApplications=no
[Files]
Source: "{#StageDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs
[Icons]
Name: "{autoprograms}\Patina"; Filename: "{app}\Patina.exe"; AppUserModelID: "com.hantekllc.iptvrs"
[Run]
Filename: "{app}\Patina.exe"; Description: "Launch Patina"; Flags: nowait postinstall skipifsilent
; No UninstallDelete entries: playlists, settings and credentials are user data.
[Code]
// Patina starts its in-app update with /PatinaUpdate=1 and then closes.
// Wait quietly for every Patina process to exit before installing; if one
// is still open after 45 seconds, ask, as AppMutex would.
function InitializeSetup(): Boolean;
var
  Waited: Integer;
begin
  Result := True;
  if ExpandConstant('{param:PatinaUpdate|0}') <> '1' then
    Exit;
  Waited := 0;
  while CheckForMutexes('{#PatinaMutex}') and (Waited < 45000) do
  begin
    Sleep(250);
    Waited := Waited + 250;
  end;
  while CheckForMutexes('{#PatinaMutex}') do
    if SuppressibleMsgBox(FmtMessage(SetupMessage(msgSetupAppRunningError), ['Patina']),
        mbError, MB_OKCANCEL, IDCANCEL) <> IDOK then
    begin
      Result := False;
      Exit;
    end;
end;

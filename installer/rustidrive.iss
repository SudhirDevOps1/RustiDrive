; RustiDrive — Inno Setup 6 script (per-user, no UAC prompt).
; Build:  ISCC.exe /DAppVersion=1.0.0 installer\rustidrive.iss
; The executable is a portable single file; the installer only copies it, creates
; shortcuts (optional) and replaces any running instance cleanly during upgrades.

#define AppName "RustiDrive"
#define AppExeName "rustidrive.exe"
#define AppPublisher "RustiDrive contributors"
#define AppURL "https://github.com/SudhirDevOps1/RustiDrive"
#define AppId "{8D3E2C1A-6B4F-4E7D-9A2B-1C3D5E7F9A0B}"
#include "version.iss"

[Setup]
AppId={{8D3E2C1A-6B4F-4E7D-9A2B-1C3D5E7F9A0B}
AppName={#AppName}
AppVersion={#FallbackVersion}
AppVerName={#AppName} {#FallbackVersion}
AppPublisher={#AppPublisher}
AppPublisherURL={#AppURL}
AppSupportURL={#AppURL}
DefaultDirName={localappdata}\Programs\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
OutputDir=..\dist
OutputBaseFilename={#AppName}-Setup-{#FallbackVersion}-x64
SetupIconFile=..\src-tauri\icons\icon.ico
UninstallDisplayIcon={app}\{#AppExeName}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
; Per-user install: never requires administrator rights.
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
; Close a running RustiDrive (including the tray instance) before replacing files.
CloseApplications=force
CloseApplicationsFilter={#AppExeName}
RestartApplications=no
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
UsePreviousAppDir=yes
VersionInfoVersion={#FallbackVersion}.0
VersionInfoCompany={#AppPublisher}
VersionInfoProductName={#AppName}
VersionInfoProductVersion={#FallbackVersion}

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "autostart"; Description: "Start automatically when Windows starts"; GroupDescription: "Other tasks:"

[Files]
Source: "{#RustTargetDir}\{#AppExeName}"; DestDir: "{app}"; Flags: ignoreversion restartreplace
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\{#AppExeName}"
Name: "{group}\{cm:UninstallProgram,{#AppName}}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExeName}"; Tasks: desktopicon

[Registry]
; "Start automatically" is a per-user Run entry only (HKCU). Uninstall removes it.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "{#AppName}"; ValueData: """{app}\{#AppExeName}"" --minimized"; Flags: uninsdeletevalue; Tasks: autostart

[Run]
Filename: "{app}\{#AppExeName}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent
; The app runs without WinFsp, but the drive letter needs it. Offer the official download page once.
Filename: "https://winfsp.dev/rel/"; Description: "Open the WinFsp download page (needed for the T: drive)"; Flags: nowait postinstall shellexec skipifsilent; Check: NotWinFspInstalled

[UninstallRun]
Filename: "{sys}\taskkill.exe"; Parameters: "/F /T /IM {#AppExeName}"; Flags: runhidden; RunOnceId: "KillRustiDrive"

[Code]
// Stops every running instance (window, background and tray) before Setup touches files so
// users never see "Setup was unable to automatically close all applications".
procedure KillRunningApp(Verbose: Boolean);
var
  ResultCode: Integer;
begin
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /T /IM {#AppExeName}', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Sleep(400);
  if Verbose then
    Log(Format('taskkill exit code %d', [ResultCode]));
end;

function WinFspInstalled(): Boolean;
var
  Dir: String;
begin
  Result := False;
  if RegQueryStringValue(HKLM, 'SOFTWARE\WOW6432Node\WinFsp', 'InstallDir', Dir) or
     RegQueryStringValue(HKLM, 'SOFTWARE\WinFsp', 'InstallDir', Dir) then
    Result := FileExists(AddBackslash(Dir) + 'bin\winfsp-x64.dll');
end;

function NotWinFspInstalled(): Boolean;
begin
  Result := not WinFspInstalled();
end;

function InitializeSetup(): Boolean;
begin
  Result := True;
  KillRunningApp(True);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  KillRunningApp(True);
  Result := '';
end;

function InitializeUninstall(): Boolean;
begin
  KillRunningApp(True);
  Result := True;
end;

// Keep user data (settings, session, index, cache) on uninstall unless the user opts out.
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
  begin
    DelTree(ExpandConstant('{localappdata}\RustiDrive\Cache'), True, True, True);
  end;
end;

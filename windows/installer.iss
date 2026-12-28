; The installer, for this user only and without an administrator. build.ps1 makes it, with Inno Setup 6:
;   ISCC /DApp=FOLDER /DOutput=FOLDER [/DTest] [/DSign "/Sad150=COMMAND" | /DUninstaller=FOLDER] windows\installer.iss
; App has ad150.exe and what goes with it. Name, version and publisher are the ones in that program.
; With Test it installs beside the real one, under another name. With Sign, COMMAND signs the installer
; and the uninstaller. With Uninstaller, someone else signs: the uninstaller is taken from FOLDER, or
; written there unsigned if it is not there yet, which stops the build.

#define Exe AddBackslash(App) + "ad150.exe"
#define Version GetStringFileInfo(Exe, "ProductVersion")
#ifdef Test
  #define Name "ad150 test"
  #define Id "ad150-test"
#else
  ; Never to be changed: Windows and the next installer know ad150 by it.
  #define Name GetStringFileInfo(Exe, "ProductName")
  #define Id "{{A0F2C1D4-6B0E-4E57-9C3B-AD1500C0F1E7}"
#endif

[Setup]
AppId={#Id}
AppName={#Name}
AppVersion={#Version}
AppVerName={#Name} {#Version}
AppPublisher={#GetStringFileInfo(Exe, "CompanyName")}
AppPublisherURL=https://ad150.app
AppCopyright={#GetStringFileInfo(Exe, "LegalCopyright")}
VersionInfoVersion={#GetVersionNumbersString(Exe)}
VersionInfoProductTextVersion={#Version}
UninstallDisplayName={#Name}
UninstallDisplayIcon={app}\ad150.exe
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.19045
DefaultDirName={autopf}\{#Name}
DisableDirPage=yes
DisableProgramGroupPage=yes
SetupMutex={#Name} setup
; The code below ends the running copy. Windows' own way of doing that would leave the one that watches it.
CloseApplications=no
SetupIconFile=icon\ad150.ico
WizardStyle=modern
SolidCompression=yes
OutputDir={#Output}
OutputBaseFilename={#StringChange(Name, " ", "-")}-setup-{#Version}-x64
#ifdef Sign
SignTool=ad150
SignedUninstaller=yes
#endif
#ifdef Uninstaller
SignedUninstaller=yes
SignedUninstallerDir={#Uninstaller}
#endif
; What it sends and what it changes on the PC, to read before anything is installed.
InfoBeforeFile=PRIVACY.txt

[Files]
Source: "{#App}\*"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
; Not in its own folder, which could then not be deleted while a browser that it opened is running.
Name: "{autoprograms}\{#Name}"; Filename: "{app}\ad150.exe"; WorkingDir: "{win}"

[Run]
Filename: "{app}\ad150.exe"; Parameters: "--background"; WorkingDir: "{win}"; Flags: nowait; Check: WasRunning
Filename: "{app}\ad150.exe"; Description: "{cm:LaunchProgram,{#Name}}"; WorkingDir: "{win}"; Flags: nowait postinstall skipifsilent; Check: not WasRunning

[Messages]
ConfirmUninstall=Remove %1 from this PC?%n%nAds will come back. Your counts, choices and filter lists are deleted too.%n%nIf Windows asks whether to delete a certificate called “ad150 local root”, choose Yes.

[Code]
const
  // What ad150.exe ends with (windows/src/setup.rs).
  Done = 0;
  StillTrusted = 2;
  Ended = 10;

var
  EndedCopy, IsInstalled: Boolean;

function WasRunning: Boolean;
begin
  Result := EndedCopy;
end;

// With the new program, as an older one may be running from anywhere and not know how.
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
begin
  ExtractTemporaryFile('ad150.exe');
  if not Exec(ExpandConstant('{tmp}\ad150.exe'), '--end "' + ExpandConstant('{app}\ad150.exe') + '"', '', SW_HIDE, ewWaitUntilTerminated, Code) then
    Result := 'ad150 could not be started on this PC. Windows said: ' + SysErrorMessage(Code)
  else if Code = Ended then
    EndedCopy := True
  else if Code <> Done then
    Result := 'ad150 is running and could not be closed. Quit it from its icon by the clock, and try again.';
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
    IsInstalled := True;
end;

// If it was closed for nothing, the user has it back.
procedure DeinitializeSetup;
var
  Code: Integer;
begin
  if EndedCopy and not IsInstalled then
    Exec(ExpandConstant('{app}\ad150.exe'), '--background', ExpandConstant('{win}'), SW_SHOWNORMAL, ewNoWait, Code);
end;

// Whether the uninstall was asked to show nothing at all. With /SILENT alone there is still a
// progress window, so somebody is there to answer Windows.
function NobodyThere: Boolean;
var
  I: Integer;
  Switch: String;
begin
  Result := False;
  for I := 1 to ParamCount do begin
    Switch := Uppercase(ParamStr(I));
    if (Switch = '/VERYSILENT') or (Switch = '/SUPPRESSMSGBOXES') then
      Result := True;
  end;
end;

// Takes back what ad150 did to this PC, while it is still there to do so.
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Code: Integer;
  Arguments: String;
begin
  if CurUninstallStep <> usUninstall then
    Exit;
  Arguments := '--remove';
  // Windows would ask about the certificate, and nobody may be there to answer.
  if NobodyThere then
    Arguments := Arguments + ' --silent';
  repeat
    if not Exec(ExpandConstant('{app}\ad150.exe'), Arguments, ExpandConstant('{win}'), SW_SHOWNORMAL, ewWaitUntilTerminated, Code) then
      Code := -1;
    Log(Format('ad150.exe %s ended with %d', [Arguments, Code]));
    if Code = Done then
      Exit;
    if Code = StillTrusted then begin
      if NobodyThere then
        Exit;
      if MsgBox('Windows still trusts the certificate “ad150 local root”.' + #13#10#13#10 + 'Its key is deleted, so nobody can use it, but it is better gone. Should Windows ask you again?' + #13#10#13#10 + 'To delete it later, open certmgr.msc and look under Trusted Root Certification Authorities.', mbConfirmation, MB_YESNO) = IDNO then
        Exit;
    end else begin
      if NobodyThere then
        Abort;
      case MsgBox('ad150 could not undo everything it did to this PC. If Windows’ proxy setting is still ad150’s, you can change it under Settings > Network & internet > Proxy.' + #13#10#13#10 + 'Try again? No uninstalls it all the same.', mbError, MB_YESNOCANCEL) of
        IDNO: Exit;
        IDCANCEL: Abort;
      end;
    end;
  until False;
end;

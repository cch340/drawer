; Drawer-Setup-<version>.exe, made with Inno Setup by scripts/release.ps1.
;
; Installs Drawer for the person who runs it, in %LOCALAPPDATA%\Programs\Drawer, without asking for an
; administrator: a Start menu entry and an uninstaller, nothing else. Drawer updates itself from there
; (drawer/src/updates.rs), and Settings > General > Permissions > Turn On... moves it to Program Files
; (drawer/src/install.rs), which removes this copy with /HANDOVER.
;
; On a PC where Drawer is in Program Files already, Setup updates that copy instead, the way Turn On...
; made it. Windows asks for an administrator then. There's only ever one copy.
;
; ISCC /DVersion=1.2.0 /DExe=path\Drawer.exe /DOut=folder drawer.iss
; With /DSandbox it's the one scripts/check-installer.ps1 tries out, in a folder of its own.

#ifndef Version
  #error Version, Exe and Out are needed: use scripts/release.ps1
#endif

; The id is in drawer/src/install.rs too. Never change it: it's how Windows knows an older Drawer.
#ifdef Sandbox
  #define Id "DrawerSandbox"
  #define Folder "{%DRAWER_SANDBOX}\Local\Programs\Drawer"
  #define Everyones "{%DRAWER_SANDBOX}\ProgramFiles\Drawer\Drawer.exe"
  #define StartMenu "{%DRAWER_SANDBOX}"
  #define AsAdministrator ""
#else
  #define Id "{{6B1F4C0A-2D7E-4B59-9C35-8E0D5A7F31C2}"
  #define Folder "{localappdata}\Programs\Drawer"
  #define Everyones "{commonpf64}\Drawer\Drawer.exe"
  #define StartMenu "{userprograms}"
  #define AsAdministrator "runas"
#endif

[Setup]
AppId={#Id}
AppName=Drawer
AppVersion={#Version}
AppVerName=Drawer {#Version}
AppPublisher=Drawer
AppPublisherURL=https://github.com/cch340/drawer
VersionInfoVersion={#Version}
DefaultDirName={#Folder}
DisableDirPage=yes
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.19041
Uninstallable=ForMe
CreateUninstallRegKey=ForMe
UninstallDisplayName=Drawer
UninstallDisplayIcon={app}\Drawer.exe
; Drawer is asked to quit below, so that a recording is saved first.
CloseApplications=no
RestartApplications=no
SetupIconFile=..\drawer\assets\drawer.ico
WizardStyle=modern dynamic
#ifdef Sandbox
Compression=zip/1
#else
Compression=lzma2/max
SolidCompression=yes
#endif
OutputDir={#Out}
OutputBaseFilename=Drawer-Setup-{#Version}

[Files]
Source: "{#Exe}"; DestDir: "{app}"; DestName: "Drawer.exe"; Flags: ignoreversion; Check: ForMe
; Runs before anything is installed, to quit Drawer.
Source: "{#Exe}"; DestName: "Drawer.exe"; Flags: dontcopy

[Icons]
Name: "{#StartMenu}\Drawer"; Filename: "{app}\Drawer.exe"; Comment: "Cropmark, Clipmark, Typemark and Screenmark"; Check: ForMe

[Run]
Filename: "{code:InstalledExe}"; Description: "Open Drawer (it's in the tray, by the clock)"; Flags: postinstall nowait shellexec skipifsilent

[UninstallDelete]
; What an update set aside.
Type: files; Name: "{app}\Drawer.old-*.exe"
Type: files; Name: "{app}\Drawer.new.exe"

[Code]
{ Whether Drawer goes in this person's folder: not when it's in Program Files. }
function ForMe: Boolean;
begin
  Result := not FileExists(ExpandConstant('{#Everyones}'));
end;

function InstalledExe(Param: String): String;
begin
  if ForMe then
    Result := ExpandConstant('{app}\Drawer.exe')
  else
    Result := ExpandConstant('{#Everyones}');
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  New: String;
  Code: Integer;
begin
  Result := '';
  ExtractTemporaryFile('Drawer.exe');
  New := ExpandConstant('{tmp}\Drawer.exe');
  if not ForMe then
  begin
    if not ShellExec('{#AsAdministrator}', New, '--set-up-access', '', SW_SHOWNORMAL, ewWaitUntilTerminated, Code) then
    begin
      Result := 'Drawer is in Program Files, so updating it needs an administrator''s approval. Nothing was changed.';
      Exit;
    end;
    if Code <> 0 then
    begin
      Result := 'The copy of Drawer in Program Files couldn''t be updated.';
      Exit;
    end;
  end;
  { Waits for a recording that's still running to be saved. }
  if not Exec(New, '--quit', '', SW_HIDE, ewWaitUntilTerminated, Code) or (Code <> 0) then
    Result := 'Drawer is still running. Quit it (right-click its icon by the clock, then Quit Drawer), then try again.';
end;

{ Drawer in Program Files is taking over: only this copy goes. }
function IsHandover: Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do
    if CompareText(ParamStr(I), '/HANDOVER') = 0 then
      Result := True;
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Drawer, Args: String;
  Code: Integer;
begin
  if (Step <> usUninstall) or IsHandover then
    Exit;
  Drawer := ExpandConstant('{app}\Drawer.exe');
  if not FileExists(Drawer) then
    Exit;
  if Exec(Drawer, '--quit', '', SW_HIDE, ewWaitUntilTerminated, Code) and (Code <> 0) then
  begin
    if not UninstallSilent then
      MsgBox('Drawer is still running. Quit it (right-click its icon by the clock, then Quit Drawer), then try again.', mbError, MB_OK);
    Abort;
  end;
  Args := '--forget';
  if not UninstallSilent then
    if MsgBox('Also delete your settings, snippets and clipboard history?' + #13#10#13#10 +
        'Choose No to keep them, in case you install Drawer again. Your screenshots and recordings stay either way.',
        mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
      Args := Args + ' --data';
  Exec(Drawer, Args, '', SW_HIDE, ewWaitUntilTerminated, Code);
end;

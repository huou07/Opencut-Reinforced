; The Windows installer, built with Inno Setup 6.
;
; It installs per user into %LOCALAPPDATA%\Programs so a silent update needs no
; elevation: the app can replace itself without an administrator prompt, which is
; what makes the in-app updater work on Windows the way it does on macOS.
;
; iscc /DAppVersion=0.1.9 /DSourceDir=<staged bundle> /DOutputDir=<dir> \
;      /DOutputBaseFilename=Opencut-Reinforced-0.1.9-windows-x64-setup scripts/windows_installer.iss

#define AppName "Opencut Reinforced"
#define AppExe "or_app.exe"

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef SourceDir
  #define SourceDir "."
#endif
#ifndef OutputDir
  #define OutputDir "."
#endif
#ifndef OutputBaseFilename
  #define OutputBaseFilename "Opencut-Reinforced-windows-x64-setup"
#endif

[Setup]
AppId={{6E2B7C0C-2F6B-4E2E-9A2D-2F1E7B7C1234}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=huou07
AppPublisherURL=https://github.com/huou07/Opencut-Reinforced
AppSupportURL=https://github.com/huou07/Opencut-Reinforced/issues
DefaultDirName={localappdata}\Programs\Opencut Reinforced
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
OutputDir={#OutputDir}
OutputBaseFilename={#OutputBaseFilename}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=yes
RestartApplications=no
UninstallDisplayIcon={app}\{#AppExe}
MinVersion=10.0

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Shortcuts:"; Flags: unchecked

[Files]
Source: "{#SourceDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExe}"; Description: "Launch {#AppName}"; Flags: nowait postinstall skipifsilent

[Code]
// The app keeps the bundled FFmpeg DLLs mapped for its whole lifetime, so an
// upgrade over a running copy cannot replace them: Setup retries, then reports
// "DeleteFile failed; code 5" and, with /VERYSILENT, aborts the install with
// exit code 5 and no message at all. Closing the app first makes the upgrade
// behave like the macOS one. Setup cannot prompt in silent mode, so it is done
// here rather than left to CloseApplications.
procedure KillAppProcesses();
var
  Locator, Service, Processes, Process: Variant;
  Index: Integer;
  AppDir, ExecPath, Leaf: String;
  Command: String;
  ResultCode: Integer;
  LowerExec: String;
begin
  // Only processes whose executable lives INSIDE {app} are stopped. A global
  // `taskkill /IM ffmpeg.exe` or `/IM or.exe` would also kill the process of a
  // different installation or an unrelated program that happens to share the
  // name (a CLI user's own `ffmpeg`). The WMI query reads the actual image path
  // and skips everything outside this install folder and the uninstaller
  // itself (which also runs from {app}).
  AppDir := LowerCase(ExpandConstant('{app}'));
  if (Length(AppDir) > 0) and (AppDir[Length(AppDir)] <> '\') then
    AppDir := AppDir + '\';
  try
    Locator := CreateOleObject('WbemScripting.SWbemLocator');
    Service := Locator.ConnectServer('.', 'root\CIMV2');
    Processes := Service.ExecQuery('SELECT ProcessId, ExecutablePath FROM Win32_Process WHERE ExecutablePath IS NOT NULL');
    for Index := 0 to Processes.Count - 1 do
    begin
      Process := Processes.ItemIndex(Index);
      ExecPath := String(Process.ExecutablePath);
      LowerExec := LowerCase(ExecPath);
      if Pos(AppDir, LowerExec) = 1 then
      begin
        Leaf := Copy(LowerExec, Length(AppDir) + 1, MaxInt);
        if Copy(Leaf, 1, 5) <> 'unins' then
        begin
          Command := Format('/F /PID %d', [Integer(Process.ProcessId)]);
          Log('or: stopping ' + ExecPath + ' (' + Command + ')');
          Exec('taskkill.exe', Command, '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
        end;
      end;
    end;
  except
    Log('or: WMI enumeration failed: ' + GetExceptionMessage);
  end;
end;

procedure StopRunningApp();
var
  ResultCode: Integer;
  AppPath: String;
  Attempt: Integer;
begin
  Log('or: stopping a running copy under {app} before touching files');
  KillAppProcesses();
  // Ending a process is not the same as releasing its image sections: Windows
  // keeps every loaded DLL mapped for a moment after the process object is
  // gone, so a wait for the process alone still let the uninstaller run into
  // "file may be in use (5)" and defer the whole directory to a reboot. The
  // rename below only succeeds once the image is really released.
  AppPath := ExpandConstant('{app}\{#AppExe}');
  for Attempt := 1 to 25 do
  begin
    Sleep(200);
    if not FileExists(AppPath) then
      Break;
    Log(Format('or: image still held after attempt %d', [Attempt]));
    if RenameFile(AppPath, AppPath + '.old') then
    begin
      DeleteFile(AppPath + '.old');
      Break;
    end;
  end;
  Sleep(200);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  StopRunningApp();
  Result := '';
end;

// The uninstaller never runs PrepareToInstall, so an uninstall over a running
// copy failed with exit code 1 and left the files in place.
function InitializeUninstall(): Boolean;
begin
  Log('or: InitializeUninstall');
  StopRunningApp();
  Result := True;
end;

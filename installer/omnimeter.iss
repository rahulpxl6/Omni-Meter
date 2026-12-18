; OmniMeter Installer (Inno Setup 6.7+)
; Keep AppId stable so new packages seamlessly upgrade existing installations.

#ifndef AppVersion
  #define AppVersion "2.8.0"
#endif

#ifndef BinaryDir
  #define BinaryDir "..\target\release"
#endif

[Setup]
AppId={{B9F31A7E-8C24-4B5D-9E11-4A7C2D5F08A3}
AppName=OmniMeter
AppVersion={#AppVersion}
AppVerName=OmniMeter {#AppVersion}
AppPublisher=Rahul Patel
AppPublisherURL=https://omni-meter.vercel.app
AppSupportURL=https://omni-meter.vercel.app/docs
AppUpdatesURL=https://omni-meter.vercel.app/changelog
DefaultDirName={localappdata}\Programs\OmniMeter
DisableDirPage=auto
DisableProgramGroupPage=yes
DisableReadyPage=no
AllowNoIcons=yes
UsePreviousAppDir=yes
SetupIconFile=..\assets\app.ico
WizardStyle=modern dynamic windows11 hidebevels
WizardImageFile=wizard-sidebar.png
WizardSmallImageFile=..\assets\logo.png
WizardImageStretch=yes
PrivilegesRequired=lowest
OutputDir=Output
OutputBaseFilename=OmniMeter-Setup-{#AppVersion}
UninstallDisplayIcon={app}\omnimeter-studio.exe
UninstallDisplayName=OmniMeter
VersionInfoVersion={#AppVersion}.0
VersionInfoCompany=Rahul Patel
VersionInfoProductName=OmniMeter
VersionInfoDescription=OmniMeter Setup
VersionInfoCopyright=MIT License
Compression=lzma2/max
SolidCompression=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
CloseApplications=force
CloseApplicationsFilter=omnimeter.exe,omnimeter-studio.exe
RestartApplications=no
#ifdef SignToolName
  SignTool={#SignToolName}
  SignedUninstaller=yes
#endif

[Tasks]
Name: "telemetry"; Description: "Install or update the Telemetry Service for per-app internet & frame timing tracking (asks for admin)"
Name: "desktopicon"; Description: "Create a Desktop shortcut for OmniMeter Studio"; Flags: unchecked

[Files]
Source: "{#BinaryDir}\omnimeter.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#BinaryDir}\omnimeter-studio.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#BinaryDir}\omnimeter-service.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\OmniMeter\OmniMeter Studio"; Filename: "{app}\omnimeter-studio.exe"; IconFilename: "{app}\omnimeter-studio.exe"; AppUserModelID: "OmniMeter.Desktop.1"; Comment: "Open OmniMeter telemetry & screen time studio"
Name: "{autoprograms}\OmniMeter\OmniMeter Agent"; Filename: "{app}\omnimeter.exe"; IconFilename: "{app}\omnimeter.exe"; AppUserModelID: "OmniMeter.Desktop.1"; Comment: "Launch OmniMeter desktop pill and tray monitor"
Name: "{autodesktop}\OmniMeter"; Filename: "{app}\omnimeter-studio.exe"; IconFilename: "{app}\omnimeter-studio.exe"; Tasks: desktopicon; Comment: "Open OmniMeter Studio"

[Run]
Filename: "{app}\omnimeter.exe"; Description: "Launch OmniMeter"; Flags: nowait postinstall skipifsilent
Filename: "{app}\omnimeter.exe"; Parameters: "{param:launch|--background}"; Flags: nowait; Check: WizardSilent

[UninstallRun]
Filename: "{commonpf64}\OmniMeter\omnimeter-service.exe"; Parameters: "--uninstall"; Verb: "runas"; Flags: shellexec waituntilterminated runhidden; RunOnceId: "RemoveOmniMeterService"; Check: TelemetryInstalled

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "OmniMeter"; Flags: uninsdeletevalue dontcreatekey
Root: HKCU; Subkey: "Software\Classes\AppUserModelId\OmniMeter.Desktop.1"; Flags: uninsdeletekey dontcreatekey

[Code]
procedure SHChangeNotify(wEventId: Longint; uFlags: Cardinal; dwItem1, dwItem2: Longint);
  external 'SHChangeNotify@shell32.dll stdcall';

function TelemetryInstalled: Boolean;
begin
  Result := RegKeyExists(HKLM, 'SYSTEM\CurrentControlSet\Services\OmniMeterTelemetry');
end;

function UpdateReadyMemo(Space, NewLine, MemoUserInfoInfo, MemoDirInfo, MemoTypeInfo,
  MemoComponentsInfo, MemoGroupInfo, MemoTasksInfo: String): String;
var
  InstalledVersion: String;
begin
  if RegQueryStringValue(HKCU,
    'Software\Microsoft\Windows\CurrentVersion\Uninstall\{B9F31A7E-8C24-4B5D-9E11-4A7C2D5F08A3}_is1',
    'DisplayVersion', InstalledVersion) then
    Result := 'Upgrade OmniMeter ' + InstalledVersion + ' -> {#AppVersion}'
  else
    Result := 'Install OmniMeter {#AppVersion}';
  Result := Result + NewLine + Space + WizardDirValue + NewLine + NewLine +
    'Existing preferences, quotas, and history database are preserved.';
  if MemoTasksInfo <> '' then
    Result := Result + NewLine + NewLine + MemoTasksInfo;
end;

procedure InitializeWizard;
begin
  if TelemetryInstalled then
    WizardSelectTasks('telemetry');
end;

function RunPossiblyElevated(const FileName, Params: String; SilentMode: Boolean; var ResultCode: Integer): Boolean;
begin
  if IsAdmin or SilentMode then
    Result := Exec(FileName, Params, '', SW_HIDE, ewWaitUntilTerminated, ResultCode)
  else
    Result := ShellExec('runas', FileName, Params, '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
end;

function AnyOmniMeterWindowOpen: Boolean;
begin
  Result := (FindWindowByClassName('OmniMeter.Agent') <> 0) or
            (FindWindowByWindowName('OmniMeter') <> 0) or
            (FindWindowByWindowName('OmniMeter Command HUD') <> 0);
end;

procedure StopRunningOmniMeter(StopService, SilentMode: Boolean);
var
  ResultCode, ElapsedMs: Integer;
  Exe: String;
begin
  Exe := ExpandConstant('{app}\omnimeter.exe');
  if FileExists(Exe) then begin
    Exec(Exe, '--quit', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
    ElapsedMs := 0;
    while AnyOmniMeterWindowOpen and (ElapsedMs < 3000) do begin
      Sleep(200);
      ElapsedMs := ElapsedMs + 200;
    end;
  end;
  if StopService and TelemetryInstalled then begin
    RunPossiblyElevated(ExpandConstant('{sys}\sc.exe'), 'stop OmniMeterTelemetry', SilentMode, ResultCode);
    Sleep(350);
  end;
  if AnyOmniMeterWindowOpen then begin
    Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM omnimeter-studio.exe /IM omnimeter.exe', '',
      SW_HIDE, ewWaitUntilTerminated, ResultCode);
    Sleep(250);
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  ServiceResult: Integer;
  LegacyLink: String;
  SvcSource: String;
begin
  if CurStep = ssPostInstall then begin
    LegacyLink := ExpandConstant('{autoprograms}\OmniMeter.lnk');
    if FileExists(LegacyLink) then
      DeleteFile(LegacyLink);

    if WizardIsTaskSelected('telemetry') then begin
      SvcSource := ExpandConstant('{app}\omnimeter-service.exe');
      if (not IsAdmin) and WizardSilent then begin
        // Elevated winget/quiet runs already have IsAdmin=True; unelevated silent runs try UAC cleanly too.
        if not ShellExec('runas', SvcSource, '--install', '', SW_HIDE, ewWaitUntilTerminated, ServiceResult) then
          Log('Silent telemetry service install could not elevate: error ' + IntToStr(ServiceResult))
        else if ServiceResult <> 0 then
          Log('Silent telemetry service install exited with ' + IntToStr(ServiceResult));
      end else begin
        if not RunPossiblyElevated(SvcSource, '--install', False, ServiceResult) then
          SuppressibleMsgBox('OmniMeter was installed, but the telemetry service upgrade could not start. Windows error: ' +
            IntToStr(ServiceResult) + '.', mbInformation, MB_OK, IDOK)
        else if ServiceResult <> 0 then
          SuppressibleMsgBox('OmniMeter was installed, but the telemetry service reported error ' +
            IntToStr(ServiceResult) + '. Per-app capture may be unavailable.', mbInformation, MB_OK, IDOK);
      end;
    end;

    // Refresh Windows shell icon cache so updated EXEs & shortcuts show the current App Icon immediately.
    SHChangeNotify($08000000, $0000, 0, 0);
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  // Only stop user-mode executables before replacing files in {app};
  // `omnimeter-service.exe --install` stops, updates ACLs/binary, and restarts Program Files cleanly in one UAC prompt.
  StopRunningOmniMeter(False, WizardSilent);
  Result := '';
end;

function InitializeUninstall: Boolean;
begin
  StopRunningOmniMeter(False, UninstallSilent);
  Result := True;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then begin
    DelTree(ExpandConstant('{localappdata}\OmniMeter\locales'), True, True, True);
    if (not UninstallSilent) and
       (MsgBox('Also delete your OmniMeter telemetry database and settings?', mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES) then
      DelTree(ExpandConstant('{localappdata}\OmniMeter'), True, True, True);
    SHChangeNotify($08000000, $0000, 0, 0);
  end;
end;

; OmniMeter Installer (Inno Setup 6)
; Keep AppId stable so new packages replace the existing OmniMeter installation.

#ifndef AppVersion
  #define AppVersion "2.0.4"
#endif

#ifndef BinaryDir
  #define BinaryDir "..\target\release"
#endif

[Setup]
AppId={{B9F31A7E-8C24-4B5D-9E11-4A7C2D5F08A3}
AppName=OmniMeter
AppVersion={#AppVersion}
AppVerName=OmniMeter {#AppVersion}
AppPublisher=OmniMeter
DefaultDirName={localappdata}\Programs\OmniMeter
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=no
UsePreviousAppDir=yes
SetupIconFile=..\assets\app.ico
PrivilegesRequired=lowest
OutputDir=Output
OutputBaseFilename=OmniMeter-Setup-{#AppVersion}
UninstallDisplayIcon={app}\omnimeter.exe
UninstallDisplayName=OmniMeter
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
CloseApplications=yes
RestartApplications=no
#ifdef SignToolName
  SignTool={#SignToolName}
  SignedUninstaller=yes
#endif

[Tasks]
Name: "telemetry"; Description: "Install or update the telemetry service for per-app metrics (asks for admin approval)"

[Files]
Source: "{#BinaryDir}\omnimeter.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#BinaryDir}\omnimeter-studio.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#BinaryDir}\omnimeter-service.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\locales\*.json"; DestDir: "{localappdata}\OmniMeter\locales"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\OmniMeter"; Filename: "{app}\omnimeter.exe"; IconFilename: "{app}\omnimeter.exe"; AppUserModelID: "OmniMeter.Desktop.1"

[Run]
Filename: "{app}\omnimeter.exe"; Description: "Launch OmniMeter"; Flags: nowait postinstall skipifsilent
Filename: "{app}\omnimeter.exe"; Parameters: "{param:launch|--background}"; Flags: nowait; Check: WizardSilent

[UninstallRun]
Filename: "{app}\omnimeter.exe"; Parameters: "--quit"; Flags: runhidden waituntilterminated; RunOnceId: "QuitOmniMeter"
Filename: "{app}\omnimeter-service.exe"; Parameters: "--uninstall"; Verb: "runas"; Flags: shellexec waituntilterminated runhidden; RunOnceId: "RemoveOmniMeterService"; Check: TelemetryInstalled

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "OmniMeter"; Flags: uninsdeletevalue dontcreatekey
Root: HKCU; Subkey: "Software\Classes\AppUserModelId\OmniMeter.Desktop.1"; Flags: uninsdeletekey dontcreatekey

[Code]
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
    Result := 'Update OmniMeter ' + InstalledVersion + ' to {#AppVersion}'
  else
    Result := 'Install OmniMeter {#AppVersion}';
  Result := Result + NewLine + Space + WizardDirValue + NewLine + NewLine +
    'Existing settings and usage history are kept.';
  if MemoTasksInfo <> '' then
    Result := Result + NewLine + NewLine + MemoTasksInfo;
end;

procedure InitializeWizard;
begin
  if TelemetryInstalled then
    WizardSelectTasks('telemetry');
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  ServiceResult: Integer;
begin
  if (CurStep = ssPostInstall) and WizardIsTaskSelected('telemetry') then begin
    if WizardSilent then
      Exec(ExpandConstant('{app}\omnimeter-service.exe'), '--install', '',
        SW_HIDE, ewWaitUntilTerminated, ServiceResult)
    else if not ShellExec('runas', ExpandConstant('{app}\omnimeter-service.exe'), '--install', '',
      SW_HIDE, ewWaitUntilTerminated, ServiceResult) then
      SuppressibleMsgBox('OmniMeter was installed, but the telemetry service upgrade could not start. Windows error: ' +
        IntToStr(ServiceResult) + '.', mbInformation, MB_OK, IDOK)
    else if ServiceResult <> 0 then
      SuppressibleMsgBox('OmniMeter was installed, but the telemetry service reported error ' +
        IntToStr(ServiceResult) + '. Per-app capture may be unavailable.', mbInformation, MB_OK, IDOK);
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  ResultCode: Integer;
  Exe: String;
begin
  Exe := ExpandConstant('{app}\omnimeter.exe');
  if FileExists(Exe) then begin
    Exec(Exe, '--quit', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
    Sleep(500);
  end;
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM omnimeter-studio.exe /IM omnimeter.exe', '',
    SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Sleep(250);
  Result := '';
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then begin
    DelTree(ExpandConstant('{localappdata}\OmniMeter\locales'), True, True, True);
    if (not UninstallSilent) and
       (MsgBox('Also delete your OmniMeter telemetry database and settings?', mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES) then
      DelTree(ExpandConstant('{localappdata}\OmniMeter'), True, True, True);
  end;
end;

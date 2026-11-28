; OmniMeter Installer (Inno Setup 6)
; Fresh AppId & complete registry/service namespace isolation from SpeedMeter.

#ifndef AppVersion
  #define AppVersion "1.1.0"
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
DisableReadyPage=yes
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

[Tasks]
Name: "telemetry"; Description: "Install or update the telemetry service for per-app metrics (asks for admin approval)"

[Files]
Source: "..\target\release\omnimeter.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\target\release\omnimeter-studio.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\target\release\omnimeter-service.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\locales\*.json"; DestDir: "{localappdata}\OmniMeter\locales"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\OmniMeter"; Filename: "{app}\omnimeter.exe"

[Run]
Filename: "{app}\omnimeter-service.exe"; Parameters: "--install"; Verb: "runas"; StatusMsg: "Installing OmniMeter Telemetry Service..."; Flags: shellexec waituntilterminated runhidden; Tasks: telemetry; Check: not WizardSilent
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

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  ResultCode: Integer;
  Exe: String;
begin
  Exe := ExpandConstant('{app}\omnimeter.exe');
  if FileExists(Exe) then
    Exec(Exe, '--quit', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Result := '';
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if (CurUninstallStep = usPostUninstall) and not UninstallSilent then
    if MsgBox('Also delete your OmniMeter telemetry database and settings?', mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
      DelTree(ExpandConstant('{localappdata}\OmniMeter'), True, True, True);
end;

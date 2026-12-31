#ifndef AppVersion
  #error Build with installer/build.ps1
#endif

#define Edition " 预览版"

[Setup]
AppId=JLink.Client
CreateUninstallRegKey=CanRegister
AppName=JLink
AppVersion={#AppVersion}
AppVerName=JLink {#AppVersion}{#Edition}
UninstallDisplayName=JLink {#AppVersion}{#Edition}
UninstallDisplayIcon={app}\jlink.exe
DefaultDirName={%LOCALAPPDATA}\Programs\JLink
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
AppMutex=Local\JLink.Client.v1
CloseApplications=no
RestartApplications=no
DisableProgramGroupPage=yes
DisableWelcomePage=no
WizardStyle=modern
Compression=lzma2/fast
SolidCompression=yes
OutputDir=Output
OutputBaseFilename=JLink-{#AppVersion}-preview-x64-Setup
ChangesAssociations=no
UsePreviousTasks=no
VersionInfoVersion={#AppVersion}.0
VersionInfoDescription=JLink {#AppVersion}{#Edition}
VersionInfoProductName=JLink

[Languages]
Name: "zhcn"; MessagesFile: "compiler:Languages\ChineseSimplified.isl"

[Messages]
WelcomeLabel1=安装 JLink{#Edition}
WelcomeLabel2=仅为当前用户安装 Windows 校园网客户端。请先退出已运行的 JLink。%n%n认证成功后会 Ping baidu.com 检测外网。此版本不会读取旧客户端的账号或修改系统网络。%n%n安装版与免安装版共用本机当前用户的配置和凭据。安装前请退出两版，并选择独立的安装目录。

[Tasks]
Name: "menu"; Description: "创建开始菜单快捷方式"; Flags: unchecked
Name: "desktop"; Description: "创建桌面快捷方式"; Flags: unchecked
Name: "startup"; Description: "登录 Windows 后在托盘运行（不会自动开启认证）"; Flags: unchecked; Check: CanOfferStartup

[Files]
Source: "..\target\release\jlink.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "JLink-LICENSE.txt"; Flags: ignoreversion
Source: "..\assets\third-party.txt"; DestDir: "{app}"; DestName: "JLink-Notices.txt"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\JLink"; Filename: "{app}\jlink.exe"; Tasks: menu
Name: "{userdesktop}\JLink"; Filename: "{app}\jlink.exe"; Tasks: desktop

[Run]
Filename: "https://npcap.com/"; Description: "打开 Npcap 官网，单独安装 64 位网络驱动"; Flags: postinstall shellexec skipifsilent unchecked; Check: MissingNpcap
Filename: "{app}\jlink.exe"; Description: "启动 JLink"; Flags: postinstall nowait skipifsilent unchecked

[Code]
const
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';
  RunName = 'JLink.Client';

  UninstallKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall';

function OpenRegKey(Key: LongWord; SubKey: String; Options, Desired: LongWord; var Handle: LongWord): Integer;
  external 'RegOpenKeyExW@advapi32.dll stdcall';
function CloseRegKey(Handle: LongWord): Integer;
  external 'RegCloseKey@advapi32.dll stdcall';

function CanRegister: Boolean;
var
  Handle: LongWord;
  Status: Integer;
begin
  { Ask for create-subkey access only. No probe keys, no elevation or permission changes. }
  Status := OpenRegKey(HKCU, UninstallKey, 0, $0104, Handle);
  if Status = 0 then
    CloseRegKey(Handle);
  { If the parent does not exist, let Setup create it in the normal way. }
  Result := Status <> 5;
end;

function CanOfferStartup: Boolean;
begin
  Result := CanRegister and not RegValueExists(HKCU, RunKey, RunName);
end;

function MissingNpcap: Boolean;
begin
  Result := not FileExists(ExpandConstant('{sys}\Npcap\wpcap.dll'));
end;

function UpdateReadyMemo(Space, NewLine, MemoUserInfoInfo, MemoDirInfo, MemoTypeInfo,
  MemoComponentsInfo, MemoGroupInfo, MemoTasksInfo: String): String;
begin
  Result := MemoDirInfo + NewLine + MemoTasksInfo + NewLine;
  if not CanRegister then
    Result := Result + '当前权限无法登记 Windows 卸载项。安装后请从安装目录运行 unins000.exe 进行卸载。' + NewLine + NewLine;
  if MissingNpcap then
    Result := Result + '未检测到 64 位 Npcap。安装后可先配置账号，连接前请访问 https://npcap.com/ 单独安装驱动。'
  else
    Result := Result + '已找到 Npcap 组件。安装程序不会打开网卡或执行认证。';
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  { Do not adopt a standalone EXE as an installed file and remove it on uninstall. }
  if FileExists(ExpandConstant('{app}\jlink.exe')) and
     not FileExists(ExpandConstant('{app}\unins000.dat')) then
    Result := '此目录已有独立的 JLink.exe。请保留原文件并选择其他安装目录。';
end;

function StartupCommand: String;
begin
  Result := '"' + ExpandConstant('{app}\jlink.exe') + '" --tray';
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if (CurStep = ssPostInstall) and (not CanRegister) then
  begin
    Log('JLink: Windows uninstall registration unavailable. Local uninstaller retained.');
    SuppressibleMsgBox('Windows 拒绝登记卸载项。要卸载 JLink，请运行 ' + ExpandConstant('{app}\unins000.exe') + '。', mbInformation, MB_OK, IDOK);
  end;
  if (CurStep = ssPostInstall) and WizardIsTaskSelected('startup') and CanOfferStartup then
    if not RegWriteStringValue(HKCU, RunKey, RunName, StartupCommand) then
      SuppressibleMsgBox('未能启用开机启动，请在 JLink 常规设置中重试。', mbInformation, MB_OK, IDOK);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Existing: String;
begin
  if CurUninstallStep = usUninstall then
    if RegQueryStringValue(HKCU, RunKey, RunName, Existing) then
      if CompareText(Existing, StartupCommand) = 0 then
        RegDeleteValue(HKCU, RunKey, RunName);
end;

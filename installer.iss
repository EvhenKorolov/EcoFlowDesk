; Установщик EcoFlow Desk (Inno Setup 6). Собирает его Собрать.bat.
; Ставит в папку пользователя без прав администратора: только так программа может потом обновлять свой exe сама.

#ifndef Exe
  #define Exe "EcoFlowDesk.exe"
#endif
#define Version GetVersionNumbersString(Exe)
#define Version Copy(Version, 1, RPos(".", Version) - 1)
; Другие имена нужны только для проверки рядом с работающей программой.
#ifndef StripClass
  #define StripClass "EcoFlowDeskStripRs"
#endif
#ifndef Id
  ; Тот же номер — в src/win.rs
  #define Id "{6B0E5C1D-3F5A-4C0B-9E0B-2D7A1F4C8E35}"
#endif
#ifndef Name
  #define Name "EcoFlow Desk"
#endif
#ifndef RunName
  #define RunName "EcoFlowDesk"
#endif

[Setup]
AppId={{#Id}
AppName={#Name}
AppVersion={#Version}
AppPublisher=Evhen Korolov
AppPublisherURL=https://github.com/EvhenKorolov/EcoFlowDesk
AppSupportURL=https://github.com/EvhenKorolov/EcoFlowDesk/issues
VersionInfoVersion={#Version}
UninstallDisplayName={#Name}
UninstallDisplayIcon={app}\EcoFlowDesk.exe
DefaultDirName={localappdata}\Programs\{#Name}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir=.
OutputBaseFilename=EcoFlowDesk-Setup
SetupIconFile=icon.ico
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
; Программа прячется в трей вместо закрытия, поэтому закрываем её сами, см. CloseApp
CloseApplications=no

[Languages]
Name: "ru"; MessagesFile: "compiler:Languages\Russian.isl"
Name: "uk"; MessagesFile: "compiler:Languages\Ukrainian.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
ru.Autostart=Запускать вместе с Windows (сразу в трей)
uk.Autostart=Запускати разом із Windows (одразу в трей)
en.Autostart=Start with Windows (in the tray)
ru.StillRunning=Не удалось закрыть EcoFlow Desk. Выйдите из программы через меню значка в трее и попробуйте ещё раз.
uk.StillRunning=Не вдалося закрити EcoFlow Desk. Вийдіть із програми через меню значка в треї та спробуйте ще раз.
en.StillRunning=EcoFlow Desk could not be closed. Quit it from its tray icon menu and try again.
ru.DeleteData=Удалить также настройки, сохранённый пароль EcoFlow и историю?%n%nЕсли вы пользуетесь ещё и копией без установки, она их тоже потеряет.
uk.DeleteData=Видалити також налаштування, збережений пароль EcoFlow та історію?%n%nЯкщо ви користуєтеся ще й копією без встановлення, вона їх теж втратить.
en.DeleteData=Also delete the settings, the saved EcoFlow password and the history?%n%nA copy used without installation would lose them too.

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked
Name: "autostart"; Description: "{cm:Autostart}"; Flags: unchecked; Check: not AutostartOn

[Files]
Source: "{#Exe}"; DestDir: "{app}"; DestName: "EcoFlowDesk.exe"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\{#Name}"; Filename: "{app}\EcoFlowDesk.exe"
Name: "{userdesktop}\{#Name}"; Filename: "{app}\EcoFlowDesk.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\EcoFlowDesk.exe"; Description: "{cm:LaunchProgram,{#Name}}"; Flags: nowait postinstall skipifsilent
Filename: "{app}\EcoFlowDesk.exe"; Parameters: "--tray"; Flags: nowait skipifnotsilent; Check: WasRunning

[UninstallDelete]
; Остаются после автообновления
Type: files; Name: "{app}\EcoFlowDesk.update-old.exe"
Type: files; Name: "{app}\EcoFlowDesk.update-new.exe"

[Code]
const
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';
  WM_EXIT = $8003; { WM_EXIT из src/strip.rs }
  ACCESS = $101001; { SYNCHRONIZE, QUERY_LIMITED_INFORMATION, TERMINATE }

var
  Running: Boolean;

function GetWindowThreadProcessId(Wnd: HWND; var Pid: DWORD): DWORD; external 'GetWindowThreadProcessId@user32.dll stdcall';
function OpenProcess(Access: DWORD; Inherit: BOOL; Pid: DWORD): THandle; external 'OpenProcess@kernel32.dll stdcall';
function WaitForSingleObject(H: THandle; Ms: DWORD): DWORD; external 'WaitForSingleObject@kernel32.dll stdcall';
function TerminateProcess(H: THandle; Code: UINT): BOOL; external 'TerminateProcess@kernel32.dll stdcall';
function CloseHandle(H: THandle): BOOL; external 'CloseHandle@kernel32.dll stdcall';
function QueryFullProcessImageName(H: THandle; Flags: DWORD; Path: String; var Len: DWORD): BOOL; external 'QueryFullProcessImageNameW@kernel32.dll stdcall';

function PathOf(H: THandle): String;
var
  Len: DWORD;
begin
  Len := 1024;
  SetLength(Result, Len);
  if QueryFullProcessImageName(H, 0, Result, Len) then
    SetLength(Result, Len)
  else
    Result := '';
end;

{ Закрывает работающую программу; Only — только если это файл Only. False — не получилось.
  Версии до 2.5.0 просьбу выйти не понимают, их останавливаем принудительно: настройки они сохраняют сразу. }
function CloseApp(Only: String): Boolean;
var
  Wnd: HWND;
  Pid: DWORD;
  H: THandle;
begin
  Result := True;
  Wnd := FindWindowByClassName('{#StripClass}');
  if Wnd = 0 then
    exit;
  Pid := 0;
  GetWindowThreadProcessId(Wnd, Pid);
  H := OpenProcess(ACCESS, False, Pid);
  if H = 0 then
  begin
    Result := FindWindowByClassName('{#StripClass}') = 0;
    exit;
  end;
  if (Only = '') or (CompareText(PathOf(H), Only) = 0) then
  begin
    Running := True;
    PostMessage(Wnd, WM_EXIT, 0, 0);
    if WaitForSingleObject(H, 6000) <> 0 then
    begin
      Log('EcoFlow Desk did not quit, terminating');
      TerminateProcess(H, 0);
      Result := WaitForSingleObject(H, 5000) = 0;
    end;
  end;
  CloseHandle(H);
end;

function AutostartOn: Boolean;
begin
  Result := RegValueExists(HKCU, RunKey, '{#RunName}');
end;

function WasRunning: Boolean;
begin
  Result := Running;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  if not CloseApp('') then
    Result := CustomMessage('StillRunning');
end;

procedure CurStepChanged(Step: TSetupStep);
begin
  { Включённый автозапуск переводим на установленный файл, даже если раньше он вёл на копию в «Загрузках» }
  if (Step = ssPostInstall) and (AutostartOn or WizardIsTaskSelected('autostart')) then
    RegWriteStringValue(HKCU, RunKey, '{#RunName}', '"' + ExpandConstant('{app}\EcoFlowDesk.exe') + '" --tray');
end;

function InitializeUninstall: Boolean;
begin
  Result := CloseApp(ExpandConstant('{app}\EcoFlowDesk.exe'));
  if not Result then
    SuppressibleMsgBox(CustomMessage('StillRunning'), mbError, MB_OK, IDOK);
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Cmd: String;
begin
  if Step <> usPostUninstall then
    exit;
  if RegQueryStringValue(HKCU, RunKey, '{#RunName}', Cmd) and (Pos(Lowercase(ExpandConstant('{app}\')), Lowercase(Cmd)) > 0) then
    RegDeleteValue(HKCU, RunKey, '{#RunName}');
  if not UninstallSilent and (MsgBox(CustomMessage('DeleteData'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES) then
  begin
    DelTree(ExpandConstant('{userappdata}\EcoFlowDesk'), True, True, True);
    DelTree(ExpandConstant('{localappdata}\EcoFlowDesk'), True, True, True);
  end;
end;

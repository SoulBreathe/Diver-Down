; Instalador oficial do Diver Down para Windows.
; Gere o executável antes de compilar este arquivo:
;
;   cargo build --release
;   iscc packaging\windows\diver-down.iss
;
; O aplicativo grava o sing-box, wintun, configurações, perfis e logs
; na mesma pasta do executável instalado.

#define MyAppName "Diver Down"
#define MyAppVersion "0.1.21"
#define MyAppPublisher "Diver Down contributors"
#define MyAppExeName "diver-down.exe"

[Setup]
AppId={{B6F2B6B0-6E3B-4C1A-9B1E-D1VERD0WN0001}}
AppMutex=DiverDownMutex
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppCopyright=MIT License
DefaultDirName={autopf}\{#MyAppName}
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\..\target\installer
OutputBaseFilename=Diver-Down-Setup
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
UninstallDisplayIcon={app}\{#MyAppExeName}

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Criar um atalho na área de trabalho"; GroupDescription: "Atalhos adicionais:"

[Files]
Source: "..\..\target\release\{#MyAppExeName}"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon
Name: "{group}\Desinstalar {#MyAppName}"; Filename: "{uninstallexe}"

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "Iniciar o {#MyAppName}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{sys}\taskkill.exe"; Parameters: "/F /IM sing-box.exe /T"; Flags: runhidden skipifdoesntexist
Filename: "{sys}\taskkill.exe"; Parameters: "/F /IM diver-down.exe /T"; Flags: runhidden skipifdoesntexist
Filename: "{sys}\schtasks.exe"; Parameters: "/delete /tn DiverDown /f"; Flags: runhidden skipifdoesntexist; RunOnceId: "RemoverTarefaDiverDown"; StatusMsg: "Removendo tarefa agendada..."

[UninstallDelete]
Type: files; Name: "{app}\sing-box.exe"
Type: files; Name: "{app}\wintun.dll"
Type: files; Name: "{app}\config.json"
Type: files; Name: "{app}\sing-box.pid"
Type: files; Name: "{app}\*.log"
Type: files; Name: "{app}\diagnostic-*.txt"
Type: filesandordirs; Name: "{app}\profiles"
Type: dirifempty; Name: "{app}"

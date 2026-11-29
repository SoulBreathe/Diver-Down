; Instalador oficial do Diver Down para Windows.
; Gere o executável antes de compilar este arquivo:
;
;   cargo build --release
;   iscc packaging\windows\diver-down.iss
;
; O aplicativo grava o sing-box, wintun, configurações, perfis e logs
; na mesma pasta do executável instalado.

#define MyAppName "Diver Down"
#define MyAppVersion "0.1.13"
#define MyAppPublisher "Diver Down contributors"
#define MyAppExeName "diver-down.exe"

[Setup]
AppId={{B6F2B6B0-6E3B-4C1A-9B1E-D1VERD0WN0001}}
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
OutputBaseFilename=diver-down-setup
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
Filename: "{sys}\schtasks.exe"; Parameters: "/delete /tn DiverDown /f"; Flags: runhidden skipifdoesntexist; RunOnceId: "RemoverTarefaDiverDown"; StatusMsg: "Removendo tarefa agendada..."

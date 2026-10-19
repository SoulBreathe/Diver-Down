[Setup]
; Informações básicas do app
AppName=Diver Down
AppVersion=0.1.0
AppPublisher=Seu Nome ou Organização
AppCopyright=MIT License

; Configurações de pasta (autopf = Program Files)
DefaultDirName={autopf}\Diver Down
DefaultGroupName=Diver Down

; Configura os caminhos relativos à raiz do projeto
SourceDir=..\..\
OutputDir=target
OutputBaseFilename=diver-down-windows-amd64-setup

; Configurações de compressão e arquitetura
Compression=lzma2/ultra64
SolidCompression=yes
ArchitecturesInstallIn64BitMode=x64
PrivilegesRequired=admin

[Tasks]
Name: "desktopicon"; Description: "Criar um atalho na Area de Trabalho"; GroupDescription: "Atalhos adicionais:"

[Files]
; Pega o executável gerado pelo cargo build no GitHub Actions
Source: "target\x86_64-pc-windows-msvc\release\diver-down.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
; Cria os atalhos no Menu Iniciar e na Área de Trabalho
Name: "{group}\Diver Down"; Filename: "{app}\diver-down.exe"
Name: "{group}\Desinstalar Diver Down"; Filename: "{uninstallexe}"
Name: "{autodesktop}\Diver Down"; Filename: "{app}\diver-down.exe"; Tasks: desktopicon

; Inno Setup script for Diver Down.
; Build with ISCC (Inno Setup Compiler) after a release build:
;
;   cargo build --release
;   iscc packaging\windows\diver-down.iss
;
; NOTE: this has not been run through a real Inno Setup/Windows build in
; this environment (see README's "Known limitations" -- the whole Windows
; half of this project is unverified here). Treat it as a careful, but
; untested, installer script.

#define MyAppName "Diver Down"
#define MyAppVersion "0.1.0"
#define MyAppPublisher "Diver Down contributors"
#define MyAppExeName "diver-down.exe"

[Setup]
AppId={{B6F2B6B0-6E3B-4C1A-9B1E-D1VERD0WN0001}}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
DefaultDirName={autopf}\{#MyAppName}
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
; The app self-elevates via UAC at runtime (see src/platform/windows.rs),
; so the installer itself doesn't need to run elevated.
PrivilegesRequired=lowest
OutputDir=dist
OutputBaseFilename=diver-down-setup
Compression=lzma
SolidCompression=yes
WizardStyle=modern
UninstallDisplayIcon={app}\{#MyAppExeName}

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Create a &desktop shortcut"; GroupDescription: "Additional shortcuts:"

[Files]
Source: "..\..\target\release\{#MyAppExeName}"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon
Name: "{group}\Uninstall {#MyAppName}"; Filename: "{uninstallexe}"

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "Launch {#MyAppName}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
; Best-effort cleanup of the Scheduled Task registered by set_autostart()
; (src/platform/windows.rs) -- the uninstaller doesn't know if it was ever
; created, so a missing task simply makes schtasks exit non-zero, which
; `skipifsilent` + no `ignoreerrors` would surface as a dialog; add
; `Flags: runhidden skipifsilent` only, and accept that a "task not found"
; error may flash briefly on uninstall if autostart was never enabled.
Filename: "{sys}\schtasks.exe"; Parameters: "/delete /tn DiverDown /f"; \
    Flags: runhidden skipifsilent; StatusMsg: "Removing scheduled task..."

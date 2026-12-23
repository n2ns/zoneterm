; Build with build-installer.ps1 so the version and binaries come from Cargo.
#define AppName "N2N Terminal"
#define AppExe "n2n-terminal.exe"

[Setup]
AppId={{785CC9F6-8533-49A9-81F0-D0AF15CD4547}
AppName={#AppName}
AppVersion={#AppVersion}
VersionInfoVersion={#AppVersion}
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
DefaultDirName={localappdata}\Programs\{#AppName}
DisableProgramGroupPage=yes
UninstallDisplayIcon={app}\{#AppExe}
SetupIconFile=..\assets\n2n-terminal.ico
OutputBaseFilename=N2N-Terminal-{#AppVersion}-x64-Setup
Compression=lzma2
SolidCompression=yes
RestartApplications=no
WizardStyle=modern

[Files]
Source: "{#BinDir}\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#BinDir}\conpty.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#BinDir}\OpenConsole.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}\licenses"; DestName: "N2N-Terminal.txt"; Flags: ignoreversion
Source: "..\vendor\conpty\LICENSE"; DestDir: "{app}\licenses"; DestName: "ConPTY.txt"; Flags: ignoreversion
Source: "..\assets\LICENSE-lobe-icons"; DestDir: "{app}\licenses"; DestName: "lobe-icons.txt"; Flags: ignoreversion
Source: "..\assets\LICENSE-pi"; DestDir: "{app}\licenses"; DestName: "pi-logo.txt"; Flags: ignoreversion
Source: "..\assets\LICENSE-opencode"; DestDir: "{app}\licenses"; DestName: "opencode-logo.txt"; Flags: ignoreversion
Source: "{#BinDir}\licenses\*"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "..\vendor\alacritty_terminal\LICENSE-APACHE"; DestDir: "{app}\licenses"; DestName: "alacritty-terminal.txt"; Flags: ignoreversion
Source: "..\vendor\vte\LICENSE-MIT"; DestDir: "{app}\licenses"; DestName: "vte.txt"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"; WorkingDir: "{app}"

[Run]
Filename: "{app}\{#AppExe}"; Description: "Launch {#AppName}"; Flags: nowait postinstall skipifsilent

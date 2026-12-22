; Instalador de MiFutbolGPUI para Windows (Inno Setup 6).
; 1. cargo build --release -p mifutbol-gpui
; 2. "C:\Program Files (x86)\Inno Setup 6\ISCC.exe" instalador\MiFutbolGPUI.iss
; El instalador queda en dist\. Desinstalar no borra los datos de los perfiles.

#define Nombre "MiFutbolGPUI"
#define Ejecutable "mifutbol-gpui.exe"
#define Raiz AddBackslash(SourcePath) + ".."
#ifndef Version
  #define Version "0.1.0"
#endif

[Setup]
AppId={{F17DE303-CAF0-48D0-B051-147BAC80B82E}
AppName={#Nombre}
AppVersion={#Version}
AppPublisher={#Nombre}
DefaultDirName={autopf}\{#Nombre}
DisableProgramGroupPage=yes
; Instala para el usuario actual: no pide permisos de administrador.
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir={#Raiz}\dist
OutputBaseFilename=MiFutbolGPUI-Setup-{#Version}
SetupIconFile={#Raiz}\crates\mifutbol-gpui\assets\mifutbol.ico
UninstallDisplayIcon={app}\{#Ejecutable}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
VersionInfoVersion={#Version}

[Languages]
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#Raiz}\target\release\{#Ejecutable}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Raiz}\README.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#Nombre}"; Filename: "{app}\{#Ejecutable}"
Name: "{autodesktop}\{#Nombre}"; Filename: "{app}\{#Ejecutable}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#Ejecutable}"; Description: "{cm:LaunchProgram,{#Nombre}}"; Flags: nowait postinstall skipifsilent

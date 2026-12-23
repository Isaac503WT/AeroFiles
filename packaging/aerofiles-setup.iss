; AeroFiles — Official Windows Installer (Inno Setup 6)
; Per-user installation (no admin rights required).
; Built automatically in .github/workflows/release.yml with:
;   ISCC.exe /DAppVersion=0.3.0 /DSourceDir=dist\AeroFiles-Setup /DOutputDir=dist\out packaging\aerofiles-setup.iss

#ifndef AppVersion
  #define AppVersion "0.4.0"
#endif

#ifndef SourceDir
  #define SourceDir "..\dist\AeroFiles-Setup"
#endif

#ifndef OutputDir
  #define OutputDir "..\dist\out"
#endif

[Setup]
AppId={{7A9B4C2E-6F10-4E83-A1C9-5D2E8F4B3C11}
AppName=AeroFiles
AppVersion={#AppVersion}
AppVerName=AeroFiles {#AppVersion}
AppPublisher=Isaac503WT
AppPublisherURL=https://isaac503wt.github.io/AeroFiles/
AppSupportURL=https://github.com/Isaac503WT/AeroFiles/issues
AppUpdatesURL=https://github.com/Isaac503WT/AeroFiles/releases
DefaultDirName={localappdata}\Programs\AeroFiles
DefaultGroupName=AeroFiles
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
OutputDir={#OutputDir}
OutputBaseFilename=AeroFiles-Setup-x64
SetupIconFile={#SourceDir}\AeroFiles.ico
UninstallDisplayIcon={app}\AeroFiles.exe
LicenseFile={#SourceDir}\LICENSE
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
RestartApplications=yes
VersionInfoVersion={#AppVersion}
VersionInfoProductName=AeroFiles
VersionInfoDescription=AeroFiles Installer

[Languages]
Name: "spanish"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#SourceDir}\AeroFiles.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\directlook.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\rustyfiles-elevated.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\rustyfiles_dialog.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\AeroFiles.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\README.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\AeroFiles"; Filename: "{app}\AeroFiles.exe"; IconFilename: "{app}\AeroFiles.ico"
Name: "{autodesktop}\AeroFiles"; Filename: "{app}\AeroFiles.exe"; IconFilename: "{app}\AeroFiles.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\AeroFiles.exe"; Description: "{cm:LaunchProgram,AeroFiles}"; Flags: nowait postinstall skipifsilent

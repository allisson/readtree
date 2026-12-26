; Makes target\packages\readtree-<version>-windows-x64.exe. packaging/windows.sh calls it.
; It installs for one user, without administrator rights.
#ifndef Version
  #error Run packaging/windows.sh
#endif

[Setup]
AppId={{4B0C2E8A-6D0F-4C1B-9E57-2F1B7C3A9D64}
AppName=Readtree
AppVersion={#Version}
AppPublisher=Allisson Azevedo
AppPublisherURL=https://github.com/allisson/readtree
DefaultDirName={autopf}\Readtree
PrivilegesRequired=lowest
DisableProgramGroupPage=yes
DisableDirPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; The first Windows 11.
MinVersion=10.0.22000
ChangesEnvironment=yes
LicenseFile=..\LICENSE
SetupIconFile=..\assets\icon.ico
UninstallDisplayIcon={app}\readtree-app.exe
WizardStyle=modern
SourceDir=.
OutputDir=..\target\packages
OutputBaseFilename=readtree-{#Version}-windows-x64

[Files]
Source: "..\target\release\readtree.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\target\release\readtree-app.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"
Source: "..\target\packages\THIRD-PARTY.txt"; DestDir: "{app}"

[Icons]
Name: "{autoprograms}\Readtree"; Filename: "{app}\readtree-app.exe"

[Run]
Filename: "{app}\readtree-app.exe"; Description: "{cm:LaunchProgram,Readtree}"; Flags: nowait postinstall skipifsilent

[Code]
const
  Key = 'Environment';

{ The Path of the user, with a separator on both sides. }
function UserPath(): String;
begin
  if not RegQueryStringValue(HKCU, Key, 'Path', Result) then Result := '';
  Result := ';' + Result + ';';
end;

procedure SavePath(Path: String);
begin
  while Copy(Path, 1, 1) = ';' do Delete(Path, 1, 1);
  while Copy(Path, Length(Path), 1) = ';' do Delete(Path, Length(Path), 1);
  RegWriteExpandStringValue(HKCU, Key, 'Path', Path);
end;

procedure CurStepChanged(Step: TSetupStep);
var
  Path: String;
begin
  if Step <> ssPostInstall then Exit;
  { A value that is there and is not text: writing would lose it. }
  if RegValueExists(HKCU, Key, 'Path') and not RegQueryStringValue(HKCU, Key, 'Path', Path) then Exit;
  if Pos(Lowercase(';' + ExpandConstant('{app}') + ';'), Lowercase(UserPath())) = 0 then
    SavePath(UserPath() + ExpandConstant('{app}'));
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Path: String;
  Place: Integer;
begin
  if Step <> usPostUninstall then Exit;
  Path := UserPath();
  Place := Pos(Lowercase(';' + ExpandConstant('{app}') + ';'), Lowercase(Path));
  if Place = 0 then Exit;
  Delete(Path, Place, Length(ExpandConstant('{app}')) + 1);
  SavePath(Path);
end;

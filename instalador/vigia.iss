; Instalador do Vigia. Monte com instalador\montar.ps1, que informa Versao e Exe.

[Setup]
AppId=Vigia-samueldsiqueira
AppName=Vigia
AppVersion={#Versao}
AppPublisher=samueldsiqueira
AppPublisherURL=https://github.com/samueldsiqueira/vigia
; Pasta fixa: em Program Files, um programa comum não troca o que roda como administrador.
DefaultDirName={autopf}\Vigia
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=yes
DisableWelcomePage=no
PrivilegesRequired=admin
ArchitecturesAllowed=x64os
ArchitecturesInstallIn64BitMode=x64os
MinVersion=10.0.17763
; Quem fecha o Vigia é a função FecharVigia.
CloseApplications=no
OutputBaseFilename=Vigia-{#Versao}-instalador
UninstallDisplayName=Vigia
WizardStyle=modern

[Languages]
Name: "pt"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"

[Messages]
pt.WelcomeLabel2=O Vigia registra temperatura, uso e consumo do processador e da placa de vídeo, e inicia junto com o Windows.%n%nPara ler a temperatura de processadores Intel, ele usa o driver PawnIO. Se ainda não houver um neste PC, ele será baixado do GitHub oficial e a instalação dele vai abrir em outra janela.%n%nAlguns antitrapaças de jogos podem não aceitar esse driver.

[Files]
Source: "{#Exe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}\licencas"; DestName: "Vigia.txt"; Flags: ignoreversion
Source: "..\modulos\COPYING"; DestDir: "{app}\licencas"; DestName: "IntelMSR-LGPL.txt"; Flags: ignoreversion
Source: "..\modulos\README.md"; DestDir: "{app}\licencas"; DestName: "IntelMSR-origem.txt"; Flags: ignoreversion
Source: "https://github.com/namazso/PawnIO.Setup/releases/download/2.2.0/PawnIO_setup.exe"; DestDir: "{tmp}"; DestName: "PawnIO_setup.exe"; ExternalSize: 3410960; Hash: "1f519a22e47187f70a1379a48ca604981c4fcf694f4e65b734aaa74a9fba3032"; Flags: external download ignoreversion; Check: PrecisaPawnIO

[Icons]
Name: "{autoprograms}\Vigia"; Filename: "{app}\vigia.exe"

[Run]
Filename: "{app}\vigia.exe"; Description: "Abrir o Vigia agora"; Flags: postinstall nowait skipifsilent runascurrentuser

[Code]
function PowerShell(const Comando: String): Boolean;
var
  Codigo: Integer;
begin
  Result := Exec(ExpandConstant('{sysnative}\WindowsPowerShell\v1.0\powershell.exe'),
    '-NoProfile -NonInteractive -ExecutionPolicy Bypass -Command "$ErrorActionPreference=''Stop''; ' +
    Comando + '; exit 0"', '', SW_HIDE, ewWaitUntilTerminated, Codigo) and (Codigo = 0);
end;

{ O módulo usado só lê processadores Intel; nos outros, o driver não serviria para nada. }
function PrecisaPawnIO: Boolean;
var
  Marca: String;
begin
  Result := RegQueryStringValue(HKLM, 'HARDWARE\DESCRIPTION\System\CentralProcessor\0', 'VendorIdentifier', Marca)
    and (Marca = 'GenuineIntel')
    and not RegKeyExists(HKLM, 'SYSTEM\CurrentControlSet\Services\PawnIO');
end;

{ Fecha só a cópia instalada. }
function FecharVigia: Boolean;
begin
  Result := PowerShell('Get-Process vigia -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq ''' +
    ExpandConstant('{app}\vigia.exe') + ''' } | ForEach-Object { Stop-Process -InputObject $_ -Force; $_.WaitForExit() }');
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Log: String;
begin
  Result := '';
  if not FecharVigia then
  begin
    Result := 'Não foi possível fechar o Vigia que está aberto. Feche-o pelo ícone perto do relógio e tente de novo.';
    Exit;
  end;
  { Sem isto, uma subida em andamento pareceria uma queda do PC. }
  Log := ExpandConstant('{app}\vigia.log');
  if FileExists(Log) then
    SaveStringToFile(Log, GetDateTimeString('yyyy-mm-dd hh:nn:ss', '-', ':') + ' | === fechado para atualizar'#13#10, True);
end;

procedure InstalarPawnIO;
var
  Codigo: Integer;
begin
  WizardForm.StatusLabel.Caption := 'Conclua a instalação do PawnIO na outra janela...';
  Exec(ExpandConstant('{tmp}\PawnIO_setup.exe'), '', '', SW_SHOWNORMAL, ewWaitUntilTerminated, Codigo);
  if PrecisaPawnIO then
    SuppressibleMsgBox('O PawnIO não foi instalado. O Vigia vai funcionar, mas sem a temperatura do processador.' + #13#10#13#10 +
      'Para incluir depois, rode este instalador de novo.', mbInformation, MB_OK, IDOK);
end;

{ O Agendador permite iniciar com o Windows já como administrador. }
function CriarTarefa: Boolean;
begin
  Result := PowerShell('$u = $env:USERDOMAIN + ''\'' + $env:USERNAME; ' +
    '$a = New-ScheduledTaskAction -Execute ''' + ExpandConstant('{app}\vigia.exe') + ''' -Argument ''--oculto''; ' +
    '$g = New-ScheduledTaskTrigger -AtLogOn -User $u; ' +
    '$p = New-ScheduledTaskPrincipal -UserId $u -LogonType Interactive -RunLevel Highest; ' +
    '$s = New-ScheduledTaskSettingsSet -ExecutionTimeLimit 0 -Priority 4 -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries; ' +
    'Register-ScheduledTask -TaskName Vigia -Action $a -Trigger $g -Principal $p -Settings $s -Force | Out-Null');
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep <> ssPostInstall then
    Exit;
  if PrecisaPawnIO then
    InstalarPawnIO;
  if not CriarTarefa then
    SuppressibleMsgBox('O Vigia foi instalado, mas não vai iniciar sozinho com o Windows. Abra-o pelo Menu Iniciar.',
      mbInformation, MB_OK, IDOK);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
  begin
    FecharVigia;
    PowerShell('Unregister-ScheduledTask Vigia -Confirm:$false -ErrorAction SilentlyContinue');
  end;
  if (CurUninstallStep = usPostUninstall) and DirExists(ExpandConstant('{app}')) then
    if SuppressibleMsgBox('Apagar também o histórico gravado pelo Vigia?', mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) = IDYES then
    begin
      DeleteFile(ExpandConstant('{app}\vigia.log'));
      DeleteFile(ExpandConstant('{app}\vigia.antigo.log'));
      DeleteFile(ExpandConstant('{app}\widget.txt'));
      RemoveDir(ExpandConstant('{app}'));
    end;
end;

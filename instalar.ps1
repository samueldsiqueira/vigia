# Instala (ou atualiza) o Vigia e o driver PawnIO. Precisa ser aberto como administrador.
$ErrorActionPreference = 'Stop'
$pasta = Join-Path $env:ProgramFiles 'Vigia'
$pawnio = 'https://github.com/namazso/PawnIO.Setup/releases/download/2.2.0/PawnIO_setup.exe'
$pawnioHash = '1f519a22e47187f70a1379a48ca604981c4fcf694f4e65b734aaa74a9fba3032'
try {
    # Usa o vigia.exe ao lado do script ou o que acabou de ser compilado.
    $exe = "$PSScriptRoot\vigia.exe", "$PSScriptRoot\target\release\vigia.exe" |
        Where-Object { Test-Path $_ } | Select-Object -First 1
    if (-not $exe) { throw 'vigia.exe não encontrado. Compile antes com: cargo build --release' }

    # Program Files: um programa comum não consegue trocar o que roda como administrador.
    New-Item -ItemType Directory -Force $pasta | Out-Null

    if (Get-PnpDevice -FriendlyName PawnIO -Status OK -ErrorAction SilentlyContinue) {
        Write-Host 'PawnIO já instalado.'
    } else {
        Write-Host 'Baixando o PawnIO do GitHub oficial...'
        $setup = Join-Path $pasta 'PawnIO_setup.exe'
        Invoke-WebRequest $pawnio -OutFile $setup -UseBasicParsing
        if ((Get-FileHash $setup -Algorithm SHA256).Hash -ne $pawnioHash) {
            Remove-Item $setup
            throw 'O instalador do PawnIO não confere com o original. Nada foi instalado.'
        }
        Write-Host 'Conclua a instalação do PawnIO na janela que vai abrir...'
        Start-Process $setup -Wait
        Remove-Item $setup
    }

    # Fecha só o Vigia instalado, para poder trocar o arquivo.
    Get-Process vigia -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -eq "$pasta\vigia.exe" } |
        ForEach-Object { Stop-Process $_; $_.WaitForExit() }
    if (Test-Path "$pasta\vigia.log") {
        # Sem isto, uma subida em andamento pareceria uma queda do PC.
        $nota = "$(Get-Date -Format 'yyyy-MM-dd HH:mm:ss') | === fechado para atualizar`r`n"
        [IO.File]::AppendAllText("$pasta\vigia.log", $nota)
    }
    Copy-Item $exe $pasta -Force

    # O Agendador permite iniciar com o Windows já como administrador.
    $usuario = "$env:USERDOMAIN\$env:USERNAME"
    $tarefa = @{
        TaskName  = 'Vigia'
        Action    = New-ScheduledTaskAction -Execute "$pasta\vigia.exe" -Argument '--oculto'
        Trigger   = New-ScheduledTaskTrigger -AtLogOn -User $usuario
        Principal = New-ScheduledTaskPrincipal -UserId $usuario -LogonType Interactive -RunLevel Highest
        Settings  = New-ScheduledTaskSettingsSet -ExecutionTimeLimit 0 -Priority 4 -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries
    }
    Register-ScheduledTask @tarefa -Force | Out-Null

    Start-ScheduledTask Vigia
    Start-Sleep 4
    Get-Content "$pasta\vigia.log" -Encoding UTF8 -Tail 2
    Write-Host "`nPronto. O Vigia está em $pasta" -ForegroundColor Green
} catch {
    Write-Host "`nNão deu certo: $_" -ForegroundColor Red
}
Read-Host 'Pressione Enter para fechar'

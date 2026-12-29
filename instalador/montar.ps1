# Compila o Vigia para outros PCs e monta o instalador. Precisa do Inno Setup 6.5 ou mais novo.
$ErrorActionPreference = 'Stop'
$raiz = Split-Path $PSScriptRoot
$destino = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { "$raiz\target" }

# crt-static: não depende do Visual C++ no PC de quem instala.
# remap: tira do executável os caminhos da pasta do usuário que compilou.
$env:CARGO_ENCODED_RUSTFLAGS = '-Ctarget-feature=+crt-static', "--remap-path-prefix=$env:USERPROFILE=~" -join [char]0x1f
$manifesto = "$raiz\Cargo.toml"
cargo build --release --manifest-path $manifesto --target-dir $destino
if ($LASTEXITCODE) { throw 'A compilação falhou.' }
$versao = (cargo metadata --no-deps --format-version 1 --manifest-path $manifesto | ConvertFrom-Json).packages[0].version

# PawnIO 2.2.0 embutido no instalador: baixado do GitHub oficial e conferido pelo SHA-256.
$redist = "$PSScriptRoot\redist"
New-Item -ItemType Directory -Force $redist | Out-Null
$pawnio = "$redist\PawnIO_setup.exe"
$hashPawnIO = '1f519a22e47187f70a1379a48ca604981c4fcf694f4e65b734aaa74a9fba3032'
if (-not (Test-Path $pawnio) -or (Get-FileHash $pawnio -Algorithm SHA256).Hash -ne $hashPawnIO) {
    Invoke-WebRequest 'https://github.com/namazso/PawnIO.Setup/releases/download/2.2.0/PawnIO_setup.exe' -OutFile $pawnio
}
if ((Get-FileHash $pawnio -Algorithm SHA256).Hash -ne $hashPawnIO) {
    Remove-Item $pawnio
    throw 'O PawnIO_setup.exe baixado não confere com o SHA-256 esperado.'
}
# A licença GPL do PawnIO vai junto, porque o arquivo dele passa a ser distribuído pelo Vigia.
Invoke-WebRequest 'https://raw.githubusercontent.com/namazso/PawnIO/master/COPYING' -OutFile "$redist\PawnIO-GPL.txt"

$iscc = "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe" |
    Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw 'Inno Setup não encontrado. Instale com: winget install JRSoftware.InnoSetup' }
& $iscc /Qp "/DVersao=$versao" "/DExe=$destino\release\vigia.exe" "/O$raiz" "$PSScriptRoot\vigia.iss"
if ($LASTEXITCODE) { throw 'A montagem do instalador falhou.' }
Write-Host "Pronto: $raiz\Vigia-$versao-instalador.exe"

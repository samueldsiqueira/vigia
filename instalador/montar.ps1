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

# PawnIO 2.2.0 embutido no instalador: o arquivo fica guardado em instalador\redist,
# junto com a licença GPL dele, e aqui só é conferido pelo SHA-256, sem baixar nada.
$pawnio = "$PSScriptRoot\redist\PawnIO_setup.exe"
$hashPawnIO = '1f519a22e47187f70a1379a48ca604981c4fcf694f4e65b734aaa74a9fba3032'
if (-not (Test-Path $pawnio)) { throw "Não achei $pawnio. Ele vem com o repositório; baixe o repositório de novo." }
if ((Get-FileHash $pawnio -Algorithm SHA256).Hash -ne $hashPawnIO) {
    throw 'O PawnIO_setup.exe guardado não confere com o SHA-256 esperado.'
}

$iscc = "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe" |
    Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw 'Inno Setup não encontrado. Instale com: winget install JRSoftware.InnoSetup' }
& $iscc /Qp "/DVersao=$versao" "/DExe=$destino\release\vigia.exe" "/O$raiz" "$PSScriptRoot\vigia.iss"
if ($LASTEXITCODE) { throw 'A montagem do instalador falhou.' }
Write-Host "Pronto: $raiz\Vigia-$versao-instalador.exe"

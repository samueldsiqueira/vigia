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

$iscc = "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe" |
    Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw 'Inno Setup não encontrado. Instale com: winget install JRSoftware.InnoSetup' }
& $iscc /Qp "/DVersao=$versao" "/DExe=$destino\release\vigia.exe" "/O$raiz" "$PSScriptRoot\vigia.iss"
if ($LASTEXITCODE) { throw 'A montagem do instalador falhou.' }
Write-Host "Pronto: $raiz\Vigia-$versao-instalador.exe"

# Vigia

Monitor leve para Windows que ajuda a descobrir por que um PC desliga sozinho.

Ele registra uso, consumo e temperatura do processador e da placa de vídeo quando algo
sobe rápido ou quando a CPU está quente. Cada linha é forçada para o disco na hora, para
que as últimas leituras sobrevivam a uma queda de energia.

![Painel do Vigia mostrando uma subida registrada](docs/painel.png)

## O que ele faz

- **Fica no ícone perto do relógio**, sem janela aberta. Dois cliques abrem o painel.
- **Painel ao vivo** com os últimos 5 minutos. Passe o mouse para ver cada segundo.
- **Widget sempre à frente**, opcional: você escolhe entre temperatura, uso e consumo.
- **Lista de subidas** gravadas. Clique em uma para rever os gráficos daquele momento.
- **Destaca as subidas interrompidas**: se o registro parou no meio, o PC pode ter caído ali.
- **Gasta pouco**: nos testes, cerca de 0,2% da CPU e 23 MB de memória.

É escrito em Rust, sem nenhuma dependência de terceiros no `Cargo.toml`.

## Requisitos

| Item | Observação |
|---|---|
| Windows 10 (17763) ou 11, 64 bits | Testado só no Windows 11 |
| Processador Intel | Em AMD, a temperatura da CPU não é lida |
| Placa NVIDIA com driver | Sem ela, os gráficos da GPU ficam sem leitura |
| [PawnIO](https://pawnio.eu) | Driver usado só para a temperatura da CPU; o instalador cuida dele |
| [Rust](https://rustup.rs) e Build Tools do Visual Studio | Só para compilar |

> Testado em um único PC (i5-9400F e GTX 1060). Em outros, algum sensor pode faltar; os
> demais continuam sendo registrados.

## Instalação

Baixe o `Vigia-<versão>-instalador.exe` na
[página de downloads](https://github.com/samueldsiqueira/vigia/releases/latest) e abra-o. O
Windows pode avisar que o aplicativo não é reconhecido, porque ele não tem assinatura digital.

### Compilando você mesmo

Na pasta do projeto, compile:

```powershell
cargo build --release
```

Depois instale. O Windows vai pedir permissão de administrador:

```powershell
Start-Process powershell -Verb RunAs -ArgumentList "-NoProfile -ExecutionPolicy Bypass -File `"$PWD\instalar.ps1`""
```

O [instalador](instalar.ps1):

1. baixa o PawnIO 2.2.0 do GitHub oficial, se ainda não estiver instalado, confere o
   SHA-256 e abre a instalação dele;
2. copia o Vigia para `C:\Program Files\Vigia`;
3. cria a tarefa **Vigia** no Agendador, para iniciar com o Windows.

Para atualizar, compile e rode o instalador de novo. O log é mantido.

### Instalador para outros PCs

Com o [Inno Setup](https://jrsoftware.org/isinfo.php) 6.5 ou mais novo instalado:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File instalador\montar.ps1
```

Isso gera `Vigia-<versão>-instalador.exe`, que não exige Rust nem Visual C++ em quem recebe.
Ele faz o mesmo que o `instalar.ps1`, cria um atalho no Menu Iniciar e aparece em
**Aplicativos instalados**. O PawnIO 2.2.0 vem embutido nele: o instalador do PawnIO fica
guardado em `instalador\redist`, e o `montar.ps1` só confere o SHA-256 dele, sem baixar nada.
Quem recebe não precisa de internet nem vê outra janela, porque o PawnIO é instalado em
silêncio junto com o Vigia. Em processadores que não são Intel, pula o PawnIO. A conta do
Windows em que ele é instalado precisa ser de administrador.

Se o linker falhar com `LNK1104` porque o caminho da pasta é longo demais, defina uma pasta
curta para a compilação antes de montar:

```powershell
$env:CARGO_TARGET_DIR = 'C:\vt'
powershell -NoProfile -ExecutionPolicy Bypass -File instalador\montar.ps1
```

## Uso

Dois cliques no termômetro perto do relógio abrem o painel. Se ele não aparecer, veja na
setinha **^**. O botão direito mostra as opções de ligar o widget, abrir o log e fechar o
monitor. Fechar a janela do painel não para o monitoramento.

### Widget

No menu do ícone, **Mostrar widget** liga e desliga uma janelinha que fica à frente das
outras. De início, mostra a temperatura e o uso da CPU e da GPU.

- Em **Widget mostra**, marque o que quer ver: temperatura, uso e consumo de cada uma. O
  tamanho se ajusta, e pelo menos um item fica sempre marcado.
- Arraste para mudar de lugar. A posição e a escolha são lembradas, e ele volta sozinho com o
  Windows.
- Dois cliques abrem o painel; o botão direito mostra o mesmo menu do ícone.
- A temperatura muda de cor conforme sobe:

  | Cor | CPU | GPU |
  |---|---|---|
  | Verde | até 59 °C | até 59 °C |
  | Amarelo | 60 a 74 °C | 60 a 69 °C |
  | Laranja | 75 a 84 °C | 70 a 79 °C |
  | Fundo vermelho | 85 °C ou mais | 80 °C ou mais |


- Em jogos, use o modo **janela sem bordas**. Em tela cheia exclusiva, o jogo cobre o widget.

### Quando ele grava

| Situação | Limite |
|---|---|
| Uso da CPU | sobe 40 pontos em 10 s |
| Consumo da CPU | sobe 20 W em 10 s |
| Consumo da GPU | sobe 40 W em 10 s |
| Temperatura da CPU | sobe 15 °C em 60 s |
| Temperatura da GPU | sobe 8 °C em 60 s |
| CPU quente | a partir de 80 °C, uma linha a cada 10 s |

Uma subida precisa durar 2 segundos para contar. A partir daí, ele grava os segundos
anteriores e uma linha por segundo até estabilizar. Os limites são constantes no começo de
[`src/detector.rs`](src/detector.rs).

### O log

Fica em `C:\Program Files\Vigia\vigia.log`. Ao passar de 5 MB, vira `vigia.antigo.log` e um
novo começa.

```text
--- subida rápida: consumo da CPU
              1 s antes | CPU  99%  56W  87°C | GPU   3%  34W  57°C
2026-12-26 22:45:38 | CPU  97%  63W  92°C | GPU   1%  34W  56°C
--- estabilizou
```

As três colunas de cada lado são uso, consumo e temperatura. Um `-` indica sensor sem
leitura.

### Depois de uma queda

Olhe as últimas linhas antes do novo `=== vigia iniciado`:

- **CPU perto do limite** (100 °C em muitos modelos Intel): suspeite do cooler, da pasta
  térmica ou de poeira.
- **Carga alta com temperatura normal**: a fonte passa a ser mais suspeita.
- **Nada perto do horário**: a queda não veio de um salto de carga nem de CPU quente.

São pistas, não prova. O Visualizador de Eventos do Windows (evento 41, Kernel-Power) ajuda a
confirmar o horário.

## Segurança

- **Roda como administrador**, porque o PawnIO só aceita programas assim. Por isso é
  instalado em `Program Files`, onde programas comuns não conseguem trocar o executável.
- **Só lê sensores.** O módulo do PawnIO também permite alterar alguns ajustes do
  processador, mas o Vigia nunca chama essa função.
- **Não usa a internet.** Só o `instalar.ps1` baixa o PawnIO; o instalador `.exe` já o traz
  embutido.
- **O executável não tem assinatura digital**, então o Windows pode mostrar um aviso.
- Alguns antitrapaças de jogos podem não aceitar drivers desse tipo.

## Como funciona

| Arquivo | Papel |
|---|---|
| [`src/main.rs`](src/main.rs) | Laço de 1 segundo e gravação do log |
| [`src/sensores.rs`](src/sensores.rs) | Leitura dos sensores |
| [`src/detector.rs`](src/detector.rs) | Decide o que é uma subida rápida |
| [`src/registro.rs`](src/registro.rs) | Lê o log de volta para o painel |
| [`src/painel.rs`](src/painel.rs) | Janela e gráficos (GDI e GDI+) |
| [`src/widget.rs`](src/widget.rs) | Janelinha sempre à frente |
| [`src/bandeja.rs`](src/bandeja.rs) | Ícone perto do relógio |

De onde vem cada leitura:

- **Uso da CPU:** `GetSystemTimes`.
- **Consumo da CPU:** contador `Energy Meter` do Windows (RAPL).
- **Temperatura da CPU:** registros `IA32_PACKAGE_THERM_STATUS` e `IA32_TEMPERATURE_TARGET`,
  pelo PawnIO.
- **GPU:** NVML, que vem com o driver da NVIDIA.

### Desenvolvimento

```powershell
cargo test
```

O perfil `teste` gera uma versão que roda ao lado da instalada, sem conflito:

```powershell
cargo build --profile teste
```

Se o linker falhar com `LNK1104`, o caminho da pasta pode ser longo demais: use um mais
curto ou defina `CARGO_TARGET_DIR`.

## Desinstalar

Se usou o instalador `.exe`, remova o Vigia em **Aplicativos instalados**. Ele pergunta se deve
apagar também o log.

Se usou o `instalar.ps1`, abra um PowerShell como administrador. O último comando apaga também
o log:

```powershell
Stop-Process -Name vigia
Unregister-ScheduledTask Vigia
Remove-Item 'C:\Program Files\Vigia' -Recurse
```

O PawnIO é removido à parte, em **Aplicativos instalados**. Outros programas de monitoramento
também podem usá-lo.

## Licença

[MIT](LICENSE). O módulo `modulos/IntelMSR.bin` é de namazso e segue a LGPL 2.1 ou
posterior: veja [modulos/README.md](modulos/README.md).
O instalador do [PawnIO](https://github.com/namazso/PawnIO), guardado em `instalador/redist` e
levado junto pelo instalador `.exe`, segue a GPL 2 ou posterior: veja
[instalador/redist/PawnIO-GPL.txt](instalador/redist/PawnIO-GPL.txt). Depois de instalada, a
licença fica em `licencas\PawnIO-GPL.txt`, na pasta do Vigia.

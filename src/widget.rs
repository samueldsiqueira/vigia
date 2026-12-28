//! Janelinha sempre à frente com as leituras escolhidas no menu. Só redesenha quando um número muda.

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicIsize, Ordering};

use crate::bandeja::{self, ClasseJanela, Handle, WM_ICONE, WM_LBUTTONDBLCLK, WM_RBUTTONUP};
use crate::painel::{self, *};
use crate::sensores::wide;

#[link(name = "user32")]
extern "system" {
    fn DestroyWindow(j: Handle) -> i32;
    fn GetWindowRect(j: Handle, r: *mut Ret) -> i32;
    fn GetCursorPos(p: *mut [i32; 2]) -> i32;
    fn SetCapture(j: Handle) -> Handle;
    fn ReleaseCapture() -> i32;
    fn MonitorFromRect(r: *const Ret, flags: u32) -> Handle;
    fn GetMonitorInfoW(m: Handle, info: *mut InfoMonitor) -> i32;
    fn SystemParametersInfoW(acao: u32, p: u32, dados: *mut Ret, aviso: u32) -> i32;
}

const WM_DISPLAYCHANGE: u32 = 0x7E;
const WM_LBUTTONUP: u32 = 0x202;
const WS_POPUP: u32 = 0x8000_0000;
/// Sempre à frente, fora da barra de tarefas e sem roubar o foco do jogo.
const WS_EX: u32 = 0x8 | 0x80 | 0x0800_0000;
const NA_FRENTE: Handle = -1isize as Handle;
const SEM_TAMANHO: u32 = 0x1;
const SEM_MOVER: u32 = 0x2;
const SEM_ATIVAR: u32 = 0x10;

const MARGEM: i32 = 12;
const BORDA: i32 = 5;
const NOME: i32 = 30;
const COLUNA: i32 = 62;
const VAO: i32 = 8;
const LINHA: i32 = 25;

/// O que aparece: um bit para cada item de `METRICAS`. De início, temperatura e uso.
const PADRAO: u8 = 0b011_011;

const FRIA: u32 = 0x4CC38A;
const MORNA: u32 = 0xFFD43B;
const ALTA: u32 = 0xFF8A1F;
const QUENTE: u32 = 0xD92D20;
/// Em °C, onde começam o amarelo, o laranja e o vermelho: CPU e GPU.
const FAIXAS: [[i32; 3]; 2] = [[60, 75, 85], [60, 70, 80]];

fn cor_da_temperatura(t: i32, [morna, alta, quente]: [i32; 3]) -> u32 {
    match t {
        _ if t >= quente => QUENTE,
        _ if t >= alta => ALTA,
        _ if t >= morna => MORNA,
        _ => FRIA,
    }
}

#[repr(C)]
struct InfoMonitor {
    tamanho: u32,
    tela: Ret,
    livre: Ret,
    flags: u32,
}

static JANELA: AtomicIsize = AtomicIsize::new(0);

struct Widget {
    janela: Handle,
    /// Janela do ícone, que cuida do menu e do painel.
    bandeja: Handle,
    /// Guarda a posição, a escolha e se o widget estava aberto.
    arquivo: PathBuf,
    escolha: u8,
    dpi: i32,
    /// Texto normal e número.
    fontes: [Handle; 2],
    /// Onde o mouse segurou a janela, enquanto ela é arrastada.
    agarrado: Option<[i32; 2]>,
    /// Valores que estão na tela, na ordem de `METRICAS`.
    mostrado: Valores,
}

thread_local! {
    static WIDGET: RefCell<Option<Widget>> = const { RefCell::new(None) };
}

/// Chamado pelo monitor a cada segundo, depois do painel.
pub fn atualizar() {
    let janela = JANELA.load(Ordering::Relaxed);
    if janela != 0 {
        unsafe { PostMessageW(janela as Handle, WM_AMOSTRA, 0, 0) };
    }
}

pub fn aberto() -> bool {
    JANELA.load(Ordering::Relaxed) != 0
}

/// Mostra ou esconde, e lembra da escolha para o próximo início.
pub unsafe fn alternar(instancia: Handle, bandeja: Handle, log: &Path) {
    if aberto() {
        com_widget(|w| w.guardar(false));
        DestroyWindow(JANELA.load(Ordering::Relaxed) as Handle);
    } else {
        abrir(instancia, bandeja, log);
        com_widget(|w| w.guardar(true));
    }
}

/// Itens de `METRICAS` à mostra, um por bit. Fechado, nenhum.
pub fn escolha() -> u8 {
    com_widget(|w| w.escolha).unwrap_or(0)
}

/// Põe ou tira um item de `METRICAS`. O último não sai: sobraria uma janela vazia.
pub unsafe fn trocar(item: usize) {
    let Some((janela, dpi, nova)) = com_widget(|w| (w.janela, w.dpi, w.escolha ^ 1 << item)) else {
        return;
    };
    if nova == 0 {
        return;
    }
    com_widget(|w| {
        w.escolha = nova;
        w.mostrado = valores(nova);
    });
    // Cresce para o lado de dentro da tela, sem sair do canto em que está.
    let (mut r, m) = (Ret::default(), monitor(janela));
    GetWindowRect(janela, &mut r);
    let [l, a] = tamanho(nova, dpi);
    let x = if r.esq + r.dir > m.esq + m.dir { r.dir - l } else { r.esq };
    let y = if r.topo + r.base > m.topo + m.base { r.base - a } else { r.topo };
    SetWindowPos(janela, NA_FRENTE, x, y, l, a, SEM_ATIVAR);
    manter_visivel(janela);
    InvalidateRect(janela, null(), 0);
    com_widget(|w| w.guardar(true));
}

/// Reabre no início do Windows, se estava aberto da última vez.
pub unsafe fn restaurar(instancia: Handle, bandeja: Handle, log: &Path) {
    if ler_estado(&arquivo(log)).is_some_and(|e| e.aberto) {
        abrir(instancia, bandeja, log);
    }
}

fn arquivo(log: &Path) -> PathBuf {
    log.with_file_name("widget.txt")
}

#[derive(Debug, PartialEq)]
struct Estado {
    aberto: bool,
    x: i32,
    y: i32,
    escolha: u8,
}

fn ler_estado(arquivo: &Path) -> Option<Estado> {
    interpretar(&fs::read_to_string(arquivo).ok()?)
}

/// `aberto 1700 40 27` ou `fechado 1700 40 27`. A primeira versão não gravava a escolha.
fn interpretar(texto: &str) -> Option<Estado> {
    let mut partes = texto.split_whitespace();
    let aberto = match partes.next()? {
        "aberto" => true,
        "fechado" => false,
        _ => return None,
    };
    let (x, y) = (partes.next()?.parse().ok()?, partes.next()?.parse().ok()?);
    let escolha = partes.next().and_then(|e| e.parse().ok()).filter(|e| (1..64).contains(e));
    Some(Estado { aberto, x, y, escolha: escolha.unwrap_or(PADRAO) })
}

/// Linhas (CPU, GPU) e colunas (temperatura, uso, consumo) com algo escolhido.
fn grade(escolha: u8) -> (Vec<usize>, Vec<usize>) {
    let tem = |i: usize| escolha >> i & 1 != 0;
    let linhas = (0..2).filter(|l| (0..3).any(|c| tem(l * 3 + c))).collect();
    let colunas = (0..3).filter(|c| tem(*c) || tem(3 + c)).collect();
    (linhas, colunas)
}

fn tamanho(escolha: u8, dpi: i32) -> [i32; 2] {
    let (linhas, colunas) = grade(escolha);
    let largura = 2 * MARGEM + NOME - VAO + (COLUNA + VAO) * colunas.len() as i32;
    let altura = 2 * BORDA + LINHA * linhas.len() as i32;
    [largura * dpi / 96, altura * dpi / 96]
}

/// Tela onde a janela está, ou a mais próxima.
unsafe fn monitor(janela: Handle) -> Ret {
    let mut r = Ret::default();
    GetWindowRect(janela, &mut r);
    let mut info: InfoMonitor = std::mem::zeroed();
    info.tamanho = std::mem::size_of::<InfoMonitor>() as u32;
    GetMonitorInfoW(MonitorFromRect(&r, 2), &mut info);
    info.tela
}

/// Canto superior direito da tela principal.
unsafe fn canto(largura: i32) -> [i32; 2] {
    let mut r = Ret::default();
    SystemParametersInfoW(0x30, 0, &mut r, 0); // SPI_GETWORKAREA
    [r.dir - largura - 16, r.topo + 16]
}

/// Traz para dentro da tela o que ficou fora, por exemplo ao desligar um monitor.
unsafe fn manter_visivel(janela: Handle) {
    let (mut r, m) = (Ret::default(), monitor(janela));
    GetWindowRect(janela, &mut r);
    let x = r.esq.min(m.dir - (r.dir - r.esq)).max(m.esq);
    let y = r.topo.min(m.base - (r.base - r.topo)).max(m.topo);
    if (x, y) != (r.esq, r.topo) {
        SetWindowPos(janela, NA_FRENTE, x, y, 0, 0, SEM_TAMANHO | SEM_ATIVAR);
    }
}

unsafe fn abrir(instancia: Handle, bandeja: Handle, log: &Path) {
    let arquivo = arquivo(log);
    let nome = wide("VigiaWidget");
    let classe = ClasseJanela {
        estilo: 8, // avisa cliques duplos
        proc: tratar,
        extra_classe: 0,
        extra_janela: 0,
        instancia,
        icone: null_mut(),
        cursor: LoadCursorW(null_mut(), 32512),
        fundo: null_mut(),
        menu: null(),
        nome: nome.as_ptr(),
    };
    RegisterClassW(&classe); // falha inofensiva se já registrada
    let ([x, y], escolha) = match ler_estado(&arquivo) {
        Some(e) => ([e.x, e.y], e.escolha),
        None => (canto(tamanho(PADRAO, GetDpiForSystem() as i32)[0]), PADRAO),
    };
    let [l, a] = tamanho(escolha, 96);
    #[rustfmt::skip]
    let janela = CreateWindowExW(WS_EX, nome.as_ptr(), nome.as_ptr(), WS_POPUP,
        x, y, l, a, null_mut(), null_mut(), instancia, null_mut());
    if janela.is_null() {
        return;
    }
    let redondo = 2;
    DwmSetWindowAttribute(janela, 33, &redondo, 4); // o Windows 10 ignora
    let mut w = Widget {
        janela,
        bandeja,
        arquivo,
        escolha,
        dpi: 0,
        fontes: [null_mut(); 2],
        agarrado: None,
        mostrado: valores(escolha),
    };
    let dpi = GetDpiForWindow(janela) as i32;
    w.usar_dpi(dpi);
    WIDGET.with(|c| *c.borrow_mut() = Some(w));
    JANELA.store(janela as isize, Ordering::Relaxed);
    let [l, a] = tamanho(escolha, dpi);
    SetWindowPos(janela, NA_FRENTE, 0, 0, l, a, SEM_MOVER | SEM_ATIVAR);
    manter_visivel(janela);
    ShowWindow(janela, 4); // sem ativar
}

type Valores = [Option<i32>; 6];

/// Só os escolhidos: mudanças no que não aparece não fazem redesenhar.
fn valores(escolha: u8) -> Valores {
    let a = painel::ultima().unwrap_or_default();
    std::array::from_fn(|i| {
        let valor = (METRICAS[i].campo)(&a).filter(|_| escolha >> i & 1 != 0);
        valor.map(|v| v.round() as i32)
    })
}

fn com_widget<T>(f: impl FnOnce(&mut Widget) -> T) -> Option<T> {
    // Mensagens que chegam durante outra (reentrada) são ignoradas.
    WIDGET.with(|c| c.try_borrow_mut().ok()?.as_mut().map(f))
}

unsafe extern "system" fn tratar(janela: Handle, msg: u32, w: usize, l: isize) -> isize {
    match msg {
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let mut pintura: Pintura = std::mem::zeroed();
            let dc = BeginPaint(janela, &mut pintura);
            com_widget(|w| w.pintar(dc));
            EndPaint(janela, &pintura);
        }
        WM_AMOSTRA => {
            com_widget(|w| {
                let novo = valores(w.escolha);
                if novo != w.mostrado {
                    w.mostrado = novo;
                    InvalidateRect(janela, null(), 0);
                }
            });
            // Outra janela "sempre à frente" pode ter passado por cima. Com o nosso menu
            // aberto, não: o widget o cobriria.
            if !bandeja::menu_aberto() {
                let flags = SEM_MOVER | SEM_TAMANHO | SEM_ATIVAR;
                SetWindowPos(janela, NA_FRENTE, 0, 0, 0, 0, flags);
            }
        }
        WM_LBUTTONDOWN => {
            let (mut p, mut r) = ([0; 2], Ret::default());
            GetCursorPos(&mut p);
            GetWindowRect(janela, &mut r);
            com_widget(|w| w.agarrado = Some([p[0] - r.esq, p[1] - r.topo]));
            SetCapture(janela);
        }
        WM_MOUSEMOVE if w & 1 != 0 => {
            // Move fora do `com_widget`: trocar de monitor manda WM_DPICHANGED no meio.
            if let Some([dx, dy]) = com_widget(|w| w.agarrado).flatten() {
                let mut p = [0; 2];
                GetCursorPos(&mut p);
                let flags = SEM_TAMANHO | SEM_ATIVAR;
                SetWindowPos(janela, NA_FRENTE, p[0] - dx, p[1] - dy, 0, 0, flags);
            }
        }
        WM_LBUTTONUP => {
            ReleaseCapture();
            com_widget(|w| {
                if w.agarrado.take().is_some() {
                    w.guardar(true);
                }
            });
        }
        // O ícone já sabe abrir o painel e o menu.
        WM_LBUTTONDBLCLK | WM_RBUTTONUP => {
            if let Some(bandeja) = com_widget(|w| w.bandeja) {
                PostMessageW(bandeja, WM_ICONE, 0, msg as isize);
            }
        }
        WM_DISPLAYCHANGE => manter_visivel(janela),
        WM_DPICHANGED => {
            let (dpi, r) = ((w & 0xffff) as i32, *(l as *const Ret));
            let novo = com_widget(|w| {
                w.usar_dpi(dpi);
                tamanho(w.escolha, dpi)
            });
            if let Some([l, a]) = novo {
                SetWindowPos(janela, NA_FRENTE, r.esq, r.topo, l, a, SEM_ATIVAR);
                InvalidateRect(janela, null(), 0);
            }
        }
        WM_DESTROY => {
            JANELA.store(0, Ordering::Relaxed);
            WIDGET.with(|c| drop(c.borrow_mut().take()));
        }
        _ => return DefWindowProcW(janela, msg, w, l),
    }
    0
}

impl Drop for Widget {
    fn drop(&mut self) {
        for f in self.fontes {
            unsafe { DeleteObject(f) };
        }
    }
}

impl Widget {
    fn px(&self, v: i32) -> i32 {
        v * self.dpi / 96
    }

    unsafe fn usar_dpi(&mut self, dpi: i32) {
        self.dpi = dpi;
        for (i, (altura, peso)) in [(13, 400), (18, 600)].into_iter().enumerate() {
            DeleteObject(self.fontes[i]);
            self.fontes[i] = criar_fonte(self.px(altura), peso);
        }
    }

    fn guardar(&self, aberto: bool) {
        let mut r = Ret::default();
        unsafe { GetWindowRect(self.janela, &mut r) };
        let estado = if aberto { "aberto" } else { "fechado" };
        // Sem conseguir gravar, só se perdem a posição e a escolha.
        let texto = format!("{estado} {} {} {}\r\n", r.esq, r.topo, self.escolha);
        let _ = fs::write(&self.arquivo, texto);
    }

    unsafe fn pintar(&self, tela: Handle) {
        let mut r = Ret::default();
        GetClientRect(self.janela, &mut r);
        fora_da_tela(tela, r, |dc| {
            preencher(dc, r, CARTAO);
            let (linhas, colunas) = grade(self.escolha);
            for (nl, linha) in linhas.into_iter().enumerate() {
                let topo = BORDA + nl as i32 * LINHA;
                let (topo, base) = (self.px(topo), self.px(topo + LINHA));
                let nome = Ret { esq: self.px(MARGEM), topo, dir: self.px(MARGEM + NOME), base };
                escrever(dc, ["CPU", "GPU"][linha], nome, self.fontes[0], TEXTO_2, 0);
                for (nc, coluna) in colunas.iter().enumerate() {
                    let i = linha * 3 + coluna;
                    if self.escolha >> i & 1 == 0 {
                        continue;
                    }
                    let esq = MARGEM + NOME + nc as i32 * (COLUNA + VAO);
                    let lugar = Ret { esq: self.px(esq), topo, dir: self.px(esq + COLUNA), base };
                    let valor = self.mostrado[i];
                    let numero = valor.map_or("–".into(), |v| format!("{v}{}", METRICAS[i].unidade));
                    let cor = match valor {
                        Some(t) if *coluna == 0 => cor_da_temperatura(t, FAIXAS[linha]),
                        _ => TEXTO,
                    };
                    let cor = if cor == QUENTE {
                        // Fundo cheio: dá para notar sem olhar direto para o widget.
                        let fresta = self.px(1);
                        let fundo = Ret {
                            esq: lugar.esq,
                            topo: topo + fresta,
                            dir: lugar.dir + self.px(5),
                            base: base - fresta,
                        };
                        arredondado(dc, fundo, QUENTE, self.px(8));
                        0xFFFFFF
                    } else {
                        cor
                    };
                    escrever(dc, &numero, lugar, self.fontes[1], cor, DT_DIREITA);
                }
            }
        });
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn le_o_estado_guardado_e_recusa_o_que_nao_entende() {
        let estado = |aberto, x, y, escolha| Some(Estado { aberto, x, y, escolha });
        // Um monitor à esquerda do principal tem coordenadas negativas.
        assert_eq!(interpretar("fechado -300 12 9\r\n"), estado(false, -300, 12, 9));
        // Sem escolha (primeira versão) ou com uma impossível, vale a padrão.
        for texto in ["aberto 1700 40", "aberto 1700 40 0", "aberto 1700 40 64"] {
            assert_eq!(interpretar(texto), estado(true, 1700, 40, PADRAO));
        }
        for ruim in ["", "aberto", "aberto 10", "aberto x y", "outro 1 2"] {
            assert_eq!(interpretar(ruim), None);
        }
    }

    #[test]
    fn cor_muda_no_comeco_de_cada_faixa() {
        let cores = |ts: [i32; 6], f| ts.map(|t| cor_da_temperatura(t, f));
        let esperado = [FRIA, MORNA, MORNA, ALTA, ALTA, QUENTE];
        assert_eq!(cores([59, 60, 74, 75, 84, 85], FAIXAS[0]), esperado);
        assert_eq!(cores([59, 60, 69, 70, 79, 80], FAIXAS[1]), esperado);
    }

    #[test]
    fn tamanho_acompanha_a_escolha() {
        assert_eq!(tamanho(0b001_001, 96), [116, 60]); // as duas temperaturas
        assert_eq!(tamanho(0b000_010, 96), [116, 35]); // só o uso da CPU
        assert_eq!(tamanho(0b111_111, 96), [256, 60]);
        assert_eq!(grade(0b001_010), (vec![0, 1], vec![0, 1])); // itens em colunas diferentes
    }
}

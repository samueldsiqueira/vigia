//! Janelinha sempre à frente com as temperaturas. Só redesenha quando um número muda.

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicIsize, Ordering};

use crate::bandeja::{self, ClasseJanela, Handle, WM_ICONE, WM_LBUTTONDBLCLK, WM_RBUTTONUP};
use crate::detector::CPU_QUENTE;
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

const LARGURA: i32 = 116;
const ALTURA: i32 = 60;

static JANELA: AtomicIsize = AtomicIsize::new(0);

struct Widget {
    janela: Handle,
    /// Janela do ícone, que cuida do menu e do painel.
    bandeja: Handle,
    /// Guarda a posição e se o widget estava aberto.
    arquivo: PathBuf,
    dpi: i32,
    /// Texto normal e número.
    fontes: [Handle; 2],
    /// Onde o mouse segurou a janela, enquanto ela é arrastada.
    agarrado: Option<[i32; 2]>,
    /// Temperaturas da CPU e da GPU que estão na tela.
    mostrado: [Option<i32>; 2],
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

/// Reabre no início do Windows, se estava aberto da última vez.
pub unsafe fn restaurar(instancia: Handle, bandeja: Handle, log: &Path) {
    if ler_estado(&arquivo(log)).is_some_and(|e| e.0) {
        abrir(instancia, bandeja, log);
    }
}

fn arquivo(log: &Path) -> PathBuf {
    log.with_file_name("widget.txt")
}

fn ler_estado(arquivo: &Path) -> Option<(bool, i32, i32)> {
    interpretar(&fs::read_to_string(arquivo).ok()?)
}

/// `aberto 1700 40` ou `fechado 1700 40`.
fn interpretar(texto: &str) -> Option<(bool, i32, i32)> {
    let mut partes = texto.split_whitespace();
    let aberto = match partes.next()? {
        "aberto" => true,
        "fechado" => false,
        _ => return None,
    };
    Some((aberto, partes.next()?.parse().ok()?, partes.next()?.parse().ok()?))
}

unsafe fn tamanho(janela: Handle) -> [i32; 2] {
    let s = GetDpiForWindow(janela) as i32;
    [LARGURA * s / 96, ALTURA * s / 96]
}

/// Canto superior direito da tela principal.
unsafe fn canto(largura: i32) -> [i32; 2] {
    let mut r = Ret::default();
    SystemParametersInfoW(0x30, 0, &mut r, 0); // SPI_GETWORKAREA
    [r.dir - largura - 16, r.topo + 16]
}

/// Traz de volta o widget que ficou fora da tela, por exemplo ao desligar um monitor.
unsafe fn manter_visivel(janela: Handle) {
    let mut r = Ret::default();
    GetWindowRect(janela, &mut r);
    if MonitorFromRect(&r, 0).is_null() {
        let [x, y] = canto(r.dir - r.esq);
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
    let [x, y] = match ler_estado(&arquivo) {
        Some((_, x, y)) => [x, y],
        None => canto(LARGURA * GetDpiForSystem() as i32 / 96),
    };
    #[rustfmt::skip]
    let janela = CreateWindowExW(WS_EX, nome.as_ptr(), nome.as_ptr(), WS_POPUP,
        x, y, LARGURA, ALTURA, null_mut(), null_mut(), instancia, null_mut());
    if janela.is_null() {
        return;
    }
    let redondo = 2;
    DwmSetWindowAttribute(janela, 33, &redondo, 4); // o Windows 10 ignora
    let mut w = Widget {
        janela,
        bandeja,
        arquivo,
        dpi: 0,
        fontes: [null_mut(); 2],
        agarrado: None,
        mostrado: temperaturas(),
    };
    w.usar_dpi(GetDpiForWindow(janela) as i32);
    WIDGET.with(|c| *c.borrow_mut() = Some(w));
    JANELA.store(janela as isize, Ordering::Relaxed);
    let [l, a] = tamanho(janela);
    SetWindowPos(janela, NA_FRENTE, 0, 0, l, a, SEM_MOVER | SEM_ATIVAR);
    manter_visivel(janela);
    ShowWindow(janela, 4); // sem ativar
}

fn temperaturas() -> [Option<i32>; 2] {
    let a = painel::ultima().unwrap_or_default();
    [a.cpu_temp, a.gpu_temp].map(|t| t.map(|t| t.round() as i32))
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
                let novo = temperaturas();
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
            com_widget(|p| p.usar_dpi((w & 0xffff) as i32));
            let r = *(l as *const Ret);
            let [l, a] = tamanho(janela);
            SetWindowPos(janela, NA_FRENTE, r.esq, r.topo, l, a, SEM_ATIVAR);
            InvalidateRect(janela, null(), 0);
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
        // Sem conseguir gravar, só se perde a posição.
        let _ = fs::write(&self.arquivo, format!("{estado} {} {}\r\n", r.esq, r.topo));
    }

    unsafe fn pintar(&self, tela: Handle) {
        let mut r = Ret::default();
        GetClientRect(self.janela, &mut r);
        fora_da_tela(tela, r, |dc| {
            preencher(dc, r, CARTAO);
            let (margem, borda) = (self.px(12), self.px(5));
            let altura = (r.base - 2 * borda) / 2;
            for (i, nome) in ["CPU", "GPU"].into_iter().enumerate() {
                let topo = borda + i as i32 * altura;
                let linha = Ret { esq: margem, topo, dir: r.dir - margem, base: topo + altura };
                let quente = self.mostrado[i].is_some_and(|t| t as f32 >= CPU_QUENTE);
                let numero = self.mostrado[i].map_or("–".into(), |t| format!("{t} °C"));
                escrever(dc, nome, linha, self.fontes[0], TEXTO_2, 0);
                let cor = if quente { AVISO } else { TEXTO };
                escrever(dc, &numero, linha, self.fontes[1], cor, DT_DIREITA);
            }
        });
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn le_o_estado_guardado_e_recusa_o_que_nao_entende() {
        assert_eq!(interpretar("aberto 1700 40\r\n"), Some((true, 1700, 40)));
        // Um monitor à esquerda do principal tem coordenadas negativas.
        assert_eq!(interpretar("fechado -300 12"), Some((false, -300, 12)));
        for ruim in ["", "aberto", "aberto 10", "aberto x y", "outro 1 2"] {
            assert_eq!(interpretar(ruim), None);
        }
    }
}

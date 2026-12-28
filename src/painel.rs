//! Janela com os gráficos ao vivo e as subidas do log. Só desenha enquanto está aberta.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::ffi::c_void;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::Mutex;

use crate::bandeja::{desenho, ClasseJanela, Handle};
use crate::detector::Amostra;
use crate::registro::{self, Fim, Subida};
use crate::sensores::wide;

const AO_VIVO: usize = 300; // amostras de 1 s guardadas para o gráfico ao vivo

static HISTORICO: Mutex<VecDeque<Amostra>> = Mutex::new(VecDeque::new());
/// Janela aberta, ou 0. É o que evita qualquer trabalho com o painel fechado.
static JANELA: AtomicIsize = AtomicIsize::new(0);

/// Chamado pelo monitor a cada segundo. `log_mudou` pede para reler a lista de subidas.
pub fn publicar(a: Amostra, log_mudou: bool) {
    {
        let mut h = HISTORICO.lock().unwrap();
        if h.len() == AO_VIVO {
            h.pop_front();
        }
        h.push_back(a);
    }
    let janela = JANELA.load(Ordering::Relaxed);
    if janela != 0 {
        unsafe { PostMessageW(janela as Handle, WM_AMOSTRA, log_mudou as usize, 0) };
    }
}

pub fn ultima() -> Option<Amostra> {
    HISTORICO.lock().unwrap().back().copied()
}

// ---------------------------------------------------------------- Windows

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Ret {
    pub esq: i32,
    pub topo: i32,
    pub dir: i32,
    pub base: i32,
}

#[repr(C)]
pub struct Pintura {
    hdc: Handle,
    apagar: i32,
    area: Ret,
    restaurar: i32,
    atualizar: i32,
    reservado: [u8; 32],
}

#[repr(C)]
struct InicioGdip {
    versao: u32,
    callback: *const c_void,
    sem_thread: i32,
    sem_codecs: i32,
}

#[repr(C)]
struct RastreioMouse {
    tamanho: u32,
    flags: u32,
    janela: Handle,
    tempo: u32,
}

#[link(name = "user32")]
#[rustfmt::skip]
extern "system" {
    pub fn PostMessageW(j: Handle, m: u32, w: usize, l: isize) -> i32;
    pub fn RegisterClassW(c: *const ClasseJanela) -> u16;
    pub fn CreateWindowExW(ex: u32, classe: *const u16, titulo: *const u16, estilo: u32,
        x: i32, y: i32, l: i32, a: i32, pai: Handle, menu: Handle, inst: Handle, p: *mut c_void) -> Handle;
    pub fn DefWindowProcW(j: Handle, m: u32, w: usize, l: isize) -> isize;
    pub fn ShowWindow(j: Handle, modo: i32) -> i32;
    fn SetForegroundWindow(j: Handle) -> i32;
    pub fn LoadCursorW(inst: Handle, nome: usize) -> Handle;
    pub fn GetClientRect(j: Handle, r: *mut Ret) -> i32;
    pub fn InvalidateRect(j: Handle, r: *const Ret, apagar: i32) -> i32;
    pub fn BeginPaint(j: Handle, p: *mut Pintura) -> Handle;
    pub fn EndPaint(j: Handle, p: *const Pintura) -> i32;
    fn DrawTextW(dc: Handle, t: *const u16, n: i32, r: *mut Ret, flags: u32) -> i32;
    fn FillRect(dc: Handle, r: *const Ret, pincel: Handle) -> i32;
    pub fn GetDpiForWindow(j: Handle) -> u32;
    pub fn GetDpiForSystem() -> u32;
    pub fn SetWindowPos(j: Handle, depois: Handle, x: i32, y: i32, l: i32, a: i32, flags: u32) -> i32;
    fn TrackMouseEvent(t: *mut RastreioMouse) -> i32;
}

#[link(name = "gdi32")]
#[rustfmt::skip]
extern "system" {
    fn CreateCompatibleDC(dc: Handle) -> Handle;
    fn CreateCompatibleBitmap(dc: Handle, l: i32, a: i32) -> Handle;
    fn SelectObject(dc: Handle, o: Handle) -> Handle;
    pub fn DeleteObject(o: Handle) -> i32;
    fn DeleteDC(dc: Handle) -> i32;
    fn BitBlt(d: Handle, x: i32, y: i32, l: i32, a: i32, o: Handle, ox: i32, oy: i32, rop: u32) -> i32;
    fn GetStockObject(i: i32) -> Handle;
    fn SetDCBrushColor(dc: Handle, cor: u32) -> u32;
    fn SetTextColor(dc: Handle, cor: u32) -> u32;
    fn SetBkMode(dc: Handle, modo: i32) -> i32;
    fn RoundRect(dc: Handle, e: i32, t: i32, d: i32, b: i32, l: i32, a: i32) -> i32;
    fn CreateFontW(a: i32, l: i32, esc: i32, ori: i32, peso: i32, it: u32, sub: u32, risc: u32,
        charset: u32, saida: u32, corte: u32, qualidade: u32, familia: u32, nome: *const u16) -> Handle;
}

#[link(name = "gdiplus")]
#[rustfmt::skip]
extern "system" {
    fn GdiplusStartup(token: *mut usize, i: *const InicioGdip, saida: *mut c_void) -> i32;
    fn GdiplusShutdown(token: usize);
    fn GdipCreateFromHDC(dc: Handle, g: *mut Handle) -> i32;
    fn GdipDeleteGraphics(g: Handle) -> i32;
    fn GdipSetSmoothingMode(g: Handle, modo: i32) -> i32;
    fn GdipCreatePen1(cor: u32, largura: f32, unidade: i32, p: *mut Handle) -> i32;
    fn GdipSetPenLineJoin(p: Handle, tipo: i32) -> i32;
    fn GdipDeletePen(p: Handle) -> i32;
    fn GdipDrawLines(g: Handle, p: Handle, pts: *const [f32; 2], n: i32) -> i32;
    fn GdipCreateSolidFill(cor: u32, b: *mut Handle) -> i32;
    fn GdipDeleteBrush(b: Handle) -> i32;
    fn GdipFillPolygon(g: Handle, b: Handle, pts: *const [f32; 2], n: i32, modo: i32) -> i32;
    fn GdipFillEllipse(g: Handle, b: Handle, x: f32, y: f32, l: f32, a: f32) -> i32;
}

#[link(name = "dwmapi")]
extern "system" {
    pub fn DwmSetWindowAttribute(j: Handle, atributo: u32, valor: *const i32, tamanho: u32) -> i32;
}

pub const WM_DESTROY: u32 = 0x02;
const WM_SIZE: u32 = 0x05;
pub const WM_PAINT: u32 = 0x0F;
pub const WM_ERASEBKGND: u32 = 0x14;
const WM_GETMINMAXINFO: u32 = 0x24;
const WM_KEYDOWN: u32 = 0x100;
pub const WM_MOUSEMOVE: u32 = 0x200;
pub const WM_LBUTTONDOWN: u32 = 0x201;
const WM_MOUSEWHEEL: u32 = 0x20A;
const WM_MOUSELEAVE: u32 = 0x2A3;
pub const WM_DPICHANGED: u32 = 0x2E0;
pub const WM_AMOSTRA: u32 = 0x8002;
const WS_OVERLAPPEDWINDOW: u32 = 0x00CF_0000;
const CW_USEDEFAULT: i32 = i32::MIN;
const DT_CENTRO: u32 = 1;
pub const DT_DIREITA: u32 = 2;
const DT_BASE: u32 = 4 | 0x20 | 0x800 | 0x8000; // vcenter, uma linha, sem prefixo, reticências

// ---------------------------------------------------------------- Aparência

const FUNDO: u32 = 0x0B0B0B;
pub const CARTAO: u32 = 0x191919;
const SELECAO: u32 = 0x303030;
const GRADE: u32 = 0x303030;
const EIXO: u32 = 0x474747;
pub const TEXTO: u32 = 0xEFEFEF;
pub const TEXTO_2: u32 = 0x9C9C9C;
const COR_CPU: u32 = 0x338CED;
const COR_GPU: u32 = 0xE76624;
pub const AVISO: u32 = 0xFBB315;

const LATERAL: i32 = 250;
const ITEM: i32 = 54;
const TOPO_LISTA: i32 = 46;

pub struct Metrica {
    pub titulo: &'static str,
    pub unidade: &'static str,
    pub campo: fn(&Amostra) -> Option<f32>,
    min: f32,
    max: f32,
    cor: u32,
}

/// CPU na linha de cima, GPU na de baixo. O widget grava a escolha por esta ordem.
#[rustfmt::skip]
pub static METRICAS: [Metrica; 6] = [
    Metrica { titulo: "Temperatura da CPU", unidade: " °C", campo: |a| a.cpu_temp, min: 20.0, max: 100.0, cor: COR_CPU },
    Metrica { titulo: "Uso da CPU", unidade: "%", campo: |a| a.cpu_uso, min: 0.0, max: 100.0, cor: COR_CPU },
    Metrica { titulo: "Consumo da CPU", unidade: " W", campo: |a| a.cpu_watts, min: 0.0, max: 100.0, cor: COR_CPU },
    Metrica { titulo: "Temperatura da GPU", unidade: " °C", campo: |a| a.gpu_temp, min: 20.0, max: 100.0, cor: COR_GPU },
    Metrica { titulo: "Uso da GPU", unidade: "%", campo: |a| a.gpu_uso, min: 0.0, max: 100.0, cor: COR_GPU },
    Metrica { titulo: "Consumo da GPU", unidade: " W", campo: |a| a.gpu_watts, min: 0.0, max: 160.0, cor: COR_GPU },
];

fn rgb(cor: u32) -> u32 {
    cor.swap_bytes() >> 8 // COLORREF é 0x00BBGGRR
}

pub unsafe fn criar_fonte(altura: i32, peso: i32) -> Handle {
    let nome = wide("Segoe UI");
    CreateFontW(-altura, 0, 0, 0, peso, 0, 0, 0, 1, 0, 0, 5, 0, nome.as_ptr())
}

pub unsafe fn escrever(dc: Handle, t: &str, mut r: Ret, fonte: Handle, cor: u32, alinhar: u32) {
    SelectObject(dc, fonte);
    SetTextColor(dc, rgb(cor));
    let t: Vec<u16> = t.encode_utf16().collect();
    DrawTextW(dc, t.as_ptr(), t.len() as i32, &mut r, DT_BASE | alinhar);
}

pub unsafe fn preencher(dc: Handle, r: Ret, cor: u32) {
    SetDCBrushColor(dc, rgb(cor));
    FillRect(dc, &r, GetStockObject(18)); // DC_BRUSH
}

pub unsafe fn arredondado(dc: Handle, r: Ret, cor: u32, raio: i32) {
    SetDCBrushColor(dc, rgb(cor));
    SelectObject(dc, GetStockObject(18)); // DC_BRUSH
    SelectObject(dc, GetStockObject(8)); // NULL_PEN
    RoundRect(dc, r.esq, r.topo, r.dir, r.base, raio, raio);
}

/// Desenha fora da tela e copia de uma vez, para não piscar.
pub unsafe fn fora_da_tela(tela: Handle, r: Ret, desenhar: impl FnOnce(Handle)) {
    let dc = CreateCompatibleDC(tela);
    let imagem = CreateCompatibleBitmap(tela, r.dir, r.base);
    // 13 é a fonte padrão: serve só para soltar as nossas no fim.
    let (antiga, fonte) = (SelectObject(dc, imagem), GetStockObject(13));
    SetBkMode(dc, 1);
    desenhar(dc);
    BitBlt(tela, 0, 0, r.dir, r.base, dc, 0, 0, 0x00CC_0020);
    SelectObject(dc, fonte);
    SelectObject(dc, antiga);
    DeleteObject(imagem);
    DeleteDC(dc);
}

struct Painel {
    janela: Handle,
    log: PathBuf,
    dpi: i32,
    gdip: usize,
    /// Texto normal, em destaque e número grande.
    fontes: [Handle; 3],
    subidas: Vec<Subida>,
    /// Início da subida escolhida; `None` é o ao vivo.
    escolhida: Option<String>,
    rolagem: i32,
    /// Ponto sob o mouse, contado a partir do primeiro da série.
    foco: Option<usize>,
}

thread_local! {
    static PAINEL: RefCell<Option<Painel>> = const { RefCell::new(None) };
}

/// Abre o painel, ou traz para a frente se já estiver aberto.
pub unsafe fn abrir(instancia: Handle, log: PathBuf) {
    let aberta = JANELA.load(Ordering::Relaxed) as Handle;
    if !aberta.is_null() {
        ShowWindow(aberta, 9); // SW_RESTORE
        SetForegroundWindow(aberta);
        return;
    }
    let nome = wide("VigiaPainel");
    let classe = ClasseJanela {
        estilo: 3, // redesenha ao mudar de tamanho
        proc: tratar,
        extra_classe: 0,
        extra_janela: 0,
        instancia,
        icone: desenho(),
        cursor: LoadCursorW(null_mut(), 32512),
        fundo: null_mut(),
        menu: null(),
        nome: nome.as_ptr(),
    };
    RegisterClassW(&classe); // falha inofensiva se já registrada
    let s = GetDpiForSystem() as i32;
    #[rustfmt::skip]
    let janela = CreateWindowExW(0, nome.as_ptr(), wide("Vigia").as_ptr(), WS_OVERLAPPEDWINDOW,
        CW_USEDEFAULT, CW_USEDEFAULT, 1060 * s / 96, 660 * s / 96,
        null_mut(), null_mut(), instancia, null_mut());
    if janela.is_null() {
        return;
    }
    let escuro = 1;
    DwmSetWindowAttribute(janela, 20, &escuro, 4);

    let mut gdip = 0;
    let inicio = InicioGdip { versao: 1, callback: null(), sem_thread: 0, sem_codecs: 0 };
    GdiplusStartup(&mut gdip, &inicio, null_mut());
    let mut p = Painel {
        janela,
        subidas: registro::carregar(&log),
        log,
        dpi: 0,
        gdip,
        fontes: [null_mut(); 3],
        escolhida: None,
        rolagem: 0,
        foco: None,
    };
    p.usar_dpi(GetDpiForWindow(janela) as i32);
    PAINEL.with(|c| *c.borrow_mut() = Some(p));
    JANELA.store(janela as isize, Ordering::Relaxed);
    ShowWindow(janela, 1);
    SetForegroundWindow(janela);
}

fn com_painel(f: impl FnOnce(&mut Painel)) {
    PAINEL.with(|c| {
        // Mensagens que chegam durante outra (reentrada) são ignoradas.
        if let Ok(mut p) = c.try_borrow_mut() {
            if let Some(p) = p.as_mut() {
                f(p)
            }
        }
    });
}

unsafe extern "system" fn tratar(janela: Handle, msg: u32, w: usize, l: isize) -> isize {
    let (x, y) = (l as i16 as i32, (l >> 16) as i16 as i32);
    match msg {
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let mut pintura: Pintura = std::mem::zeroed();
            let dc = BeginPaint(janela, &mut pintura);
            com_painel(|p| p.pintar(dc));
            EndPaint(janela, &pintura);
        }
        WM_AMOSTRA => com_painel(|p| {
            if w != 0 {
                p.subidas = registro::carregar(&p.log);
                p.rolar(0);
            }
            // Vendo uma subida antiga, só há o que redesenhar se a lista mudou.
            if w != 0 || p.escolhida.is_none() {
                p.redesenhar();
            }
        }),
        WM_MOUSEMOVE => com_painel(|p| {
            let mut t = RastreioMouse {
                tamanho: std::mem::size_of::<RastreioMouse>() as u32,
                flags: 2, // TME_LEAVE
                janela,
                tempo: 0,
            };
            TrackMouseEvent(&mut t);
            let foco = p.ponto_em(x, y);
            if foco != p.foco {
                p.foco = foco;
                p.redesenhar();
            }
        }),
        WM_MOUSELEAVE => com_painel(|p| {
            if p.foco.take().is_some() {
                p.redesenhar();
            }
        }),
        WM_LBUTTONDOWN => com_painel(|p| {
            let (topo, linha) = (p.px(TOPO_LISTA), p.px(ITEM));
            if x < p.px(LATERAL) && y >= topo {
                p.escolher((y - topo + p.rolagem) / linha);
            }
        }),
        WM_MOUSEWHEEL => com_painel(|p| {
            let passos = (w >> 16) as i16 as i32;
            p.rolar(-passos * p.px(ITEM) / 120);
            p.redesenhar();
        }),
        WM_KEYDOWN if w == 0x26 || w == 0x28 => com_painel(|p| {
            let i = p.indice() as i32 + if w == 0x28 { 1 } else { -1 };
            p.escolher(i);
        }),
        WM_SIZE => com_painel(|p| p.rolar(0)),
        WM_GETMINMAXINFO => {
            // MINMAXINFO: o quarto POINT é o tamanho mínimo.
            let s = GetDpiForWindow(janela) as i32;
            let minimo = (l as *mut [i32; 2]).add(3);
            *minimo = [860 * s / 96, 520 * s / 96];
        }
        WM_DPICHANGED => {
            com_painel(|p| p.usar_dpi((w & 0xffff) as i32));
            let r = *(l as *const Ret);
            SetWindowPos(janela, null_mut(), r.esq, r.topo, r.dir - r.esq, r.base - r.topo, 0x14);
        }
        WM_DESTROY => {
            JANELA.store(0, Ordering::Relaxed);
            // Solta fontes, GDI+ e a lista: fechado, o painel não custa nada.
            PAINEL.with(|c| drop(c.borrow_mut().take()));
        }
        _ => return DefWindowProcW(janela, msg, w, l),
    }
    0
}

impl Drop for Painel {
    fn drop(&mut self) {
        unsafe {
            self.fontes.iter().for_each(|f| {
                DeleteObject(*f);
            });
            GdiplusShutdown(self.gdip);
        }
    }
}

impl Painel {
    fn px(&self, v: i32) -> i32 {
        v * self.dpi / 96
    }

    unsafe fn usar_dpi(&mut self, dpi: i32) {
        self.dpi = dpi;
        for (i, (altura, peso)) in [(13, 400), (15, 600), (26, 600)].into_iter().enumerate() {
            DeleteObject(self.fontes[i]);
            self.fontes[i] = criar_fonte(self.px(altura), peso);
        }
    }

    fn redesenhar(&self) {
        unsafe { InvalidateRect(self.janela, null(), 0) };
    }

    fn area(&self) -> Ret {
        let mut r = Ret::default();
        unsafe { GetClientRect(self.janela, &mut r) };
        r
    }

    fn rolar(&mut self, quanto: i32) {
        let total = (self.subidas.len() as i32 + 1) * self.px(ITEM);
        let visivel = self.area().base - self.px(TOPO_LISTA);
        self.rolagem = (self.rolagem + quanto).clamp(0, (total - visivel).max(0));
    }

    fn atual(&self) -> Option<&Subida> {
        let inicio = self.escolhida.as_ref()?;
        self.subidas.iter().find(|s| s.inicio == *inicio)
    }

    /// Posição na lista: 0 é o ao vivo.
    fn indice(&self) -> usize {
        let Some(inicio) = &self.escolhida else { return 0 };
        self.subidas.iter().position(|s| s.inicio == *inicio).map_or(0, |i| i + 1)
    }

    fn escolher(&mut self, i: i32) {
        if i < 0 || i > self.subidas.len() as i32 {
            return;
        }
        self.escolhida = (i > 0).then(|| self.subidas[i as usize - 1].inicio.clone());
        self.foco = None;
        // Mantém o item escolhido à vista ao andar com as setas.
        let (linha, visivel) = (self.px(ITEM), self.area().base - self.px(TOPO_LISTA));
        self.rolagem = self.rolagem.min(i * linha).max((i + 1) * linha - visivel);
        self.rolar(0);
        self.redesenhar();
    }

    fn cartoes(&self) -> [Ret; 6] {
        let r = self.area();
        let (folga, esq, topo) = (self.px(12), self.px(LATERAL + 12), self.px(68));
        let largura = r.dir - folga - esq;
        let altura = (r.base - topo - 2 * folga) / 2;
        std::array::from_fn(|i| {
            let (coluna, linha) = (i as i32 % 3, i as i32 / 3);
            let l = (largura - folga * 2) / 3;
            let e = esq + coluna * (l + folga);
            let t = topo + linha * (altura + folga);
            Ret { esq: e, topo: t, dir: e + l, base: t + altura }
        })
    }

    fn grafico(&self, c: Ret) -> Ret {
        Ret {
            esq: c.esq + self.px(44),
            topo: c.topo + self.px(80),
            dir: c.dir - self.px(18),
            base: c.base - self.px(32),
        }
    }

    fn serie(&self) -> Vec<Amostra> {
        match self.atual() {
            Some(s) => s.pontos.iter().map(|p| p.1).collect(),
            None => HISTORICO.lock().unwrap().iter().copied().collect(),
        }
    }

    /// Intervalos no eixo X e deslocamento do primeiro ponto (ao vivo, o agora fica à direita).
    fn eixo_x(&self, n: usize) -> (usize, usize) {
        match self.atual() {
            Some(_) => (n.saturating_sub(1).max(1), 0),
            None => (AO_VIVO - 1, AO_VIVO - n),
        }
    }

    fn ponto_em(&self, x: i32, y: i32) -> Option<usize> {
        let n = match self.atual() {
            Some(s) => s.pontos.len(),
            None => HISTORICO.lock().unwrap().len(),
        };
        let (vaos, desloca) = self.eixo_x(n);
        self.cartoes().into_iter().find_map(|c| {
            let g = self.grafico(c);
            if x < g.esq || x > g.dir || y < c.topo || y > c.base {
                return None;
            }
            let largura = (g.dir - g.esq).max(1) as f32;
            let i = ((x - g.esq) as f32 / largura * vaos as f32).round() as usize;
            i.checked_sub(desloca).filter(|i| *i < n)
        })
    }

    // ------------------------------------------------------------ Desenho

    unsafe fn texto(&self, dc: Handle, t: &str, r: Ret, fonte: usize, cor: u32, alinhar: u32) {
        escrever(dc, t, r, self.fontes[fonte], cor, alinhar);
    }

    unsafe fn cartao(&self, dc: Handle, r: Ret, cor: u32) {
        arredondado(dc, r, cor, self.px(12));
    }

    unsafe fn pintar(&self, tela: Handle) {
        let r = self.area();
        if r.dir == 0 || r.base == 0 {
            return;
        }
        fora_da_tela(tela, r, |dc| {
            preencher(dc, r, FUNDO);
            self.pintar_lista(dc, r);
            self.pintar_cabecalho(dc, r);
            let serie = self.serie();
            for (m, c) in METRICAS.iter().zip(self.cartoes()) {
                self.pintar_metrica(dc, m, c, &serie);
            }
        });
    }

    unsafe fn pintar_lista(&self, dc: Handle, r: Ret) {
        let lateral = Ret { dir: self.px(LATERAL), ..r };
        preencher(dc, lateral, CARTAO);
        let (linha, margem, topo) = (self.px(ITEM), self.px(14), self.px(TOPO_LISTA));
        let escolhido = self.indice();
        for i in 0..=self.subidas.len() {
            let t = topo + i as i32 * linha - self.rolagem;
            if t + linha <= topo || t >= r.base {
                continue;
            }
            let item = Ret { esq: self.px(6), topo: t, dir: lateral.dir - self.px(6), base: t + linha - self.px(2) };
            if i == escolhido {
                self.cartao(dc, item, SELECAO);
            }
            let meio = t + linha / 2;
            let cima = Ret { esq: margem, topo: t + self.px(6), dir: lateral.dir - margem, base: meio };
            let baixo = Ret { topo: meio, base: t + linha - self.px(8), ..cima };
            if i == 0 {
                self.texto(dc, "Ao vivo", cima, 1, TEXTO, 0);
                self.texto(dc, "Últimos 5 minutos", baixo, 0, TEXTO_2, 0);
                continue;
            }
            let s = &self.subidas[i - 1];
            self.texto(dc, &data_curta(&s.inicio), cima, 1, TEXTO, 0);
            let interrompida = s.fim == Fim::Interrompida;
            let resumo = if interrompida {
                "⚠ interrompida".into()
            } else if s.pico_curto() {
                format!("{} · pico curto", s.motivo)
            } else {
                s.motivo.clone()
            };
            self.texto(dc, &resumo, baixo, 0, if interrompida { AVISO } else { TEXTO_2 }, 0);
        }
        // Por último, para cobrir os itens que rolaram para cima.
        preencher(dc, Ret { base: topo, ..lateral }, CARTAO);
        let titulo = Ret { esq: margem, topo: 0, dir: lateral.dir - margem, base: topo };
        let n = self.subidas.len();
        let t = if n == 0 { "Nenhuma subida ainda".into() } else { format!("Subidas registradas: {n}") };
        self.texto(dc, &t, titulo, 0, TEXTO_2, 0);
    }

    unsafe fn pintar_cabecalho(&self, dc: Handle, r: Ret) {
        let (titulo, detalhe, cor) = match self.atual() {
            None => ("Ao vivo".into(), "Passe o mouse nos gráficos para ver cada segundo", TEXTO_2),
            Some(s) => {
                let titulo = format!("{}: {}", data_curta(&s.inicio), s.motivo);
                let (detalhe, cor) = match s.fim {
                    Fim::Estabilizou if s.pico_curto() => {
                        ("Pico curto: subiu e logo voltou, comum ao abrir programas", TEXTO_2)
                    }
                    Fim::Estabilizou => ("Subiu rápido e depois estabilizou", TEXTO_2),
                    Fim::Encerrada => ("O monitor foi fechado durante a subida", TEXTO_2),
                    Fim::Gravando => ("Gravando agora", TEXTO_2),
                    Fim::Interrompida => {
                        ("⚠ O registro parou no meio da subida: o PC pode ter caído aqui", AVISO)
                    }
                };
                (titulo, detalhe, cor)
            }
        };
        let cima = Ret { esq: self.px(LATERAL + 14), topo: self.px(12), dir: r.dir - self.px(14), base: self.px(34) };
        self.texto(dc, &titulo, cima, 1, TEXTO, 0);
        self.texto(dc, detalhe, Ret { topo: cima.base, base: self.px(56), ..cima }, 0, cor, 0);
    }

    unsafe fn pintar_metrica(&self, dc: Handle, m: &Metrica, c: Ret, serie: &[Amostra]) {
        self.cartao(dc, c, CARTAO);
        let valores: Vec<Option<f32>> = serie.iter().map(m.campo).collect();
        let g = self.grafico(c);
        let margem = self.px(14);

        // Número grande: o segundo sob o mouse, o agora ou o pico da subida.
        let foco = self.foco.filter(|i| *i < valores.len());
        let pico = valores.iter().flatten().copied().reduce(f32::max);
        let (valor, nota) = match (foco, self.atual()) {
            (Some(i), Some(s)) => (valores[i], hora(&s.pontos[i].0).to_string()),
            (Some(i), None) => (valores[i], format!("há {} s", valores.len() - 1 - i)),
            (None, Some(_)) => (pico, "pico".into()),
            (None, None) => (valores.last().copied().flatten(), "agora".into()),
        };
        let linha = Ret { esq: c.esq + margem, topo: c.topo + self.px(10), dir: c.dir - margem, base: c.topo + self.px(30) };
        self.texto(dc, m.titulo, linha, 0, TEXTO_2, 0);
        let grande = Ret { topo: linha.base, base: linha.base + self.px(36), ..linha };
        let numero = valor.map_or("sem leitura".into(), |v| format!("{v:.0}{}", m.unidade));
        self.texto(dc, &numero, grande, 2, TEXTO, 0);
        self.texto(dc, &nota, grande, 0, TEXTO_2, DT_DIREITA);

        // Escala fixa; só cresce, em passos de 20, se algum valor passar dela.
        let teto = pico.map_or(m.max, |p| m.max.max((p / 20.0).ceil() * 20.0));
        let altura = (g.base - g.topo) as f32;
        let py = |v: f32| g.base as f32 - (v.max(m.min) - m.min) / (teto - m.min) * altura;
        for parte in [0.0, 0.5, 1.0] {
            let v = m.min + (teto - m.min) * parte;
            let y = py(v) as i32;
            let risco = Ret { esq: g.esq, topo: y, dir: g.dir, base: y + 1 };
            preencher(dc, risco, if parte == 0.0 { EIXO } else { GRADE });
            let marca = Ret { esq: c.esq, topo: y - self.px(9), dir: g.esq - self.px(8), base: y + self.px(9) };
            self.texto(dc, &format!("{v:.0}"), marca, 0, TEXTO_2, DT_DIREITA);
        }
        let rodape = Ret { esq: g.esq, topo: g.base + self.px(6), dir: g.dir, base: c.base - self.px(6) };
        let (de, ate) = match self.atual() {
            None => ("há 5 min", "agora"),
            Some(s) => (hora(&s.pontos[0].0), hora(&s.pontos[s.pontos.len() - 1].0)),
        };
        self.texto(dc, de, rodape, 0, TEXTO_2, 0);
        self.texto(dc, ate, rodape, 0, TEXTO_2, DT_DIREITA);
        if valores.iter().all(Option::is_none) {
            self.texto(dc, "Sensor sem leitura", g, 0, TEXTO_2, DT_CENTRO);
            return;
        }

        let (vaos, desloca) = self.eixo_x(valores.len());
        let passo = (g.dir - g.esq) as f32 / vaos as f32;
        let pos = |i: usize| g.esq as f32 + (i + desloca) as f32 * passo;
        if let Some(i) = foco {
            let x = pos(i) as i32;
            preencher(dc, Ret { esq: x, topo: g.topo, dir: x + 1, base: g.base }, TEXTO_2);
        }
        let pontos: Vec<Option<[f32; 2]>> =
            valores.iter().enumerate().map(|(i, v)| v.map(|v| [pos(i), py(v)])).collect();
        self.pintar_curva(dc, m.cor, &pontos, foco, g.base as f32);
    }

    unsafe fn pintar_curva(
        &self,
        dc: Handle,
        cor: u32,
        pontos: &[Option<[f32; 2]>],
        foco: Option<usize>,
        base: f32,
    ) {
        let e = self.dpi as f32 / 96.0;
        let (mut g, mut caneta, mut area, mut cheio, mut borda) =
            (null_mut(), null_mut(), null_mut(), null_mut(), null_mut());
        if GdipCreateFromHDC(dc, &mut g) != 0 {
            return;
        }
        GdipSetSmoothingMode(g, 4); // antisserrilhado
        GdipCreatePen1(0xFF00_0000 | cor, 2.0 * e, 2, &mut caneta);
        GdipSetPenLineJoin(caneta, 2);
        GdipCreateSolidFill(0x1E00_0000 | cor, &mut area);
        GdipCreateSolidFill(0xFF00_0000 | cor, &mut cheio);
        GdipCreateSolidFill(0xFF00_0000 | CARTAO, &mut borda);
        // Leituras ausentes viram uma falha na linha, não um valor inventado.
        for trecho in pontos.split(Option::is_none) {
            let mut t: Vec<[f32; 2]> = trecho.iter().flatten().copied().collect();
            if t.len() < 2 {
                continue;
            }
            let n = t.len();
            let (primeiro, ultimo) = (t[0][0], t[n - 1][0]);
            t.extend([[ultimo, base], [primeiro, base]]);
            GdipFillPolygon(g, area, t.as_ptr(), t.len() as i32, 0);
            GdipDrawLines(g, caneta, t.as_ptr(), n as i32);
        }
        let marcado = foco.or(pontos.len().checked_sub(1)).and_then(|i| pontos[i]);
        if let Some([x, y]) = marcado {
            for (pincel, raio) in [(borda, 6.0 * e), (cheio, 4.0 * e)] {
                GdipFillEllipse(g, pincel, x - raio, y - raio, raio * 2.0, raio * 2.0);
            }
        }
        GdipDeletePen(caneta);
        for pincel in [area, cheio, borda] {
            GdipDeleteBrush(pincel);
        }
        GdipDeleteGraphics(g);
    }
}

/// `2026-12-26 20:54:33` vira `26/12 20:54:33`.
fn data_curta(quando: &str) -> String {
    match (quando.get(5..7), quando.get(8..10), quando.get(11..)) {
        (Some(mes), Some(dia), Some(hora)) => format!("{dia}/{mes} {hora}"),
        _ => "Sem horário".into(),
    }
}

/// Só a hora de um registro completo; `9 s antes` fica como está.
fn hora(quando: &str) -> &str {
    if quando.ends_with("antes") {
        return quando;
    }
    quando.get(11..).unwrap_or(quando)
}

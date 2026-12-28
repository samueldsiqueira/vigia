//! Ícone perto do relógio. A thread dorme até o usuário interagir, sem custo contínuo.

use std::ffi::c_void;
use std::fs::OpenOptions;
use std::io::Write as _;
use std::path::PathBuf;
use std::process::Command;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

use crate::sensores::{agora, wide};
use crate::{painel, widget};

pub type Handle = *mut c_void;

#[repr(C)]
pub struct ClasseJanela {
    pub estilo: u32,
    pub proc: unsafe extern "system" fn(Handle, u32, usize, isize) -> isize,
    pub extra_classe: i32,
    pub extra_janela: i32,
    pub instancia: Handle,
    pub icone: Handle,
    pub cursor: Handle,
    pub fundo: Handle,
    pub menu: *const u16,
    pub nome: *const u16,
}

#[repr(C)]
struct Mensagem {
    janela: Handle,
    id: u32,
    w: usize,
    l: isize,
    hora: u32,
    ponto: [i32; 2],
    privado: u32,
}

/// NOTIFYICONDATAW
#[repr(C)]
struct DadosIcone {
    tamanho: u32,
    janela: Handle,
    id: u32,
    flags: u32,
    mensagem: u32,
    icone: Handle,
    dica: [u16; 128],
    estado: u32,
    mascara: u32,
    info: [u16; 256],
    versao: u32,
    titulo: [u16; 64],
    info_flags: u32,
    guid: [u32; 4],
    icone_balao: Handle,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(nome: *const u16) -> Handle;
    fn GetSystemWindowsDirectoryW(nome: *mut u16, tamanho: u32) -> u32;
}

#[link(name = "user32")]
extern "system" {
    fn RegisterClassW(c: *const ClasseJanela) -> u16;
    fn RegisterWindowMessageW(nome: *const u16) -> u32;
    #[rustfmt::skip]
    fn CreateWindowExW(ex: u32, classe: *const u16, titulo: *const u16, estilo: u32,
        x: i32, y: i32, l: i32, a: i32, pai: Handle, menu: Handle, inst: Handle, p: *mut c_void) -> Handle;
    fn DefWindowProcW(j: Handle, m: u32, w: usize, l: isize) -> isize;
    fn GetMessageW(m: *mut Mensagem, j: Handle, min: u32, max: u32) -> i32;
    fn DispatchMessageW(m: *const Mensagem) -> isize;
    fn PostMessageW(j: Handle, m: u32, w: usize, l: isize) -> i32;
    #[rustfmt::skip]
    fn CreateIcon(inst: Handle, l: i32, a: i32, planos: u8, bits: u8,
        mascara: *const u8, cores: *const u8) -> Handle;
    fn FindWindowW(classe: *const u16, titulo: *const u16) -> Handle;
    fn ChangeWindowMessageFilterEx(j: Handle, m: u32, acao: u32, p: *mut c_void) -> i32;
    fn AllowSetForegroundWindow(processo: u32) -> i32;
    fn CreatePopupMenu() -> Handle;
    fn AppendMenuW(menu: Handle, flags: u32, id: usize, texto: *const u16) -> i32;
    #[rustfmt::skip]
    fn TrackPopupMenu(menu: Handle, flags: u32, x: i32, y: i32, r: i32, j: Handle, ret: *const c_void) -> i32;
    fn DestroyMenu(menu: Handle) -> i32;
    fn GetCursorPos(p: *mut [i32; 2]) -> i32;
    fn SetForegroundWindow(j: Handle) -> i32;
    fn SetProcessDpiAwarenessContext(c: isize) -> i32;
}

#[link(name = "shell32")]
extern "system" {
    fn Shell_NotifyIconW(acao: u32, dados: *const DadosIcone) -> i32;
    #[rustfmt::skip]
    fn ShellExecuteW(j: Handle, verbo: *const u16, arquivo: *const u16,
        args: *const u16, pasta: *const u16, mostrar: i32) -> Handle;
}

const WM_NULL: u32 = 0;
const WM_ENDSESSION: u32 = 0x16;
const WM_COMMAND: u32 = 0x111;
pub const WM_LBUTTONDBLCLK: u32 = 0x203;
pub const WM_RBUTTONUP: u32 = 0x205;
pub const WM_ICONE: u32 = 0x8001;
const NIM_ADD: u32 = 0;
const NIM_DELETE: u32 = 2;
const NIF_MENSAGEM_ICONE_DICA: u32 = 1 | 2 | 4;
const TPM_RIGHTBUTTON: u32 = 2;
const SW_SHOWNORMAL: i32 = 1;

const ABRIR_LOG: usize = 1;
const FECHAR: usize = 2;
const ABRIR_PAINEL: usize = 3;
const WIDGET: usize = 4;
/// Primeiro dos seis itens que o widget pode mostrar.
const ITENS: usize = 10;
const MF_GRAYED: u32 = 1;
const MF_CHECKED: u32 = 8;
const MF_POPUP: u32 = 0x10;
const LADO: i32 = 32;
const NOME: &str = if cfg!(debug_assertions) { "VigiaTeste" } else { "VigiaBandeja" };

static LOG: OnceLock<PathBuf> = OnceLock::new();
/// Avisa que a barra de tarefas (re)surgiu e o ícone precisa ser posto de novo.
static BARRA_CRIADA: OnceLock<u32> = OnceLock::new();
/// Pedido de outra cópia do programa para mostrar o painel.
static PEDIDO: OnceLock<u32> = OnceLock::new();
static MENU_ABERTO: AtomicBool = AtomicBool::new(false);

pub fn menu_aberto() -> bool {
    MENU_ABERTO.load(Ordering::Relaxed)
}

fn mensagem_pedido() -> u32 {
    *PEDIDO.get_or_init(|| unsafe { RegisterWindowMessageW(wide("VigiaAbrirPainel").as_ptr()) })
}

pub fn iniciar(log: PathBuf, mostrar: bool) {
    let _ = LOG.set(log);
    std::thread::spawn(move || unsafe { rodar(mostrar) });
}

/// Pede à cópia que já está rodando para abrir o painel. Falso se não houver uma.
pub fn pedir_painel() -> bool {
    let nome = wide(NOME);
    unsafe {
        let janela = FindWindowW(nome.as_ptr(), nome.as_ptr());
        if janela.is_null() {
            return false;
        }
        AllowSetForegroundWindow(u32::MAX);
        PostMessageW(janela, mensagem_pedido(), 0, 0) != 0
    }
}

unsafe fn rodar(mostrar: bool) {
    // Nítido em qualquer escala. Precisa vir antes da primeira janela.
    SetProcessDpiAwarenessContext(-4); // por monitor, v2
    let instancia = GetModuleHandleW(null());
    let nome = wide(NOME);
    let _ = BARRA_CRIADA.set(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()));
    let classe = ClasseJanela {
        estilo: 0,
        proc: tratar,
        extra_classe: 0,
        extra_janela: 0,
        instancia,
        icone: null_mut(),
        cursor: null_mut(),
        fundo: null_mut(),
        menu: null(),
        nome: nome.as_ptr(),
    };
    RegisterClassW(&classe);
    // Janela comum e nunca exibida: as do tipo "message-only" não recebem TaskbarCreated.
    let n = null_mut();
    let janela = CreateWindowExW(0, nome.as_ptr(), nome.as_ptr(), 0, 0, 0, 0, 0, n, n, instancia, n);
    if janela.is_null() {
        return;
    }
    // Rodando como administrador, o Windows barraria estas mensagens de programas comuns.
    for m in [mensagem_pedido(), *BARRA_CRIADA.get().unwrap_or(&0)] {
        ChangeWindowMessageFilterEx(janela, m, 1, null_mut());
    }
    icone(janela, NIM_ADD);
    if let Some(log) = LOG.get() {
        widget::restaurar(instancia, janela, log);
    }
    if mostrar {
        abrir_painel();
    }
    let mut m: Mensagem = std::mem::zeroed();
    while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
        DispatchMessageW(&m);
    }
}

unsafe extern "system" fn tratar(janela: Handle, msg: u32, w: usize, l: isize) -> isize {
    match msg {
        WM_ICONE => match l as u32 {
            WM_LBUTTONDBLCLK => abrir_painel(),
            WM_RBUTTONUP => menu(janela),
            _ => {}
        },
        WM_COMMAND => match w & 0xffff {
            ABRIR_PAINEL => abrir_painel(),
            ABRIR_LOG => abrir_log(),
            WIDGET => {
                if let Some(log) = LOG.get() {
                    widget::alternar(GetModuleHandleW(null()), janela, log);
                }
            }
            id @ ITENS..=15 => widget::trocar(id - ITENS),
            FECHAR => {
                anotar("fechado pelo usuário");
                icone(janela, NIM_DELETE);
                std::process::exit(0);
            }
            _ => {}
        },
        // Distingue, no log, um desligamento normal de uma queda.
        WM_ENDSESSION if w != 0 => anotar("Windows encerrando normalmente"),
        _ if Some(&msg) == PEDIDO.get() => abrir_painel(),
        _ if Some(&msg) == BARRA_CRIADA.get() => icone(janela, NIM_ADD),
        _ => return DefWindowProcW(janela, msg, w, l),
    }
    0
}

unsafe fn menu(janela: Handle) {
    let menu = CreatePopupMenu();
    AppendMenuW(menu, 0, ABRIR_PAINEL, wide("Abrir painel").as_ptr());
    let (marca, itens) = if widget::aberto() { (MF_CHECKED, 0) } else { (0, MF_GRAYED) };
    AppendMenuW(menu, marca, WIDGET, wide("Mostrar widget").as_ptr());
    let (submenu, escolha) = (CreatePopupMenu(), widget::escolha());
    for (i, m) in painel::METRICAS.iter().enumerate() {
        let marca = if escolha >> i & 1 != 0 { MF_CHECKED } else { 0 };
        AppendMenuW(submenu, marca, ITENS + i, wide(m.titulo).as_ptr());
    }
    // O submenu é destruído junto com o menu.
    AppendMenuW(menu, MF_POPUP | itens, submenu as usize, wide("Widget mostra").as_ptr());
    AppendMenuW(menu, 0, ABRIR_LOG, wide("Abrir log").as_ptr());
    AppendMenuW(menu, 0, FECHAR, wide("Fechar o monitor").as_ptr());
    let mut p = [0; 2];
    GetCursorPos(&mut p);
    // Sem o foco e o WM_NULL, o menu não some ao clicar fora dele.
    SetForegroundWindow(janela);
    MENU_ABERTO.store(true, Ordering::Relaxed);
    TrackPopupMenu(menu, TPM_RIGHTBUTTON, p[0], p[1], 0, janela, null());
    MENU_ABERTO.store(false, Ordering::Relaxed);
    PostMessageW(janela, WM_NULL, 0, 0);
    DestroyMenu(menu);
}

unsafe fn abrir_painel() {
    if let Some(log) = LOG.get() {
        painel::abrir(GetModuleHandleW(null()), log.clone());
    }
}

/// Pasta do Windows informada pelo sistema. Variáveis como `windir` não servem aqui:
/// qualquer programa do usuário pode alterá-las.
fn pasta_do_windows() -> Option<PathBuf> {
    let mut nome = [0u16; 260];
    let n = unsafe { GetSystemWindowsDirectoryW(nome.as_mut_ptr(), nome.len() as u32) } as usize;
    (n > 0 && n < nome.len()).then(|| String::from_utf16_lossy(&nome[..n]).into())
}

fn abrir_log() {
    if let (Some(log), Some(windows)) = (LOG.get(), pasta_do_windows()) {
        // Pelo Explorer, o editor abre sem herdar a permissão de administrador. O caminho
        // completo impede que outro programa se passe por ele e herde essa permissão.
        let explorer = windows.join("explorer.exe");
        let _ = Command::new(explorer).arg(log).current_dir(windows).spawn();
    }
}

/// Reabre o programa pedindo permissão de administrador ao usuário.
pub fn reabrir_como_admin(exe: &std::path::Path) {
    let (verbo, exe, args) = (wide("runas"), wide(&exe.to_string_lossy()), wide("--elevado"));
    unsafe {
        ShellExecuteW(null_mut(), verbo.as_ptr(), exe.as_ptr(), args.as_ptr(), null(), SW_SHOWNORMAL)
    };
}

fn anotar(texto: &str) {
    let Some(log) = LOG.get() else { return };
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(log) {
        let _ = f.write_all(format!("{} | === {texto}\r\n", agora()).as_bytes());
        let _ = f.sync_data();
    }
}

pub unsafe fn desenho() -> Handle {
    static DESENHO: OnceLock<usize> = OnceLock::new();
    *DESENHO.get_or_init(|| {
        let cores: Vec<u32> = (0..LADO * LADO).map(|i| cor(i % LADO, i / LADO)).collect();
        let mascara = [0u8; (LADO * LADO / 8) as usize];
        CreateIcon(null_mut(), LADO, LADO, 1, 32, mascara.as_ptr(), cores.as_ptr().cast()) as usize
    }) as Handle
}

unsafe fn icone(janela: Handle, acao: u32) {
    let mut d: DadosIcone = std::mem::zeroed();
    d.tamanho = std::mem::size_of::<DadosIcone>() as u32;
    d.janela = janela;
    d.id = 1;
    d.flags = NIF_MENSAGEM_ICONE_DICA;
    d.mensagem = WM_ICONE;
    d.icone = desenho();
    for (destino, c) in d.dica.iter_mut().zip(wide("Vigia: monitorando")) {
        *destino = c;
    }
    Shell_NotifyIconW(acao, &d);
}

/// Termômetro vermelho com contorno branco, em ARGB.
fn cor(x: i32, y: i32) -> u32 {
    let (x, y) = (x as f32 - 15.5, y as f32);
    let bulbo = x.hypot(y - 23.0);
    let tubo = |topo: f32| x.hypot(y - y.clamp(topo, 23.0));
    if bulbo <= 5.5 || tubo(9.0) <= 2.0 {
        0xFFE5_3935
    } else if bulbo <= 8.5 || tubo(5.0) <= 5.0 {
        0xFFFF_FFFF
    } else {
        0
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn estrutura_tem_o_tamanho_do_windows() {
        assert_eq!(std::mem::size_of::<DadosIcone>(), 976);
    }

    #[test]
    fn explorer_e_achado_pelo_caminho_completo() {
        let explorer = pasta_do_windows().unwrap().join("explorer.exe");
        assert!(explorer.is_absolute() && explorer.is_file());
    }

    #[test]
    fn desenho_cabe_no_icone() {
        for y in 0..LADO {
            let linha = (0..LADO).map(|x| match cor(x, y) {
                0 => '.',
                0xFFFF_FFFF => 'o',
                _ => '#',
            });
            println!("{}", linha.collect::<String>());
        }
        assert!((0..LADO).all(|i| cor(i, 0) | cor(0, i) | cor(LADO - 1, i) == 0));
    }
}

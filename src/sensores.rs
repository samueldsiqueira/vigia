//! Leitura dos sensores: APIs do Windows e da NVIDIA, mais o PawnIO para a temperatura da CPU.

use std::ffi::{c_char, c_void};
use std::ptr::null_mut;

use crate::detector::Amostra;

type Handle = *mut c_void;

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct FileTime {
    low: u32,
    high: u32,
}

impl FileTime {
    fn valor(self) -> u64 {
        ((self.high as u64) << 32) | self.low as u64
    }
}

#[repr(C)]
#[derive(Default)]
struct SystemTime {
    ano: u16,
    mes: u16,
    dia_semana: u16,
    dia: u16,
    hora: u16,
    minuto: u16,
    segundo: u16,
    milis: u16,
}

#[repr(C)]
#[derive(Default)]
struct ValorPdh {
    status: u32,
    valor: f64,
}

#[repr(C)]
#[derive(Default)]
struct UsoNvml {
    gpu: u32,
    memoria: u32,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetSystemTimes(idle: *mut FileTime, kernel: *mut FileTime, user: *mut FileTime) -> i32;
    fn GetLocalTime(t: *mut SystemTime);
    fn LoadLibraryExW(nome: *const u16, arquivo: Handle, flags: u32) -> Handle;
    fn GetProcAddress(modulo: Handle, nome: *const c_char) -> *mut c_void;
    fn CreateFileW(nome: *const u16, acesso: u32, partilha: u32, seg: *mut c_void, modo: u32,
        flags: u32, modelo: Handle) -> Handle;
    fn DeviceIoControl(dev: Handle, codigo: u32, entrada: *const c_void, n_entrada: u32,
        saida: *mut c_void, n_saida: u32, lidos: *mut u32, ov: *mut c_void) -> i32;
    fn CloseHandle(h: Handle) -> i32;
    fn CreateMutexW(attrs: *mut c_void, dono: i32, nome: *const u16) -> Handle;
    fn GetLastError() -> u32;
}

#[link(name = "pdh")]
extern "system" {
    fn PdhOpenQueryW(fonte: *const u16, dados: usize, query: *mut Handle) -> u32;
    fn PdhAddEnglishCounterW(q: Handle, caminho: *const u16, dados: usize, c: *mut Handle) -> u32;
    fn PdhCollectQueryData(q: Handle) -> u32;
    fn PdhGetFormattedCounterValue(c: Handle, fmt: u32, tipo: *mut u32, v: *mut ValorPdh) -> u32;
}

const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x800;
const ERROR_ALREADY_EXISTS: u32 = 183;
const PDH_FMT_DOUBLE: u32 = 0x200;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

pub fn agora() -> String {
    let mut t = SystemTime::default();
    unsafe { GetLocalTime(&mut t) };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        t.ano, t.mes, t.dia, t.hora, t.minuto, t.segundo
    )
}

/// Falso se outra cópia já estiver rodando. O mutex vive até o processo acabar.
pub fn instancia_unica() -> bool {
    let nome = wide(if cfg!(debug_assertions) { "Local\\vigia-teste" } else { "Local\\vigia-temperatura" });
    unsafe {
        let h = CreateMutexW(null_mut(), 0, nome.as_ptr());
        !h.is_null() && GetLastError() != ERROR_ALREADY_EXISTS
    }
}

struct UsoCpu {
    ocioso: u64,
    total: u64,
}

impl UsoCpu {
    fn tempos() -> Option<(u64, u64)> {
        let (mut i, mut k, mut u) = Default::default();
        // O tempo de kernel já inclui o ocioso.
        (unsafe { GetSystemTimes(&mut i, &mut k, &mut u) } != 0)
            .then(|| (i.valor(), k.valor() + u.valor()))
    }

    fn ler(&mut self) -> Option<f32> {
        let (ocioso, total) = Self::tempos()?;
        let di = ocioso.wrapping_sub(self.ocioso);
        let dt = total.wrapping_sub(self.total);
        (self.ocioso, self.total) = (ocioso, total);
        (dt > 0).then(|| (100.0 - di as f32 * 100.0 / dt as f32).clamp(0.0, 100.0))
    }
}

/// Consumo do processador (RAPL), exposto pelo Windows em miliwatts.
struct EnergiaCpu {
    query: Handle,
    contador: Handle,
}

impl EnergiaCpu {
    fn abrir() -> Option<Self> {
        let caminho = wide("\\Energy Meter(RAPL_Package0_PKG)\\Power");
        let (mut query, mut contador) = (null_mut(), null_mut());
        unsafe {
            if PdhOpenQueryW(std::ptr::null(), 0, &mut query) != 0
                || PdhAddEnglishCounterW(query, caminho.as_ptr(), 0, &mut contador) != 0
            {
                return None;
            }
            PdhCollectQueryData(query);
        }
        Some(Self { query, contador })
    }

    fn ler(&self) -> Option<f32> {
        let mut v = ValorPdh::default();
        unsafe {
            if PdhCollectQueryData(self.query) != 0
                || PdhGetFormattedCounterValue(self.contador, PDH_FMT_DOUBLE, null_mut(), &mut v) != 0
            {
                return None;
            }
        }
        (v.status <= 1).then_some(v.valor as f32 / 1000.0)
    }
}

/// Temperatura do processador, lida pelo driver PawnIO (exige administrador).
/// O módulo assinado só deixa ler registros de uma lista; aqui nada é escrito.
struct TempCpu {
    driver: Handle,
    /// Temperatura máxima do processador; o sensor informa quantos graus faltam para ela.
    maxima: f32,
}

impl TempCpu {
    const CARREGAR: u32 = 41394 << 16 | 0x821 << 2;
    const EXECUTAR: u32 = 41394 << 16 | 0x841 << 2;
    const MSR_TEMPERATURE_TARGET: u64 = 0x1A2;
    const MSR_PACKAGE_THERM_STATUS: u64 = 0x1B1;

    fn abrir() -> Option<Self> {
        static MODULO: &[u8] = include_bytes!("../modulos/IntelMSR.bin");
        let nome = wide(r"\\?\GLOBALROOT\Device\PawnIO");
        unsafe {
            // GENERIC_READ | GENERIC_WRITE, compartilhado, OPEN_EXISTING.
            let driver = CreateFileW(nome.as_ptr(), 0xC000_0000, 3, null_mut(), 3, 0, null_mut());
            if driver as isize == -1 {
                return None;
            }
            let mut t = Self { driver, maxima: 0.0 };
            let mut lidos = 0;
            #[rustfmt::skip]
            let ok = DeviceIoControl(driver, Self::CARREGAR, MODULO.as_ptr().cast(),
                MODULO.len() as u32, null_mut(), 0, &mut lidos, null_mut());
            if ok == 0 {
                return None;
            }
            t.maxima = (t.registro(Self::MSR_TEMPERATURE_TARGET)? >> 16 & 0xFF) as f32;
            (60.0..=120.0).contains(&t.maxima).then_some(t)
        }
    }

    fn registro(&self, msr: u64) -> Option<u64> {
        let mut entrada = [0u8; 40]; // nome da função (32 bytes) + parâmetro
        entrada[..14].copy_from_slice(b"ioctl_read_msr");
        entrada[32..].copy_from_slice(&msr.to_le_bytes());
        let (mut valor, mut lidos) = (0u64, 0);
        #[rustfmt::skip]
        let ok = unsafe {
            DeviceIoControl(self.driver, Self::EXECUTAR, entrada.as_ptr().cast(), 40,
                (&mut valor as *mut u64).cast(), 8, &mut lidos, null_mut())
        };
        (ok != 0 && lidos == 8).then_some(valor)
    }

    fn ler(&self) -> Option<f32> {
        let faltam = self.registro(Self::MSR_PACKAGE_THERM_STATUS)? >> 16 & 0x7F;
        Some(self.maxima - faltam as f32)
    }
}

impl Drop for TempCpu {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.driver) };
    }
}

struct Gpu {
    dispositivo: Handle,
    temperatura: unsafe extern "C" fn(Handle, u32, *mut u32) -> u32,
    potencia: unsafe extern "C" fn(Handle, *mut u32) -> u32,
    uso: unsafe extern "C" fn(Handle, *mut UsoNvml) -> u32,
}

impl Gpu {
    fn abrir() -> Option<Self> {
        unsafe {
            let lib = LoadLibraryExW(
                wide("nvml.dll").as_ptr(),
                null_mut(),
                LOAD_LIBRARY_SEARCH_SYSTEM32,
            );
            if lib.is_null() {
                return None;
            }
            // Os tipos abaixo seguem as assinaturas de nvml.h.
            macro_rules! func {
                ($nome:literal, $tipo:ty) => {{
                    let p = GetProcAddress(lib, $nome.as_ptr());
                    if p.is_null() {
                        return None;
                    }
                    std::mem::transmute::<*mut c_void, $tipo>(p)
                }};
            }
            let init = func!(c"nvmlInit_v2", unsafe extern "C" fn() -> u32);
            let abrir = func!(
                c"nvmlDeviceGetHandleByIndex_v2",
                unsafe extern "C" fn(u32, *mut Handle) -> u32
            );
            let mut dispositivo = null_mut();
            if init() != 0 || abrir(0, &mut dispositivo) != 0 {
                return None;
            }
            Some(Self {
                dispositivo,
                temperatura: func!(
                    c"nvmlDeviceGetTemperature",
                    unsafe extern "C" fn(Handle, u32, *mut u32) -> u32
                ),
                potencia: func!(
                    c"nvmlDeviceGetPowerUsage",
                    unsafe extern "C" fn(Handle, *mut u32) -> u32
                ),
                uso: func!(
                    c"nvmlDeviceGetUtilizationRates",
                    unsafe extern "C" fn(Handle, *mut UsoNvml) -> u32
                ),
            })
        }
    }

    fn ler(&self, a: &mut Amostra) {
        let (mut t, mut mw, mut uso) = (0, 0, UsoNvml::default());
        unsafe {
            if (self.temperatura)(self.dispositivo, 0, &mut t) == 0 {
                a.gpu_temp = Some(t as f32);
            }
            if (self.potencia)(self.dispositivo, &mut mw) == 0 {
                a.gpu_watts = Some(mw as f32 / 1000.0);
            }
            if (self.uso)(self.dispositivo, &mut uso) == 0 {
                a.gpu_uso = Some(uso.gpu as f32);
            }
        }
    }
}

pub struct Sensores {
    cpu: UsoCpu,
    energia: Option<EnergiaCpu>,
    temp: Option<TempCpu>,
    gpu: Option<Gpu>,
}

impl Sensores {
    pub fn abrir() -> Self {
        let (ocioso, total) = UsoCpu::tempos().unwrap_or_default();
        Self {
            cpu: UsoCpu { ocioso, total },
            energia: EnergiaCpu::abrir(),
            temp: TempCpu::abrir(),
            gpu: Gpu::abrir(),
        }
    }

    pub fn ler(&mut self) -> Amostra {
        let mut a = Amostra {
            cpu_uso: self.cpu.ler(),
            cpu_watts: self.energia.as_ref().and_then(EnergiaCpu::ler),
            cpu_temp: self.temp.as_ref().and_then(TempCpu::ler),
            ..Default::default()
        };
        if let Some(gpu) = &self.gpu {
            gpu.ler(&mut a);
        }
        a
    }
}

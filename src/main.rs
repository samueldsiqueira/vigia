//! Registra em `vigia.log` (ao lado do .exe) as subidas rápidas e, de tempos em tempos, a CPU quente.
#![windows_subsystem = "windows"]

mod bandeja;
mod detector;
mod painel;
mod registro;
mod sensores;
mod widget;

use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use detector::{Acao, Amostra, Calor, Detector};
use sensores::{agora, instancia_unica, Sensores};

const INTERVALO: Duration = Duration::from_secs(1);
const TAMANHO_MAXIMO: u64 = 5 * 1024 * 1024;

fn campo(v: Option<f32>, unidade: &str) -> String {
    match v {
        Some(v) => format!("{v:.0}{unidade}"),
        None => "-".into(),
    }
}

fn linha(quando: &str, a: &Amostra) -> String {
    format!(
        "{quando} | CPU {:>4} {:>4} {:>5} | GPU {:>4} {:>4} {:>5}\r\n",
        campo(a.cpu_uso, "%"),
        campo(a.cpu_watts, "W"),
        campo(a.cpu_temp, "°C"),
        campo(a.gpu_uso, "%"),
        campo(a.gpu_watts, "W"),
        campo(a.gpu_temp, "°C"),
    )
}

struct Log {
    caminho: PathBuf,
    aberto: Option<File>,
}

impl Log {
    /// Grava e força a ida ao disco: a linha precisa sobreviver a uma queda de energia.
    fn gravar(&mut self, texto: &str) -> io::Result<()> {
        if self.aberto.is_none() {
            if fs::metadata(&self.caminho).is_ok_and(|m| m.len() > TAMANHO_MAXIMO) {
                fs::rename(&self.caminho, self.caminho.with_extension("antigo.log"))?;
            }
            let f = OpenOptions::new().create(true).append(true).open(&self.caminho)?;
            self.aberto = Some(f);
        }
        let f = self.aberto.as_mut().unwrap();
        f.write_all(texto.as_bytes())?;
        f.sync_data()
    }

    fn fechar(&mut self) {
        self.aberto = None;
    }
}

fn main() {
    // Aberto à mão mostra o painel; no início do Windows, `--oculto` deixa só o ícone.
    let tem = |arg: &str| std::env::args().any(|a| a == arg);
    let mostrar = !tem("--oculto");
    if mostrar && bandeja::pedir_painel() {
        return;
    }
    let exe = std::env::current_exe().unwrap_or_default();
    let pasta = exe.parent().unwrap_or(Path::new("."));
    let caminho = pasta.join("vigia.log");
    // Em Program Files, só o administrador grava.
    if OpenOptions::new().create(true).append(true).open(&caminho).is_err() {
        if mostrar && !tem("--elevado") {
            bandeja::reabrir_como_admin(&exe);
        }
        return;
    }
    if !instancia_unica() {
        return;
    }
    let mut log = Log { caminho, aberto: None };

    let mut sensores = Sensores::abrir();
    let mut detector = Detector::default();
    let mut calor = Calor::default();
    std::thread::sleep(INTERVALO);
    let primeira = sensores.ler();
    let inicio = format!("\r\n=== vigia iniciado\r\n{}", linha(&agora(), &primeira));
    // Sem conseguir gravar não há o que fazer aqui; sai em vez de rodar à toa.
    if log.gravar(&inicio).is_err() {
        std::process::exit(1);
    }
    log.fechar();
    bandeja::iniciar(log.caminho.clone(), mostrar);

    let mut anterior = SystemTime::now();
    loop {
        std::thread::sleep(INTERVALO);
        let atual = SystemTime::now();
        // Salto no relógio (suspensão): o histórico antigo não vale mais.
        if atual.duration_since(anterior).map_or(true, |d| d > INTERVALO * 10) {
            detector = Detector::default();
            log.fechar();
        }
        anterior = atual;

        let a = sensores.ler();
        // Erros de escrita são ignorados: a próxima linha tenta de novo.
        let acao = detector.avaliar(a);
        let log_mudou = matches!(acao, Acao::Inicio(_) | Acao::Fim);
        match acao {
            Acao::Nada => {
                if calor.avaliar(&a) {
                    let _ = log.gravar(&linha(&agora(), &a));
                    log.fechar();
                }
            }
            Acao::Inicio(motivo) => {
                let mut texto = format!("\r\n--- subida rápida: {motivo}\r\n");
                let total = detector.contexto().count();
                for (i, antes) in detector.contexto().enumerate() {
                    let atras = total - 1 - i;
                    if atras == 0 {
                        texto.push_str(&linha(&agora(), antes));
                    } else {
                        let _ = write!(texto, "{}", linha(&format!("{:>15} s antes", atras), antes));
                    }
                }
                let _ = log.gravar(&texto);
            }
            Acao::Continua => {
                let _ = log.gravar(&linha(&agora(), &a));
            }
            Acao::Fim => {
                let _ = log.gravar(&format!("{}--- estabilizou\r\n", linha(&agora(), &a)));
                log.fechar();
            }
        }
        painel::publicar(a, log_mudou);
        widget::atualizar();
    }
}

//! Lê de volta as subidas gravadas em `vigia.log`.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use crate::detector::Amostra;

/// Só o fim do log é lido, para o painel abrir rápido mesmo com o arquivo cheio.
const LER_NO_MAXIMO: u64 = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fim {
    Estabilizou,
    /// O registro parou no meio da subida e o monitor só voltou depois.
    Interrompida,
    /// O monitor foi fechado ou o Windows desligou normalmente durante a subida.
    Encerrada,
    Gravando,
}

#[derive(Debug)]
pub struct Subida {
    pub inicio: String,
    pub motivo: String,
    pub pontos: Vec<(String, Amostra)>,
    pub fim: Fim,
}

impl Subida {
    /// O consumo subiu e logo voltou perto do que era, como ao abrir um programa.
    pub fn pico_curto(&self) -> bool {
        let voltou = |campo: fn(&Amostra) -> Option<f32>| {
            let v: Vec<f32> = self.pontos.iter().filter_map(|p| campo(&p.1)).collect();
            let Some(ultimo) = v.last() else { return true };
            let (min, max) = v.iter().fold((f32::MAX, f32::MIN), |(a, b), x| (a.min(*x), b.max(*x)));
            max - min < 15.0 || ultimo - min <= (max - min) / 3.0
        };
        self.fim == Fim::Estabilizou && voltou(|a| a.cpu_watts) && voltou(|a| a.gpu_watts)
    }
}

/// Subidas do log, da mais nova para a mais antiga.
pub fn carregar(log: &Path) -> Vec<Subida> {
    let mut bytes = Vec::new();
    if let Ok(mut f) = File::open(log) {
        let tamanho = f.metadata().map_or(0, |m| m.len());
        let _ = f.seek(SeekFrom::Start(tamanho.saturating_sub(LER_NO_MAXIMO)));
        let _ = f.read_to_end(&mut bytes);
    }
    interpretar(&String::from_utf8_lossy(&bytes))
}

fn interpretar(texto: &str) -> Vec<Subida> {
    let mut subidas: Vec<Subida> = Vec::new();
    let mut aberta = false;
    for linha in texto.lines() {
        if let Some(motivo) = linha.strip_prefix("--- subida rápida: ") {
            subidas.push(Subida {
                inicio: String::new(),
                motivo: motivo.into(),
                pontos: Vec::new(),
                fim: Fim::Gravando,
            });
            aberta = true;
            continue;
        }
        if !aberta {
            continue;
        }
        let Some(s) = subidas.last_mut() else { continue };
        let fim = if linha.starts_with("--- estabilizou") {
            Fim::Estabilizou
        } else if linha.starts_with("=== vigia iniciado") {
            Fim::Interrompida
        } else if linha.contains("| === ") {
            Fim::Encerrada
        } else {
            if let Some((quando, a)) = ponto(linha) {
                if s.inicio.is_empty() && !quando.ends_with("antes") {
                    s.inicio = quando.clone();
                }
                s.pontos.push((quando, a));
            }
            continue;
        };
        s.fim = fim;
        aberta = false;
    }
    subidas.retain(|s| !s.pontos.is_empty());
    subidas.reverse();
    subidas
}

/// `quando | CPU 37% 34W 55°C | GPU 9% 10W 40°C`, com `-` no lugar de sensor ausente.
fn ponto(linha: &str) -> Option<(String, Amostra)> {
    let mut partes = linha.split('|');
    let quando = partes.next()?.trim();
    let mut cpu = partes.next()?.trim().strip_prefix("CPU")?.split_whitespace().map(numero);
    let mut gpu = partes.next()?.trim().strip_prefix("GPU")?.split_whitespace().map(numero);
    let a = Amostra {
        cpu_uso: cpu.next()?,
        cpu_watts: cpu.next()?,
        cpu_temp: cpu.next().flatten(), // registros antigos não têm
        gpu_uso: gpu.next()?,
        gpu_watts: gpu.next()?,
        gpu_temp: gpu.next()?,
    };
    Some((quando.into(), a))
}

fn numero(s: &str) -> Option<f32> {
    s.trim_end_matches(|c: char| !c.is_ascii_digit()).parse().ok()
}

#[cfg(test)]
mod testes {
    use super::*;

    const LOG: &str = "\r
=== vigia iniciado\r
2026-12-26 20:54:15 | CPU  37%  34W | GPU   9%  10W  40°C\r
\r
--- subida rápida: consumo da CPU\r
              1 s antes | CPU  57%  40W | GPU  13%   9W  40°C\r
2026-12-26 20:54:33 | CPU 100%  42W  71°C | GPU    -    -     -\r
--- estabilizou\r
\r
--- subida rápida: uso da CPU\r
2026-12-26 21:00:00 | CPU  90%  60W | GPU   1%   9W  40°C\r
\r
=== vigia iniciado\r
2026-12-26 21:10:00 | CPU   5%  20W | GPU   1%   9W  40°C\r
--- subida rápida: consumo da GPU\r
2026-12-26 21:11:00 | CPU   5%  20W | GPU  99% 110W  60°C\r
2026-12-26 21:11:01 | === fechado pelo usuário\r
--- subida rápida: consumo da GPU\r
2026-12-26 21:12:00 | CPU   5%  20W | GPU  99% 110W  60°C\r
";

    #[test]
    fn reconhece_como_cada_subida_terminou() {
        let s = interpretar(LOG);
        let fins: Vec<_> = s.iter().map(|s| s.fim).collect();
        assert_eq!(fins, [Fim::Gravando, Fim::Encerrada, Fim::Interrompida, Fim::Estabilizou]);
    }

    #[test]
    fn leitura_de_calor_fora_de_subida_nao_vira_subida() {
        let calor = "2026-12-26 22:41:00 | CPU  60%  45W  85°C | GPU  50%  35W  54°C\r\n";
        assert_eq!(interpretar(&format!("{LOG}--- estabilizou\r\n{calor}")).len(), 4);
        assert_eq!(interpretar(&format!("{LOG}--- estabilizou\r\n{calor}"))[0].pontos.len(), 1);
    }

    #[test]
    fn separa_pico_curto_de_carga_mantida() {
        let com_final = |watts: u32| {
            let mut t = String::from("--- subida rápida: consumo da CPU\n");
            for w in [20, 60, 60, watts] {
                t += &format!("2026-12-26 21:00:00 | CPU 50% {w}W | GPU 1% 9W 40°C\n");
            }
            interpretar(&(t + "--- estabilizou\n")).pop().unwrap()
        };
        assert!(com_final(22).pico_curto());
        assert!(!com_final(58).pico_curto());
    }

    #[test]
    fn le_valores_inicio_e_sensor_ausente() {
        let s = interpretar(LOG).pop().unwrap();
        assert_eq!(s.inicio, "2026-12-26 20:54:33");
        assert_eq!(s.motivo, "consumo da CPU");
        assert_eq!(s.pontos.len(), 2);
        assert_eq!(s.pontos[0].0, "1 s antes");
        assert_eq!(s.pontos[0].1.gpu_temp, Some(40.0));
        assert_eq!(s.pontos[0].1.cpu_temp, None);
        assert_eq!(s.pontos[1].1.cpu_temp, Some(71.0));
        assert_eq!(s.pontos[1].1.cpu_uso, Some(100.0));
        assert_eq!(s.pontos[1].1.gpu_temp, None);
    }
}

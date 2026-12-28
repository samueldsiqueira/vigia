//! Decide quando uma subida é rápida o bastante para ir para o log.

use std::collections::VecDeque;

// Ajuste aqui a sensibilidade. Cada amostra equivale a 1 segundo.
const JANELA_CURTA: usize = 10;
const JANELA_TEMP: usize = 60;
const SUBIDA_CPU_USO: f32 = 40.0; // pontos percentuais em 10 s
const SUBIDA_CPU_WATTS: f32 = 20.0; // em 10 s
const SUBIDA_GPU_WATTS: f32 = 40.0; // em 10 s
const SUBIDA_CPU_TEMP: f32 = 15.0; // °C em 60 s
const SUBIDA_GPU_TEMP: f32 = 8.0; // °C em 60 s (temperatura reage mais devagar)
const CONFIRMAR: u32 = 2; // amostras seguidas, para ignorar picos de 1 s
const CALMARIA: u32 = 10; // segundos sem subida para encerrar o evento

pub const CPU_QUENTE: f32 = 80.0; // °C
const REPETIR_QUENTE: u32 = 10; // segundos entre registros com a CPU quente

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Amostra {
    pub cpu_uso: Option<f32>,
    pub cpu_watts: Option<f32>,
    pub cpu_temp: Option<f32>,
    pub gpu_uso: Option<f32>,
    pub gpu_temp: Option<f32>,
    pub gpu_watts: Option<f32>,
}

#[derive(Debug, PartialEq)]
pub enum Acao {
    Nada,
    /// Começou uma subida: gravar também o que veio antes dela.
    Inicio(&'static str),
    Continua,
    Fim,
}

#[derive(Default)]
pub struct Detector {
    historico: VecDeque<Amostra>,
    seguidas: u32,
    calmas: u32,
    gravando: bool,
}

impl Detector {
    pub fn avaliar(&mut self, a: Amostra) -> Acao {
        let motivo = self.motivo(&a);
        if self.historico.len() == JANELA_TEMP {
            self.historico.pop_front();
        }
        self.historico.push_back(a);

        self.seguidas = if motivo.is_some() { self.seguidas + 1 } else { 0 };
        if self.gravando {
            self.calmas = if motivo.is_some() { 0 } else { self.calmas + 1 };
            if self.calmas >= CALMARIA {
                self.gravando = false;
                return Acao::Fim;
            }
            return Acao::Continua;
        }
        match motivo {
            Some(m) if self.seguidas >= CONFIRMAR => {
                self.gravando = true;
                self.calmas = 0;
                Acao::Inicio(m)
            }
            _ => Acao::Nada,
        }
    }

    /// Últimas amostras, da mais antiga para a atual.
    pub fn contexto(&self) -> impl Iterator<Item = &Amostra> {
        let pular = self.historico.len().saturating_sub(JANELA_CURTA);
        self.historico.iter().skip(pular)
    }

    fn motivo(&self, a: &Amostra) -> Option<&'static str> {
        let subiu = |campo: fn(&Amostra) -> Option<f32>, janela: usize, limite: f32| {
            let Some(atual) = campo(a) else { return false };
            self.historico
                .iter()
                .rev()
                .take(janela)
                .filter_map(campo)
                .any(|antes| atual - antes >= limite)
        };
        if subiu(|x| x.cpu_temp, JANELA_TEMP, SUBIDA_CPU_TEMP) {
            Some("temperatura da CPU")
        } else if subiu(|x| x.gpu_temp, JANELA_TEMP, SUBIDA_GPU_TEMP) {
            Some("temperatura da GPU")
        } else if subiu(|x| x.cpu_watts, JANELA_CURTA, SUBIDA_CPU_WATTS) {
            Some("consumo da CPU")
        } else if subiu(|x| x.cpu_uso, JANELA_CURTA, SUBIDA_CPU_USO) {
            Some("uso da CPU")
        } else if subiu(|x| x.gpu_watts, JANELA_CURTA, SUBIDA_GPU_WATTS) {
            Some("consumo da GPU")
        } else {
            None
        }
    }
}

/// Calor constante não é subida, mas a última temperatura antes de uma queda importa.
#[derive(Default)]
pub struct Calor {
    espera: u32,
}

impl Calor {
    /// Verdadeiro quando esta amostra deve ser gravada.
    pub fn avaliar(&mut self, a: &Amostra) -> bool {
        self.espera = self.espera.saturating_sub(1);
        let gravar = self.espera == 0 && a.cpu_temp.is_some_and(|t| t >= CPU_QUENTE);
        if gravar {
            self.espera = REPETIR_QUENTE;
        }
        gravar
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn cpu(uso: f32) -> Amostra {
        Amostra { cpu_uso: Some(uso), ..Default::default() }
    }
    fn gpu(temp: f32) -> Amostra {
        Amostra { gpu_temp: Some(temp), ..Default::default() }
    }

    #[test]
    fn estavel_nao_grava() {
        let mut d = Detector::default();
        assert!((0..200).all(|_| d.avaliar(cpu(95.0)) == Acao::Nada));
    }

    #[test]
    fn pico_de_um_segundo_e_ignorado() {
        let mut d = Detector::default();
        for uso in [5.0, 5.0, 90.0, 5.0, 5.0] {
            assert_eq!(d.avaliar(cpu(uso)), Acao::Nada);
        }
    }

    #[test]
    fn subida_grava_e_encerra_quando_estabiliza() {
        let mut d = Detector::default();
        for _ in 0..20 {
            d.avaliar(cpu(5.0));
        }
        assert_eq!(d.avaliar(cpu(90.0)), Acao::Nada);
        assert_eq!(d.avaliar(cpu(90.0)), Acao::Inicio("uso da CPU"));
        assert_eq!(d.contexto().count(), JANELA_CURTA);
        let resto: Vec<_> = (0..40).map(|_| d.avaliar(cpu(90.0))).collect();
        assert_eq!(resto.iter().filter(|a| **a == Acao::Fim).count(), 1);
        assert_eq!(*resto.last().unwrap(), Acao::Nada);
    }

    #[test]
    fn temperatura_subindo_em_um_minuto_grava_mas_lenta_nao() {
        let mut rapida = Detector::default();
        assert!((0..60).any(|i| {
            rapida.avaliar(gpu(50.0 + i as f32 * 0.25)) == Acao::Inicio("temperatura da GPU")
        }));
        let mut lenta = Detector::default();
        assert!((0..600).all(|i| lenta.avaliar(gpu(50.0 + i as f32 * 0.05)) == Acao::Nada));
    }

    #[test]
    fn calor_constante_grava_a_cada_dez_segundos() {
        let gravadas = |temp: Option<f32>| {
            let mut c = Calor::default();
            let a = Amostra { cpu_temp: temp, ..Default::default() };
            (0..60).filter(|_| c.avaliar(&a)).count()
        };
        assert_eq!(gravadas(Some(85.0)), 6);
        assert_eq!(gravadas(Some(79.0)), 0);
        assert_eq!(gravadas(None), 0);
    }

    #[test]
    fn sensor_ausente_nao_dispara() {
        let mut d = Detector::default();
        d.avaliar(Amostra::default());
        assert_eq!(d.avaliar(cpu(90.0)), Acao::Nada);
        assert_eq!(d.avaliar(cpu(90.0)), Acao::Nada);
    }
}

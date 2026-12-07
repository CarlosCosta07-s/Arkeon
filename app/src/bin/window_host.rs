//! Executável de diagnóstico da janela host.
//!
//! Abre uma janela Winit vazia para testar o backend de plataforma. Não
//! carrega cartuchos, não inicia NitroMain e não representa o jogo em execução.

use std::process::ExitCode;

use arkeon_platform_host::WindowHost;

fn main() -> ExitCode {
    let host = match WindowHost::new() {
        Ok(host) => host,
        Err(error) => {
            eprintln!("Não foi possível inicializar a janela host: {error}");
            return ExitCode::FAILURE;
        }
    };

    eprintln!(
        "Arkeon — janela de diagnóstico. Pokémon Platinum não foi iniciado."
    );

    match host.run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Falha no host de janela: {error}");
            ExitCode::FAILURE
        }
    }
}

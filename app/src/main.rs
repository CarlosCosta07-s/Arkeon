//! Inicializador de linha de comando do Arkeon.
//!
//! Valida o cartucho Nintendo DS e abre as tabelas NitroFS sem carregar
//! antecipadamente o conteúdo completo da ROM. A execução do jogo ainda será
//! conectada ao runtime nativo em etapas posteriores.

use std::env;
use std::fs::File;
use std::path::Path;
use std::process::ExitCode;

use arkeon_cartridge::NitroFs;
use arkeon_engine::{EngineLifecycle, EnginePhase};

fn main() -> ExitCode {
    let mut arguments = env::args_os();
    let program = arguments
        .next()
        .and_then(|value| value.into_string().ok())
        .unwrap_or_else(|| "arkeon".to_owned());

    let Some(rom_path) = arguments.next() else {
        println!("Arkeon — inicializador técnico");
        println!("Uso: {program} <arquivo.nds>");
        println!("Estado: validação de cartucho e leitura das tabelas NitroFS.");
        return ExitCode::SUCCESS;
    };

    if arguments.next().is_some() {
        eprintln!("Erro: informe somente um arquivo .nds por execução.");
        return ExitCode::from(2);
    }

    match inspect_cartridge(Path::new(&rom_path)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Falha ao validar o cartucho: {error}");
            ExitCode::FAILURE
        }
    }
}

fn inspect_cartridge(path: &Path) -> Result<(), Box<dyn std::error::Error>> {
    // NitroFs lê apenas o cabeçalho e as tabelas FAT/FNT na abertura.
    // Os bytes dos arquivos internos são buscados individualmente sob demanda.
    let filesystem = NitroFs::open(File::open(path)?)?;
    let header = filesystem.header();
    let identity = header.pokemon_platinum_identity()?;
    let archive_count = filesystem
        .files()
        .iter()
        .filter(|file| file.path().to_ascii_lowercase().ends_with(".narc"))
        .count();

    let mut lifecycle = EngineLifecycle::new();
    lifecycle.transition_to(EnginePhase::CartridgeValidated)?;

    println!("Cartucho identificado com sucesso.");
    println!("Título: {}", header.title());
    println!("Região: {}", identity.region);
    println!("Código: {}", header.game_code_text());
    println!("Revisão indicada no cabeçalho: {}", identity.revision);
    println!("Tamanho do cartucho: {} bytes", filesystem.image_size());
    println!("CRC16 do cabeçalho: válido");
    println!("Entradas na FAT: {}", filesystem.file_count());
    println!(
        "Arquivos nomeados no FNT: {}",
        filesystem.named_file_count()
    );
    println!("Arquivos NARC identificados: {archive_count}");
    println!("Estado do motor: {:?}", lifecycle.phase());
    println!();
    println!("NitroFS validado. Os arquivos permanecem no cartucho e serão lidos sob demanda.");
    println!(
        "A integração do código descompilado, o renderer e os serviços DS ainda não estão conectados."
    );

    Ok(())
}

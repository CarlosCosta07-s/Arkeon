use std::env;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;
use std::process::ExitCode;

use arkeon_cartridge::{NDS_HEADER_LENGTH, NdsHeader};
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
        println!("Estado: validação inicial de cartucho; o motor de jogo ainda não está integrado.");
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
    let mut file = File::open(path)?;
    let file_length = file.metadata()?.len();
    let mut header_bytes = [0_u8; NDS_HEADER_LENGTH];

    file.read_exact(&mut header_bytes).map_err(|error| {
        if error.kind() == io::ErrorKind::UnexpectedEof {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "o arquivo é menor que o cabeçalho mínimo de um cartucho Nintendo DS",
            )
        } else {
            error
        }
    })?;

    let header = NdsHeader::parse(&header_bytes)?;
    header.validate_image_length(file_length)?;
    let identity = header.pokemon_platinum_identity()?;
    let mut lifecycle = EngineLifecycle::new();
    lifecycle.transition_to(EnginePhase::CartridgeValidated)?;

    println!("Cartucho identificado com sucesso.");
    println!("Título: {}", header.title());
    println!("Região: {}", identity.region);
    println!("Código: {}", header.game_code_text());
    println!("Revisão indicada no cabeçalho: {}", identity.revision);
    println!("Tamanho declarado: {} bytes", header.declared_rom_size());
    println!("CRC16 do cabeçalho: válido");
    println!("Estado do motor: {:?}", lifecycle.phase());
    println!();
    println!("Esta etapa apenas valida o cabeçalho. A leitura NitroFS e o motor de jogo serão implementados nas próximas fases.");

    Ok(())
}

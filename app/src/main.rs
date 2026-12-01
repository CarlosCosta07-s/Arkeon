//! Inicializador de linha de comando do Arkeon.
//!
//! Valida o cartucho Nintendo DS e abre as tabelas NitroFS sem carregar
//! antecipadamente o conteúdo completo da ROM. Também oferece diagnósticos
//! locais para listar caminhos e inspecionar um arquivo NARC sob demanda.
//! A execução do jogo ainda será conectada ao runtime nativo em etapas posteriores.

use std::env;
use std::ffi::OsString;
use std::fs::File;
use std::path::Path;
use std::process::ExitCode;

use arkeon_cartridge::{NarcArchive, NitroFs};
use arkeon_engine::{EngineLifecycle, EnginePhase};

#[derive(Debug, PartialEq, Eq)]
enum DiagnosticAction {
    Summary,
    ListFiles,
    InspectNarc(String),
}

fn main() -> ExitCode {
    let mut arguments = env::args_os();
    let program = arguments
        .next()
        .and_then(|value| value.into_string().ok())
        .unwrap_or_else(|| "arkeon".to_owned());

    let Some(rom_path) = arguments.next() else {
        print_usage(&program);
        return ExitCode::SUCCESS;
    };

    let action = match parse_action(arguments) {
        Ok(action) => action,
        Err(message) => {
            eprintln!("{message}");
            print_usage(&program);
            return ExitCode::from(2);
        }
    };

    match inspect_cartridge(Path::new(&rom_path), action) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Falha ao validar o cartucho: {error}");
            ExitCode::FAILURE
        }
    }
}

fn parse_action(
    mut arguments: impl Iterator<Item = OsString>,
) -> Result<DiagnosticAction, String> {
    let Some(command) = arguments.next() else {
        return Ok(DiagnosticAction::Summary);
    };

    if command.to_str() == Some("--list-files") {
        if arguments.next().is_some() {
            return Err("Erro: --list-files não aceita argumentos adicionais.".to_owned());
        }
        return Ok(DiagnosticAction::ListFiles);
    }

    if command.to_str() == Some("--inspect-narc") {
        let Some(path) = arguments.next() else {
            return Err("Erro: informe o caminho interno do arquivo NARC.".to_owned());
        };
        if arguments.next().is_some() {
            return Err("Erro: --inspect-narc aceita somente um caminho interno.".to_owned());
        }
        let path = path
            .into_string()
            .map_err(|_| "Erro: o caminho interno precisa ser UTF-8.".to_owned())?;
        return Ok(DiagnosticAction::InspectNarc(path));
    }

    Err("Erro: comando de diagnóstico desconhecido.".to_owned())
}

fn print_usage(program: &str) {
    println!("Arkeon — diagnóstico inicial de cartucho");
    println!("Uso:");
    println!("  {program} <arquivo.nds>");
    println!("  {program} <arquivo.nds> --list-files");
    println!("  {program} <arquivo.nds> --inspect-narc <caminho-interno>");
}

fn inspect_cartridge(
    path: &Path,
    action: DiagnosticAction,
) -> Result<(), Box<dyn std::error::Error>> {
    // NitroFs lê apenas o cabeçalho e as tabelas FAT/FNT na abertura.
    // Os bytes dos arquivos internos são buscados individualmente sob demanda.
    let mut filesystem = NitroFs::open(File::open(path)?)?;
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

    match action {
        DiagnosticAction::Summary => {}
        DiagnosticAction::ListFiles => {
            println!();
            println!("Arquivos nomeados no NitroFS:");
            for file in filesystem.files() {
                println!("{:5} {:10} {}", file.id(), file.size(), file.path());
            }
        }
        DiagnosticAction::InspectNarc(internal_path) => {
            println!();
            let archive_bytes = filesystem
                .read_file(&internal_path)?
                .ok_or_else(|| format!("arquivo interno não encontrado: {internal_path}"))?;
            let archive = NarcArchive::parse(&archive_bytes)?;
            println!("Arquivo NARC: {internal_path}");
            println!("Tamanho: {} bytes", archive.file_size());
            println!("Membros: {}", archive.member_count());
            for (index, member) in archive.members().enumerate() {
                println!("  membro {index:04}: {} bytes", member.len());
            }
        }
    }

    println!();
    println!("NitroFS validado. Os arquivos permanecem no cartucho e são lidos sob demanda.");
    println!(
        "A integração do código descompilado, o renderer e os serviços DS ainda não estão conectados."
    );

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use super::{DiagnosticAction, parse_action};

    #[test]
    fn defaults_to_summary_mode() {
        assert_eq!(
            parse_action(Vec::<OsString>::new().into_iter()).expect("ação padrão"),
            DiagnosticAction::Summary
        );
    }

    #[test]
    fn accepts_file_listing_mode() {
        let arguments = [OsString::from("--list-files")];
        assert_eq!(
            parse_action(arguments.into_iter()).expect("listar arquivos"),
            DiagnosticAction::ListFiles
        );
    }

    #[test]
    fn accepts_narc_inspection_mode() {
        let arguments = [
            OsString::from("--inspect-narc"),
            OsString::from("/a/0/0/0"),
        ];
        assert_eq!(
            parse_action(arguments.into_iter()).expect("inspecionar NARC"),
            DiagnosticAction::InspectNarc("/a/0/0/0".to_owned())
        );
    }

    #[test]
    fn rejects_unknown_diagnostic_mode() {
        let arguments = [OsString::from("--unknown")];
        assert!(parse_action(arguments.into_iter()).is_err());
    }
}

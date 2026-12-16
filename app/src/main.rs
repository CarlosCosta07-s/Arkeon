//! Inicializador de linha de comando do Arkeon.
//!
//! Valida o cartucho Nintendo DS e abre as tabelas NitroFS sem carregar
//! antecipadamente o conteúdo completo da ROM. Também oferece diagnósticos
//! locais para preparar a Main Arena, executar InitSystem e inspecionar NARCs.
//! A execução do jogo ainda será conectada ao runtime nativo em etapas posteriores.

use std::env;
use std::ffi::OsString;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use arkeon_cartridge::{
    CartridgeVerdict, NarcArchive, NcgrFile, NclrFile, NitroFs, NitroResourceFile,
    NitroResourceKind, PLATINUM_SDK_TS_DTCM_BASE, PLATINUM_SDK_TS_DTCM_END,
    PLATINUM_SDK_TS_MAIN_RAM_PHYSICAL_END, PLATINUM_SDK_TS_MAIN_RAM_START, assess_platinum_image,
    decompress_nintendo_huffman, decompress_nintendo_lz, decompress_nintendo_rle,
};
use arkeon_ds_services::{BackupFlashType, IrqMask};
use arkeon_ds_services::os_arena_ffi::Arkeon_ResetHostArenas;
use arkeon_engine::backup_flash_session::BackupFlashFileSession;
use arkeon_engine::cartridge_install::install_platinum_data;
use arkeon_engine::guest_memory::{GuestAddress, GuestMemoryDomain};
use arkeon_engine::idle_frame_pump::{IdleFrameCallbacks, IdleFramePump};
use arkeon_engine::platinum_audio_native_ffi::{
    SOUND_SYSTEM_HOST_STATUS_OK, bind_platinum_audio_runtime,
    invoke_sound_system_init_through_c_shim, invoke_sound_system_tick_through_c_shim,
};
use arkeon_engine::platinum_audio_runtime::{PlatinumAudioRuntime, read_platinum_sound_archive};
use arkeon_engine::{EnginePhase, GameRuntime, prepare_platinum_main_arena};

const MAX_NITRO_DECOMPRESSED_OUTPUT: usize = 32 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
enum DiagnosticAction {
    Summary,
    PrepareMainArena,
    PrepareOsInit,
    RunInitSystem,
    RunSoundSystemInit,
    RenderSdatSequence {
        sequence_name: String,
        duration_ms: u32,
    },
    RunSaveInit {
        save_path: PathBuf,
        local_utc_offset_minutes: i16,
    },
    ListFiles,
    ExtractData(PathBuf),
    InspectNarc(String),
    InspectNarcMember {
        archive_path: String,
        member_index: usize,
        decompress_lz: bool,
        decompress_rle: bool,
        decompress_huffman: bool,
    },
}

/// Resets process-global diagnostic services before the runtime-owned System
/// prefix and its guest Main-arena backing are released. No callbacks/workers run.
struct HostArenaResetGuard {
    active: bool,
}

impl HostArenaResetGuard {
    const fn new() -> Self {
        Self { active: true }
    }

    fn disarm(&mut self) {
        self.active = false;
    }
}

#[allow(unsafe_code)]
impl Drop for HostArenaResetGuard {
    fn drop(&mut self) {
        if self.active {
            // SAFETY: diagnostics do not leave callbacks/workers running. The
            // owner must keep GuestRuntime alive until this guard is dropped.
            unsafe { Arkeon_ResetHostArenas() };
        }
    }
}

/// Callbacks vazios para medir DISPSTAT/VCOUNT sem fingir que há gameplay ou pixels reais.
#[derive(Debug, Default)]
struct BootClockProbeCallbacks;

impl IdleFrameCallbacks for BootClockProbeCallbacks {
    fn begin_frame(&mut self, _frame_number: u64) {}
    fn commit_vblank(&mut self, _frame_number: u64) {}
    fn render(&mut self, _frame_number: u64) {}
}

/// Executa o worker de display sobre o scheduler e a sessão ARM9 reais de InitSystem.
///
/// O probe termina antes de NitroMain/InitApplication; sua saída valida apenas
/// que o relógio atualiza a memória guest e o contador de frames sem token Idle.
fn run_guest_display_clock_probe(
    mut runtime: GameRuntime,
) -> Result<GameRuntime, Box<dyn std::error::Error>> {
    let (threads, wait_queue) = {
        let guest = runtime
            .platinum_guest_session()
            .ok_or_else(|| std::io::Error::other("sessão ARM9 ausente para o display clock"))?;
        let memory = guest.memory();
        let threads = memory
            .os_thread_host_runtime()
            .ok_or_else(|| std::io::Error::other("OS_InitThread não criou o scheduler host"))?;
        let wait_queue = memory
            .os_irq_wait_queue()
            .ok_or_else(|| std::io::Error::other("fila IRQ Nitro não foi inicializada"))?;
        (threads, wait_queue)
    };

    let runtime = Arc::new(runtime);
    let pump = IdleFramePump::start(
        Arc::clone(&runtime),
        &threads,
        wait_queue,
        IrqMask::new(1),
        BootClockProbeCallbacks,
    )?;

    let deadline = Instant::now() + Duration::from_secs(2);
    while pump.issued_frames() < 2 && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(5));
    }
    let issued_frames = pump.issued_frames();
    drop(pump);

    if issued_frames < 2 {
        return Err(std::io::Error::other(format!(
            "display clock só confirmou {issued_frames} frames em 2 segundos"
        ))
        .into());
    }

    let mut runtime = Arc::try_unwrap(runtime)
        .map_err(|_| std::io::Error::other("workers do display retiveram GameRuntime após teardown"))?;
    let guest = runtime
        .platinum_guest_session()
        .ok_or_else(|| std::io::Error::other("sessão ARM9 foi removida durante o display probe"))?;
    let memory = guest.memory();
    let dispstat = memory.read_u16_le(
        GuestMemoryDomain::Arm9,
        GuestAddress::new(0x0400_0004),
    )?;
    let vcount = memory.read_u16_le(
        GuestMemoryDomain::Arm9,
        GuestAddress::new(0x0400_0006),
    )?;

    println!(
        "Display clock na sessão ARM9: {issued_frames} frames; VCOUNT={vcount}; DISPSTAT={dispstat:#06x}."
    );
    println!(
        "Probe sem gameplay: callbacks de commit/render vazios; NitroMain e pixels reais ainda não foram executados."
    );

    Ok(runtime)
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

fn parse_action(mut arguments: impl Iterator<Item = OsString>) -> Result<DiagnosticAction, String> {
    let Some(command) = arguments.next() else {
        return Ok(DiagnosticAction::Summary);
    };

    if command.to_str() == Some("--prepare-main-arena") {
        if arguments.next().is_some() {
            return Err("--prepare-main-arena não aceita argumentos adicionais.".to_owned());
        }
        return Ok(DiagnosticAction::PrepareMainArena);
    }

    if command.to_str() == Some("--prepare-os-init") {
        if arguments.next().is_some() {
            return Err("--prepare-os-init não aceita argumentos adicionais.".to_owned());
        }
        return Ok(DiagnosticAction::PrepareOsInit);
    }

    if command.to_str() == Some("--run-init-system") {
        if arguments.next().is_some() {
            return Err("--run-init-system não aceita argumentos adicionais.".to_owned());
        }
        return Ok(DiagnosticAction::RunInitSystem);
    }

    if command.to_str() == Some("--run-sound-system-init") {
        if arguments.next().is_some() {
            return Err("--run-sound-system-init não aceita argumentos adicionais.".to_owned());
        }
        return Ok(DiagnosticAction::RunSoundSystemInit);
    }

    if command.to_str() == Some("--render-sdat-sequence") {
        let Some(sequence_name) = arguments.next() else {
            return Err("Erro: informe o nome exato da sequência SDAT.".to_owned());
        };
        let sequence_name = sequence_name
            .into_string()
            .map_err(|_| "Erro: o nome da sequência precisa ser UTF-8.".to_owned())?;
        if sequence_name.is_empty() {
            return Err("Erro: o nome da sequência não pode ser vazio.".to_owned());
        }
        let Some(duration) = arguments.next() else {
            return Err("Erro: informe a duração de renderização em milissegundos.".to_owned());
        };
        let duration_ms = duration
            .into_string()
            .map_err(|_| "Erro: a duração precisa ser numérica.".to_owned())?
            .parse::<u32>()
            .map_err(|_| "Erro: a duração precisa ser um inteiro em milissegundos.".to_owned())?;
        if !(1..=10_000).contains(&duration_ms) {
            return Err("Erro: a duração deve estar entre 1 e 10000 ms.".to_owned());
        }
        if arguments.next().is_some() {
            return Err("--render-sdat-sequence aceita somente nome e duração.".to_owned());
        }
        return Ok(DiagnosticAction::RenderSdatSequence {
            sequence_name,
            duration_ms,
        });
    }

    if command.to_str() == Some("--run-save-init") {
        let Some(save_path) = arguments.next() else {
            return Err("Erro: informe o caminho local do arquivo .sav.".to_owned());
        };
        let Some(offset) = arguments.next() else {
            return Err("Erro: informe o offset UTC local em minutos (ex.: -180).".to_owned());
        };
        if arguments.next().is_some() {
            return Err("--run-save-init aceita somente o caminho .sav e o offset UTC.".to_owned());
        }
        let offset = offset
            .into_string()
            .map_err(|_| "Erro: o offset UTC precisa ser numérico.".to_owned())?
            .parse::<i16>()
            .map_err(|_| "Erro: o offset UTC precisa ser um inteiro em minutos.".to_owned())?;
        if !(-14 * 60..=14 * 60).contains(&offset) {
            return Err("Erro: o offset UTC deve estar entre -840 e +840 minutos.".to_owned());
        }
        return Ok(DiagnosticAction::RunSaveInit {
            save_path: PathBuf::from(save_path),
            local_utc_offset_minutes: offset,
        });
    }

    if command.to_str() == Some("--list-files") {
        if arguments.next().is_some() {
            return Err("Erro: --list-files não aceita argumentos adicionais.".to_owned());
        }
        return Ok(DiagnosticAction::ListFiles);
    }

    if command.to_str() == Some("--extract-data") {
        let Some(cache_root) = arguments.next() else {
            return Err(
                "Erro: informe a pasta privada onde os dados extraídos serão armazenados."
                    .to_owned(),
            );
        };
        if arguments.next().is_some() {
            return Err("Erro: --extract-data aceita somente a pasta de cache.".to_owned());
        }
        return Ok(DiagnosticAction::ExtractData(PathBuf::from(cache_root)));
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

    if command.to_str() == Some("--inspect-narc-member") {
        let Some(path) = arguments.next() else {
            return Err("Erro: informe o caminho interno do arquivo NARC.".to_owned());
        };
        let path = path
            .into_string()
            .map_err(|_| "Erro: o caminho interno precisa ser UTF-8.".to_owned())?;

        let Some(member_index) = arguments.next() else {
            return Err("Erro: informe o índice do membro NARC.".to_owned());
        };
        let member_index = member_index
            .into_string()
            .map_err(|_| "Erro: o índice do membro precisa ser um número.".to_owned())?
            .parse::<usize>()
            .map_err(|_| {
                "Erro: o índice do membro precisa ser um inteiro não negativo.".to_owned()
            })?;

        let (decompress_lz, decompress_rle, decompress_huffman) = match arguments.next() {
            None => (false, false, false),
            Some(flag) if flag.to_str() == Some("--decompress-lz") => (true, false, false),
            Some(flag) if flag.to_str() == Some("--decompress-rle") => (false, true, false),
            Some(flag) if flag.to_str() == Some("--decompress-huffman") => (false, false, true),
            Some(_) => {
                return Err("Erro: escolha somente --decompress-lz, --decompress-rle ou --decompress-huffman.".to_owned());
            }
        };
        if arguments.next().is_some() {
            return Err("Erro: argumentos adicionais após a opção de inspeção.".to_owned());
        }

        return Ok(DiagnosticAction::InspectNarcMember {
            archive_path: path,
            member_index,
            decompress_lz,
            decompress_rle,
            decompress_huffman,
        });
    }

    Err("Erro: comando de diagnóstico desconhecido.".to_owned())
}

fn print_usage(program: &str) {
    println!("Arkeon — diagnóstico inicial de cartucho");
    println!("Uso:");
    println!("  {program} <arquivo.nds>");
    println!("  {program} <arquivo.nds> --prepare-main-arena");
    println!("  {program} <arquivo.nds> --prepare-os-init");
    println!("  {program} <arquivo.nds> --run-init-system");
    println!("  {program} <arquivo.nds> --run-sound-system-init");
    println!("  {program} <arquivo.nds> --render-sdat-sequence <nome> <duração-ms>");
    println!("  {program} <arquivo.nds> --run-save-init <arquivo.sav> <offset-UTC-minutos>");
    println!("  {program} <arquivo.nds> --list-files");
    println!("  {program} <arquivo.nds> --extract-data <cache-root>");
    println!("  {program} <arquivo.nds> --inspect-narc <caminho-interno>");
    println!(
        "  {program} <arquivo.nds> --inspect-narc-member <caminho-interno> <índice> [--decompress-lz|--decompress-rle|--decompress-huffman]"
    );
}

#[allow(unsafe_code)]
fn inspect_cartridge(
    path: &Path,
    action: DiagnosticAction,
) -> Result<(), Box<dyn std::error::Error>> {
    if let DiagnosticAction::ExtractData(cache_root) = &action {
        let mut last_percentage = None;
        let report = install_platinum_data(File::open(path)?, cache_root, &[], |progress| {
            let percentage = progress
                .bytes_completed
                .saturating_mul(100)
                .checked_div(progress.bytes_total)
                .unwrap_or(100);
            if last_percentage != Some(percentage) {
                let current = progress
                    .current_path
                    .as_deref()
                    .unwrap_or("preparando inventário NitroFS");
                eprintln!(
                    "Extração: {percentage}% ({}/{} arquivos; {} / {} bytes) — {current}",
                    progress.files_completed,
                    progress.files_total,
                    progress.bytes_completed,
                    progress.bytes_total
                );
                last_percentage = Some(percentage);
            }
            true
        })?;

        println!("Instalação local concluída.");
        println!(
            "Código: {} | revisão: {}",
            report.game_code, report.revision
        );
        println!("Fingerprint SHA-1: {}", report.image_digest);
        println!("Arquivos verificados: {}", report.files);
        println!("Overlays ARM9/ARM7 catalogados: {}", report.overlays);
        println!("Dados extraídos/verificados: {} bytes", report.bytes);
        println!("Cache: {}", report.cache_directory.display());
        println!("Raiz NitroFS para o VFS: {}", report.data_root.display());
        println!(
            "Cache reutilizado: {}",
            if report.reused_existing_cache {
                "sim"
            } else {
                "não"
            }
        );
        if report.source_verdict == CartridgeVerdict::ModifiedOrUnknown {
            println!(
                "Aviso: o cartucho passou na validação estrutural, mas não corresponde a um fingerprint catalogado."
            );
        }
        println!("Esta etapa prepara dados; ainda não inicia o jogo.");
        return Ok(());
    }

    // A avaliação calcula o fingerprint em fluxo e preserva o cursor.
    // O catálogo permanece vazio até que hashes oficiais/revisões tenham
    // proveniência independente documentada; nesse caso, imagens Platinum
    // estruturalmente válidas aparecem como não verificadas, não como originais.
    let mut cartridge = File::open(path)?;
    let assessment = assess_platinum_image(&mut cartridge, &[])?;
    match assessment.verdict() {
        CartridgeVerdict::Damaged | CartridgeVerdict::Unsupported => {
            let reason = assessment
                .problem()
                .map(ToString::to_string)
                .unwrap_or_else(|| "imagem não reconhecida como Platinum válido".to_owned());
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, reason).into());
        }
        CartridgeVerdict::Verified => {
            println!("Fingerprint SHA-1 reconhecido no catálogo.");
        }
        CartridgeVerdict::ModifiedOrUnknown => {
            println!("Platinum reconhecido estruturalmente; fingerprint não catalogado.");
            println!("A imagem pode ser original ainda não catalogada ou modificada.");
        }
    }
    if let Some(digest) = assessment.digest() {
        println!("SHA-1 da imagem: {digest}");
    }

    // NitroFs lê as tabelas e mantém os arquivos do cartucho sob demanda.
    let mut filesystem = NitroFs::open(cartridge)?;
    let header = filesystem.header();
    let identity = assessment
        .identity()
        .ok_or_else(|| std::io::Error::other("identidade Platinum ausente após a avaliação"))?;
    let archive_count = filesystem
        .files()
        .iter()
        .filter(|file| file.path().to_ascii_lowercase().ends_with(".narc"))
        .count();

    let mut runtime = GameRuntime::new();
    runtime.transition_to(EnginePhase::CartridgeValidated)?;

    println!("Cartucho identificado com sucesso.");
    println!("Título: {}", header.title());
    println!("Região: {}", identity.region);
    println!("Código: {}", header.game_code_text());
    println!("Revisão indicada no cabeçalho: {}", identity.revision);
    println!("Tamanho do cartucho: {} bytes", filesystem.image_size());
    println!("CRC16 do cabeçalho: válido");
    println!("Estrutura FAT/FNT e tabelas de overlays: válida");
    println!("Entradas na FAT: {}", filesystem.file_count());
    println!(
        "Arquivos nomeados no FNT: {}",
        filesystem.named_file_count()
    );
    println!("Arquivos NARC identificados: {archive_count}");
    println!("Estado do motor: {:?}", runtime.phase());

    match action {
        DiagnosticAction::Summary => {}
        DiagnosticAction::PrepareMainArena => {
            let preparation =
                prepare_platinum_main_arena(&mut filesystem, MAX_NITRO_DECOMPRESSED_OUTPUT, 32)?;
            runtime.transition_to(EnginePhase::LoadingGameData)?;
            // O GameRuntime passa a ser dono do mesmo mapa guest até o teardown.
            let guest_session = preparation.install_into_guest_session()?;
            runtime.attach_platinum_guest_session(guest_session)?;
            let guest_session = runtime
                .platinum_guest_session()
                .expect("sessão ARM9 acabou de ser anexada");
            let layout = guest_session.layout().clone();
            let dtcm_layout = guest_session.dtcm_layout().clone();
            let backings = guest_session.backings();

            let mut main_ram_start_probe = [0_u8; 4];
            let mut main_ram_end_probe = [0_u8; 4];
            let mut dtcm_start_probe = [0_u8; 4];
            let mut dtcm_end_probe = [0_u8; 4];
            guest_session.memory().read(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(PLATINUM_SDK_TS_MAIN_RAM_START),
                &mut main_ram_start_probe,
            )?;
            guest_session.memory().read(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(PLATINUM_SDK_TS_MAIN_RAM_PHYSICAL_END - 4),
                &mut main_ram_end_probe,
            )?;
            guest_session.memory().read(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(PLATINUM_SDK_TS_DTCM_BASE),
                &mut dtcm_start_probe,
            )?;
            guest_session.memory().read(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(PLATINUM_SDK_TS_DTCM_END - 4),
                &mut dtcm_end_probe,
            )?;

            let system_stack = dtcm_layout.system_stack_range();
            let irq_stack = dtcm_layout.irq_stack_range();
            println!();
            println!("Perfil de Main Arena: NitroSDK SDK_4M + SDK_TS");
            println!("SDK_MAIN_ARENA_LO: {:#010X}", layout.linker_low());
            println!("Main Arena high (exclusivo): {:#010X}", layout.arena_high());
            println!("Capacidade do backing host: {} bytes", layout.capacity());
            println!(
                "Bytes mínimos conhecidos de InitSystem (preSize máximo): {}",
                guest_session.minimum_known_boot_bytes()
            );
            println!(
                "Alinhamento físico do backing host: {} bytes",
                guest_session.host_base_alignment()
            );
            println!(
                "Main RAM ARM9 instalada: {:#010X}..{:#010X} ({} bytes, região {})",
                PLATINUM_SDK_TS_MAIN_RAM_START,
                PLATINUM_SDK_TS_MAIN_RAM_PHYSICAL_END,
                guest_session.main_ram_backing_size(),
                backings.main_ram_region().get()
            );
            println!(
                "DTCM ARM9 instalado: {:#010X}..{:#010X} ({} bytes, região {})",
                PLATINUM_SDK_TS_DTCM_BASE,
                PLATINUM_SDK_TS_DTCM_END,
                guest_session.dtcm_backing_size(),
                backings.dtcm_region().get()
            );
            println!(
                "DTCM autoload high-watermark: {:?}; arena candidata: {:#010X}",
                dtcm_layout.autoload_high_watermark(),
                dtcm_layout.arena_low_candidate()
            );
            println!(
                "System stack: {:#010X}..{:#010X}",
                system_stack.start, system_stack.end
            );
            println!(
                "IRQ stack: {:#010X}..{:#010X}",
                irq_stack.start, irq_stack.end
            );
            println!("Leituras guest nas extremidades de Main RAM e DTCM: aprovadas");
            println!("Imagem ARM9 estática e seções copy/autoload instaladas na sessão guest.");
            println!("OS_InitArena ainda não foi executado por este diagnóstico.");
            println!("OS_Init / InitSystem / NitroMain não foram executados.");
        }
        DiagnosticAction::RunInitSystem => {
            let preparation =
                prepare_platinum_main_arena(&mut filesystem, MAX_NITRO_DECOMPRESSED_OUTPUT, 32)?;
            runtime.transition_to(EnginePhase::LoadingGameData)?;

            // Keep the global Main Arena bindings alive until the guest session drops.
            // O GameRuntime (declarado antes) sobrevive a este guard.
            let _arena_reset = HostArenaResetGuard::new();
            let guest_session = preparation.install_into_guest_session()?;
            runtime.attach_platinum_guest_session(guest_session)?;

            // O NitroFS persistente possui um handle independente do cartucho; o
            // NitroFs original acima continua sendo a fonte do staging ARM9.
            let runtime_reader: arkeon_engine::platinum_system_session::PlatinumCartridgeReader =
                Box::new(File::open(path)?);
            let nitro_runtime = arkeon_engine::nitro_fs_runtime::NitroFsRuntime::new_owned(
                runtime_reader,
                std::sync::Arc::new(
                    arkeon_engine::nitro_fs_archive_registry::FsArchiveTokenRegistry::new(),
                ),
                arkeon_engine::data_vfs::DataVfs::empty(),
            )?;
            runtime.attach_platinum_nitro_fs(nitro_runtime)?;

            println!();
            println!(
                "Executando InitSystem, InitVRAM e InitKeypadAndTouchpad originais no GameRuntime persistente..."
            );
            let boot = runtime.run_platinum_init_system()?.clone();
            let report = &boot.init_system;
            let post_init = &boot.post_init;

            println!("InitSystem retornou com sucesso.");
            println!(
                "Entry point host: {:#018X}",
                report.init_system_entry_address
            );
            println!("gSystem host: {:#018X}", report.system_address);
            println!("Heaps Platinum: {}", report.platinum_heap_initialized);
            println!(
                "Task managers Main/VBlank/PostVBlank/Print: {:?}",
                report.system_task_managers_initialized
            );
            println!("Ponteiros gSystem: {:X?}", report.task_manager_addresses);
            println!(
                "GX inicializado: {}; FAT: {} bytes; FNT: {} bytes; FAT/FNT total: {} bytes",
                report.gx_initialized, report.fat_size, report.fnt_size, report.nitro_fs_table_size
            );
            println!(
                "VRAM original: {} bytes zerados; OAM: {} palavras inicializadas; palette: {} bytes zerados",
                post_init.cleared_vram_bytes,
                post_init.initialized_oam_words,
                post_init.cleared_palette_bytes
            );
            println!(
                "Bancos VRAM após a rotina original: {:02X?}; touchscreen: {}",
                post_init.vram_bank_controls, post_init.touch_adapter_initialized
            );

            // As etapas seguintes reutilizam a mesma sessão, heaps, gSystem e
            // NitroFS retidos pelo runtime, como fará o laço de frames.
            let (top_backlight, bottom_backlight) =
                runtime.with_platinum_system_bindings(|| {
                    arkeon_engine::platinum_boot_ffi::platinum_pm_backlight_state().ok_or_else(
                        || std::io::Error::other("PM_GetBackLight não recebeu resposta PXI"),
                    )
                })??;
            println!(
                "PM_GetBackLight original: tela superior {}; tela inferior {}",
                if top_backlight { "ligada" } else { "desligada" },
                if bottom_backlight {
                    "ligada"
                } else {
                    "desligada"
                }
            );

            println!("Executando sub_0202419C original...");
            runtime.initialize_platinum_scene_state()?;
            println!(
                "Estado de troca de buffers original inicializado; G3X_Reset/G3_SwapBuffers ainda pendentes."
            );
            println!(
                "Estado de cena original preparado; G3X_Reset/G3_SwapBuffers ainda pendentes."
            );

            println!("Executando InitRTC original dentro do GameRuntime persistente...");
            let rtc = runtime.initialize_platinum_rtc()?;
            println!(
                "RTC original: 20{:02}-{:02}-{:02} {:02}:{:02}:{:02}; dia da semana {}; timestamp {}",
                rtc.year_since_2000,
                rtc.month,
                rtc.day,
                rtc.hour,
                rtc.minute,
                rtc.second,
                rtc.weekday,
                rtc.timestamp
            );

            println!("Validando o relógio de display na sessão ARM9 persistente...");
            runtime = run_guest_display_clock_probe(runtime)?;
            println!("Prefixo de hardware de NitroMain validado até InitRTC.");
            println!(
                "InitApplication, SaveData_Init, áudio e loop de frames ainda não foram executados."
            );
            println!(
                "Sessão ARM9, heaps, gSystem e NitroFS permanecem no GameRuntime até Stopped."
            );
        }
        DiagnosticAction::RunSoundSystemInit => {
            let runtime_reader: arkeon_engine::platinum_system_session::PlatinumCartridgeReader =
                Box::new(File::open(path)?);
            let nitro_fs = arkeon_engine::nitro_fs_runtime::NitroFsRuntime::new_owned(
                runtime_reader,
                std::sync::Arc::new(
                    arkeon_engine::nitro_fs_archive_registry::FsArchiveTokenRegistry::new(),
                ),
                arkeon_engine::data_vfs::DataVfs::empty(),
            )?;
            nitro_fs.init(1)?;

            println!();
            println!("Lendo data/sound/pl_sound_data.sdat do NitroFS do cartucho...");
            let sdat_bytes = read_platinum_sound_archive(&nitro_fs)?;
            println!("SDAT carregado: {} bytes.", sdat_bytes.len());

            let mut audio_runtime = PlatinumAudioRuntime::new(&sdat_bytes, 32_768)?;
            let global_group = audio_runtime
                .group_index_by_name("GROUP_GLOBAL")
                .ok_or_else(|| {
                    std::io::Error::other("GROUP_GLOBAL não existe na tabela SYMB do SDAT.")
                })?;
            println!("GROUP_GLOBAL: índice INFO {global_group}.");

            // O mesmo binding TLS e os mesmos símbolos C usados por NitroMain
            // são exercitados, mas NitroMain e o loop do jogo não são iniciados.
            // O guarda mantém o empréstimo exclusivo durante toda a chamada C;
            // as métricas do runtime são consultadas somente depois do drop.
            let (init_status, tick_status) = {
                let _audio_binding = bind_platinum_audio_runtime(&mut audio_runtime);
                let init_status = invoke_sound_system_init_through_c_shim();
                if init_status != SOUND_SYSTEM_HOST_STATUS_OK {
                    return Err(std::io::Error::other(format!(
                        "SoundSystem_Init host falhou com status {init_status}."
                    ))
                    .into());
                }
                let tick_status = invoke_sound_system_tick_through_c_shim();
                (init_status, tick_status)
            };
            if tick_status != SOUND_SYSTEM_HOST_STATUS_OK {
                return Err(std::io::Error::other(format!(
                    "SoundSystem_Tick host falhou com status {tick_status}."
                ))
                .into());
            }

            let prepared_resources = audio_runtime
                .prepared_group_resource_count(usize::from(global_group))
                .ok_or_else(|| {
                    std::io::Error::other("GROUP_GLOBAL não foi retido pelo runtime de áudio.")
                })?;
            println!(
                "SoundSystem_Init C: status {init_status}; {prepared_resources} descritores de recurso GROUP_GLOBAL preparados."
            );
            println!("SoundSystem_Tick C: status {tick_status}.");
            println!(
                "Sequências ativas: {}; canais de áudio ocupados: {}.",
                audio_runtime.active_sequence_count(),
                audio_runtime.occupied_channel_count()
            );
            println!(
                "Limite: este diagnóstico não inicializa NNS/ARM7, não reproduz BGM/SFX e não chama NitroMain."
            );
        }
        DiagnosticAction::RenderSdatSequence {
            sequence_name,
            duration_ms,
        } => {
            let runtime_reader: arkeon_engine::platinum_system_session::PlatinumCartridgeReader =
                Box::new(File::open(path)?);
            let nitro_fs = arkeon_engine::nitro_fs_runtime::NitroFsRuntime::new_owned(
                runtime_reader,
                std::sync::Arc::new(
                    arkeon_engine::nitro_fs_archive_registry::FsArchiveTokenRegistry::new(),
                ),
                arkeon_engine::data_vfs::DataVfs::empty(),
            )?;
            nitro_fs.init(1)?;

            println!();
            println!("Lendo data/sound/pl_sound_data.sdat do NitroFS do cartucho...");
            let sdat_bytes = read_platinum_sound_archive(&nitro_fs)?;
            let mut audio_runtime = PlatinumAudioRuntime::new(&sdat_bytes, 32_768)?;
            let global_group = audio_runtime
                .group_index_by_name("GROUP_GLOBAL")
                .ok_or_else(|| std::io::Error::other("GROUP_GLOBAL não existe no bloco SYMB."))?;
            let tick_status = {
                let _audio_binding = bind_platinum_audio_runtime(&mut audio_runtime);
                let init_status = invoke_sound_system_init_through_c_shim();
                if init_status != SOUND_SYSTEM_HOST_STATUS_OK {
                    return Err(std::io::Error::other(format!(
                        "SoundSystem_Init host falhou com status {init_status}."
                    ))
                    .into());
                }
                invoke_sound_system_tick_through_c_shim()
            };
            if tick_status != SOUND_SYSTEM_HOST_STATUS_OK {
                return Err(std::io::Error::other(format!(
                    "SoundSystem_Tick host falhou com status {tick_status}."
                ))
                .into());
            }
            let group_resources = audio_runtime
                .prepared_group_resource_count(usize::from(global_group))
                .ok_or_else(|| {
                    std::io::Error::other("GROUP_GLOBAL não foi retido pelo runtime.")
                })?;

            let sequence_index = audio_runtime
                .sequence_index_by_name(&sequence_name)
                .ok_or_else(|| {
                    std::io::Error::other(format!(
                        "A sequência {sequence_name} não existe no bloco SYMB."
                    ))
                })?;
            let handle = audio_runtime.start_sequence_by_name(&sequence_name, 0)?;

            let frames = (32_768_u64 * u64::from(duration_ms)).div_ceil(1_000);
            let sample_count = usize::try_from(frames)?
                .checked_mul(2)
                .ok_or_else(|| std::io::Error::other("buffer PCM excede o tamanho permitido."))?;
            let mut pcm = Vec::new();
            pcm.try_reserve_exact(sample_count)?;
            pcm.resize(sample_count, 0.0_f32);

            let rendered_frames = audio_runtime.render_f32(&mut pcm)?;
            let mut peak = 0.0_f64;
            let mut sum_squares = 0.0_f64;
            for sample in pcm.iter().copied() {
                if !sample.is_finite() {
                    return Err(
                        std::io::Error::other("o mixer produziu amostra PCM não finita.").into(),
                    );
                }
                let value = f64::from(sample);
                peak = peak.max(value.abs());
                sum_squares += value * value;
            }
            let sample_count = u32::try_from(pcm.len())?;
            let rms = (sum_squares / f64::from(sample_count)).sqrt();
            let _ = audio_runtime.stop_sequence(handle)?;

            println!("GROUP_GLOBAL: {group_resources} descritores preparados.");
            println!("Sequência: {sequence_name} (INFO SEQ #{sequence_index}), player 0.");
            println!("SoundSystem_Init/Tick C: OK.");
            println!(
                "Render PCM: {rendered_frames} frames efetivos / {frames} solicitados a 32768 Hz."
            );
            println!("Pico normalizado: {peak:.6}; RMS: {rms:.6}.");
            if peak > 0.000_001 {
                println!("Resultado: o mixer produziu PCM não silencioso.");
            } else {
                println!(
                    "Resultado: o bloco ficou silencioso; verificar a sequência e seus recursos."
                );
            }
            println!(
                "Limite: a saída foi renderizada em memória; este diagnóstico não abriu dispositivo de áudio, não executou NitroMain e não comprova BGM durante gameplay."
            );
        }
        DiagnosticAction::RunSaveInit {
            save_path,
            local_utc_offset_minutes,
        } => {
            let preparation =
                prepare_platinum_main_arena(&mut filesystem, MAX_NITRO_DECOMPRESSED_OUTPUT, 32)?;
            runtime.transition_to(EnginePhase::LoadingGameData)?;
            runtime.configure_host_rtc(local_utc_offset_minutes)?;

            // O reset é desarmado somente depois que GameRuntime libera
            // SaveData antes dos heaps e remove bindings antes dos backings.
            let mut arena_reset = HostArenaResetGuard::new();
            let operation = (|| -> Result<(), Box<dyn std::error::Error>> {
                let guest_session = preparation.install_into_guest_session()?;
                runtime.attach_platinum_guest_session(guest_session)?;

                let backup = BackupFlashFileSession::open(&save_path, BackupFlashType::Flash4Mbit)?;
                let save_image_was_persisted = backup.has_persisted_image();
                runtime.attach_platinum_backup_session(backup)?;

                let runtime_reader: arkeon_engine::platinum_system_session::PlatinumCartridgeReader =
                    Box::new(File::open(path)?);
                let nitro_runtime = arkeon_engine::nitro_fs_runtime::NitroFsRuntime::new_owned(
                    runtime_reader,
                    std::sync::Arc::new(
                        arkeon_engine::nitro_fs_archive_registry::FsArchiveTokenRegistry::new(),
                    ),
                    arkeon_engine::data_vfs::DataVfs::empty(),
                )?;
                runtime.attach_platinum_nitro_fs(nitro_runtime)?;

                println!();
                println!("Executando InitSystem original para preparar SaveData...");
                let boot = runtime.run_platinum_init_system()?.clone();
                println!(
                    "InitSystem: heaps={}, task managers={:?}, GX={}",
                    boot.init_system.platinum_heap_initialized,
                    boot.init_system.system_task_managers_initialized,
                    boot.init_system.gx_initialized
                );

                println!("Executando sub_0202419C original...");
                runtime.initialize_platinum_scene_state()?;

                println!("Executando InitRTC original...");
                let rtc = runtime.initialize_platinum_rtc()?;
                println!(
                    "RTC Platinum: 20{:02}-{:02}-{:02} {:02}:{:02}:{:02} (offset UTC {:+} min)",
                    rtc.year_since_2000,
                    rtc.month,
                    rtc.day,
                    rtc.hour,
                    rtc.minute,
                    rtc.second,
                    local_utc_offset_minutes
                );

                println!("Executando SaveData_Init original...");
                runtime.initialize_platinum_save_data()?;
                let state = runtime.with_platinum_save_data(|save| {
                    (
                        save.load_result(),
                        save.backup_exists(),
                        save.data_exists(),
                        save.is_new_game_data(),
                        save.full_save_required(),
                    )
                })?;
                println!("SaveData_Init: LOAD_RESULT={}", state.0);
                println!("Dispositivo backup reconhecido pelo jogo: {}", state.1);
                println!("Save válido encontrado: {}", state.2);
                println!("Flag original de novo jogo: {}", state.3);
                println!("Gravação completa necessária: {}", state.4);
                println!(
                    "Imagem .sav já existente ao abrir: {}",
                    save_image_was_persisted
                );
                println!("Arquivo de backup: {}", save_path.display());
                println!(
                    "Persistência: não solicitada; a sessão não chama BackupFlashFileSession::persist."
                );
                println!(
                    "Limite do diagnóstico: InitApplication, NitroMain, áudio, overlays de abertura e loop de frames não foram executados."
                );
                Ok(())
            })();

            runtime.transition_to(EnginePhase::Stopped)?;
            let reset = runtime.reset_platinum_machine()?;
            arena_reset.disarm();
            println!(
                "Teardown: SaveData liberado antes dos heaps; sessão guest/NitroFS/backup liberados: {}/{}/{}",
                reset.released_guest_session,
                reset.released_nitro_fs,
                reset.released_backup_session
            );
            operation?;
        }
        DiagnosticAction::PrepareOsInit => {
            let preparation =
                prepare_platinum_main_arena(&mut filesystem, MAX_NITRO_DECOMPRESSED_OUTPUT, 32)?;
            runtime.transition_to(EnginePhase::LoadingGameData)?;

            // O prefixo System é propriedade boxed da sessão ARM9; seu endereço
            // permanece estável enquanto os símbolos C estiverem vinculados.
            let _arena_reset = HostArenaResetGuard::new();
            let guest_session = preparation.install_into_guest_session()?;
            let main_arena_low = guest_session.layout().linker_low();
            let main_arena_high = guest_session.layout().arena_high();
            runtime.attach_platinum_guest_session(guest_session)?;
            let backings = runtime
                .platinum_guest_session()
                .expect("sessão ARM9 acabou de ser anexada")
                .backings();
            // preSize=0 é intencional neste diagnóstico: a coleta dos oito
            // words por OS_GetLowEntropyData ainda não foi conectada. O MD5
            // e a soma/alinhamento de Platinum já possuem teste independente.
            // A API do proprietário mantém System e GuestMemory no mesmo ciclo.
            let report = runtime
                .platinum_guest_session_mut()
                .expect("sessão ARM9 permanece anexada")
                .initialize_diagnostic_platinum_heap_and_task_managers(512, 0)?;

            println!();
            println!("Fundação host de OS_Init validada para Platinum.");
            println!(
                "Main RAM ARM9 instalada: {:#010X}..{:#010X}, região {}",
                PLATINUM_SDK_TS_MAIN_RAM_START,
                PLATINUM_SDK_TS_MAIN_RAM_PHYSICAL_END,
                backings.main_ram_region().get()
            );
            println!(
                "DTCM ARM9 instalado: {:#010X}..{:#010X}, região {}",
                PLATINUM_SDK_TS_DTCM_BASE,
                PLATINUM_SDK_TS_DTCM_END,
                backings.dtcm_region().get()
            );
            println!(
                "OS_InitArena executado nesta chamada: {}",
                report.foundation.arena_initialized_by_call
            );
            println!(
                "PXI_Init + handshake IPCSYNC: {}",
                report.foundation.pxi_initialized
            );
            println!(
                "OS_InitLock concluído em {} passos cooperativos",
                report.foundation.lock_pair.scheduler_steps
            );
            println!("OS_InitArenaEx: {}", report.foundation.arena_ex_initialized);
            println!(
                "OS_InitIrqTable: {}",
                report.foundation.irq_table_initialized
            );
            println!(
                "Handler PXI IRQ18 preservado: {}",
                report.foundation.pxi_irq_handler_preserved
            );
            println!(
                "Heap_InitSystem / quatro heaps raiz: {}",
                report.heap_tables_initialized
            );
            println!(
                "SysTaskManagers Main/VBlank/PostVBlank/Print (160/32/32/4): {}",
                report.task_managers_initialized
            );
            println!(
                "preSize do diagnóstico: {} (coleta OS_GetLowEntropyData pendente)",
                report.pre_size
            );
            println!(
                "Ponteiros dos managers: {:?}",
                runtime
                    .platinum_guest_session()
                    .expect("sessão ARM9 permanece anexada")
                    .system_task_manager_pointers()
                    .map(|pointer| pointer as usize)
            );
            println!(
                "Limite Main Arena: {:#010X}..{:#010X}",
                main_arena_low, main_arena_high
            );
            println!(
                "Diagnóstico parcial: OS_InitException, MI_Init, VAlarm, VRAM-exclusive, OS_InitThread/Reset, CTRDG/CARD/PM e OSi_WaitVCount0 ainda não foram executados; FX/GX, OS_InitTick, FS_Init/FS_LoadTable, InitApplication e NitroMain também permanecem pendentes."
            );
        }
        DiagnosticAction::ListFiles => {
            println!();
            println!("Arquivos nomeados no NitroFS:");
            for file in filesystem.files() {
                println!("{:5} {:10} {}", file.id(), file.size(), file.path());
            }
        }
        DiagnosticAction::ExtractData(_) => {
            unreachable!("a extração foi tratada antes do diagnóstico NitroFS")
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
        DiagnosticAction::InspectNarcMember {
            archive_path,
            member_index,
            decompress_lz,
            decompress_rle,
            decompress_huffman,
        } => {
            println!();
            let archive_bytes = filesystem
                .read_file(&archive_path)?
                .ok_or_else(|| format!("arquivo interno não encontrado: {archive_path}"))?;
            let archive = NarcArchive::parse(&archive_bytes)?;
            let member = archive
                .member(member_index)
                .ok_or_else(|| format!("membro {member_index} não existe em {archive_path}"))?;

            println!("Arquivo NARC: {archive_path}");
            println!("Membro: {member_index}");
            println!("Tamanho armazenado: {} bytes", member.len());
            println!(
                "Primeiro byte: {:#04x}",
                member.first().copied().unwrap_or(0)
            );
            if let Some(signature) = member.get(..4) {
                println!(
                    "Assinatura armazenada: {}",
                    String::from_utf8_lossy(signature)
                );
            }

            if has_uncompressed_nitro_header(member) {
                if decompress_lz || decompress_rle || decompress_huffman {
                    println!("O membro já contém um recurso Nitro descomprimido.");
                }
                inspect_nitro_resource(member)?;
            } else if decompress_lz {
                let decoded = decompress_nintendo_lz(member, MAX_NITRO_DECOMPRESSED_OUTPUT)?;
                println!("Formato LZ: {:?}", decoded.format());
                println!("Tamanho descomprimido: {} bytes", decoded.bytes().len());
                println!("Bytes comprimidos consumidos: {}", decoded.input_consumed());
                println!("Bytes finais/padding: {}", decoded.trailing_bytes());
                inspect_nitro_resource(decoded.bytes())?;
            } else if decompress_rle {
                let decoded = decompress_nintendo_rle(member, MAX_NITRO_DECOMPRESSED_OUTPUT)?;
                println!("Formato: RLE Nintendo (0x30)");
                println!("Tamanho descomprimido: {} bytes", decoded.bytes().len());
                println!("Bytes comprimidos consumidos: {}", decoded.input_consumed());
                println!("Bytes finais/padding: {}", decoded.trailing_bytes());
                inspect_nitro_resource(decoded.bytes())?;
            } else if decompress_huffman {
                let decoded = decompress_nintendo_huffman(member, MAX_NITRO_DECOMPRESSED_OUTPUT)?;
                println!("Formato Huffman: {:?}", decoded.format());
                println!("Tamanho descomprimido: {} bytes", decoded.bytes().len());
                println!("Bytes comprimidos consumidos: {}", decoded.input_consumed());
                println!("Bytes finais/padding: {}", decoded.trailing_bytes());
                inspect_nitro_resource(decoded.bytes())?;
            } else {
                println!("Decodificação automática: desativada.");
                println!(
                    "Use --decompress-lz, --decompress-rle ou --decompress-huffman somente quando o formato tiver sido identificado."
                );
            }
        }
    }

    println!();
    println!("NitroFS validado. Os arquivos permanecem no cartucho e são lidos sob demanda.");
    println!(
        "A execução do código descompilado, o renderer e a sequência completa de serviços DS ainda não estão conectados."
    );

    Ok(())
}

fn has_uncompressed_nitro_header(input: &[u8]) -> bool {
    NitroResourceFile::parse(input).is_ok()
}

fn inspect_nitro_resource(input: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    let resource = NitroResourceFile::parse(input)?;
    let signature = input.get(..4).unwrap_or(&[]);
    println!("Assinatura Nitro: {}", String::from_utf8_lossy(signature));
    println!("Tipo de recurso: {}", resource.kind());
    println!("Versão Nitro: {:#06x}", resource.version());
    println!("Tamanho declarado: {} bytes", resource.file_size());
    println!("Seções Nitro: {}", resource.sections().len());
    for (section_index, section) in resource.sections().iter().enumerate() {
        let section_signature = section.signature();
        println!(
            "  seção {section_index:02}: {} — {} bytes (payload: {})",
            String::from_utf8_lossy(&section_signature),
            section.size(),
            section.payload().len()
        );
    }
    println!(
        "Bytes não associados a seções: {}",
        resource.unclaimed_file_bytes()
    );
    println!(
        "Padding após o tamanho declarado: {}",
        resource.input_padding_bytes()
    );

    if resource.kind() == NitroResourceKind::CharacterGraphic {
        let ncgr = NcgrFile::parse(input)?;
        println!("Metadados NCGR:");
        match ncgr.dimensions() {
            Some(dimensions) => println!(
                "  dimensões: {} x {} pixels ({} x {} tiles)",
                dimensions.pixel_width(),
                dimensions.pixel_height(),
                dimensions.width,
                dimensions.height
            ),
            None => println!("  dimensões: não fixadas (buffer 1D)"),
        }
        println!("  formato de pixel: {:?}", ncgr.pixel_format());
        println!(
            "  mapeamento bruto: {:#06x} / {:#06x}",
            ncgr.mapping_type_0(),
            ncgr.mapping_type_1()
        );
        println!("  flags: {:#010x}", ncgr.flags());
        println!("  line buffer: {}", ncgr.is_line_buffer());
        println!(
            "  dados de pixel: {} bytes (offset CHAR {:#x})",
            ncgr.pixel_data().len(),
            ncgr.data_offset()
        );
        println!(
            "  tamanho esperado dos pixels: {:?} bytes",
            ncgr.expected_pixel_data_size()
        );
        if ncgr.pixel_format().bits_per_pixel().is_some() {
            println!(
                "  índices de paleta expandidos: {}",
                ncgr.decode_pixel_indices()?.len()
            );
        } else {
            println!("  expansão de índices: formato ainda não suportado");
        }
        if let Some(cpos) = ncgr.character_position_section() {
            println!("  seção CPOS/SOPC: {} bytes", cpos.size());
        }
    } else if resource.kind() == NitroResourceKind::Palette {
        let nclr = NclrFile::parse(input)?;
        println!("Metadados NCLR:");
        println!("  layout: {:?}", nclr.layout());
        println!(
            "  paletas armazenadas: {} / {}",
            nclr.palette_count(),
            nclr.maximum_palette_count()
        );
        println!("  cores por paleta: {}", nclr.colors_per_palette());
        println!(
            "  lengthDataColor: {} ({:?})",
            nclr.declared_color_data_length(),
            nclr.length_field_meaning()
        );
        println!("  bytes físicos de cor: {}", nclr.palette_data().len());
        if let Some(marker) = nclr.palette_count_map_marker() {
            println!("  marcador PMCP: {marker:#06x}");
        }
        for storage_index in 0..usize::from(nclr.palette_count()) {
            println!(
                "  paleta armazenada {storage_index:02} -> slot {}",
                nclr.palette_slot(storage_index).unwrap_or(u16::MAX)
            );
        }
        if let Some(palette) = nclr.palette(0) {
            let samples = palette.color_count().min(4);
            for color_index in 0..samples {
                if let Some(color) = palette.color(color_index) {
                    let rgb = color.to_rgb8();
                    println!(
                        "  cor {color_index:03}: RGB({}, {}, {})",
                        rgb[0], rgb[1], rgb[2]
                    );
                }
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::path::PathBuf;

    use super::{DiagnosticAction, parse_action};

    #[test]
    fn defaults_to_summary_mode() {
        assert_eq!(
            parse_action(Vec::<OsString>::new().into_iter()).expect("ação padrão"),
            DiagnosticAction::Summary
        );
    }

    #[test]
    fn accepts_sound_system_host_diagnostic_mode() {
        let arguments = [OsString::from("--run-sound-system-init")];
        assert_eq!(
            parse_action(arguments.into_iter()).expect("diagnóstico SoundSystem"),
            DiagnosticAction::RunSoundSystemInit
        );

        let extra = [
            OsString::from("--run-sound-system-init"),
            OsString::from("unexpected"),
        ];
        assert!(parse_action(extra.into_iter()).is_err());
    }

    #[test]
    fn accepts_sdat_sequence_pcm_render_mode() {
        let arguments = [
            OsString::from("--render-sdat-sequence"),
            OsString::from("SEQ_TITLE01"),
            OsString::from("2000"),
        ];
        assert_eq!(
            parse_action(arguments.into_iter()).expect("render SDAT"),
            DiagnosticAction::RenderSdatSequence {
                sequence_name: "SEQ_TITLE01".to_owned(),
                duration_ms: 2_000,
            }
        );
    }

    #[test]
    fn rejects_invalid_sdat_sequence_pcm_render_arguments() {
        let missing = [
            OsString::from("--render-sdat-sequence"),
            OsString::from("SEQ_TITLE01"),
        ];
        assert!(parse_action(missing.into_iter()).is_err());

        let too_long = [
            OsString::from("--render-sdat-sequence"),
            OsString::from("SEQ_TITLE01"),
            OsString::from("10001"),
        ];
        assert!(parse_action(too_long.into_iter()).is_err());
    }

    #[test]
    fn accepts_explicit_data_extraction_mode() {
        let arguments = [
            OsString::from("--extract-data"),
            OsString::from("private-cache"),
        ];
        assert_eq!(
            parse_action(arguments.into_iter()).expect("extrair dados"),
            DiagnosticAction::ExtractData(PathBuf::from("private-cache"))
        );
    }

    #[test]
    fn rejects_data_extraction_without_a_cache_root_or_with_extra_arguments() {
        let missing = [OsString::from("--extract-data")];
        assert!(parse_action(missing.into_iter()).is_err());

        let extra = [
            OsString::from("--extract-data"),
            OsString::from("private-cache"),
            OsString::from("unexpected"),
        ];
        assert!(parse_action(extra.into_iter()).is_err());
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
        let arguments = [OsString::from("--inspect-narc"), OsString::from("/a/0/0/0")];
        assert_eq!(
            parse_action(arguments.into_iter()).expect("inspecionar NARC"),
            DiagnosticAction::InspectNarc("/a/0/0/0".to_owned())
        );
    }

    #[test]
    fn accepts_raw_narc_member_inspection() {
        let arguments = [
            OsString::from("--inspect-narc-member"),
            OsString::from("/a/data.narc"),
            OsString::from("12"),
        ];
        assert_eq!(
            parse_action(arguments.into_iter()).expect("inspecionar membro"),
            DiagnosticAction::InspectNarcMember {
                archive_path: "/a/data.narc".to_owned(),
                member_index: 12,
                decompress_lz: false,
                decompress_rle: false,
                decompress_huffman: false,
            }
        );
    }

    #[test]
    fn accepts_explicit_lz_member_inspection() {
        let arguments = [
            OsString::from("--inspect-narc-member"),
            OsString::from("/a/data.narc"),
            OsString::from("0"),
            OsString::from("--decompress-lz"),
        ];
        assert_eq!(
            parse_action(arguments.into_iter()).expect("descomprimir membro"),
            DiagnosticAction::InspectNarcMember {
                archive_path: "/a/data.narc".to_owned(),
                member_index: 0,
                decompress_lz: true,
                decompress_rle: false,
                decompress_huffman: false,
            }
        );
    }

    #[test]
    fn accepts_explicit_rle_member_inspection() {
        let arguments = [
            OsString::from("--inspect-narc-member"),
            OsString::from("/a/data.narc"),
            OsString::from("0"),
            OsString::from("--decompress-rle"),
        ];
        assert_eq!(
            parse_action(arguments.into_iter()).expect("descomprimir membro RLE"),
            DiagnosticAction::InspectNarcMember {
                archive_path: "/a/data.narc".to_owned(),
                member_index: 0,
                decompress_lz: false,
                decompress_rle: true,
                decompress_huffman: false,
            }
        );
    }

    #[test]
    fn accepts_local_save_initialization_with_timezone_offset() {
        let arguments = [
            OsString::from("--run-save-init"),
            OsString::from("/tmp/platinum.sav"),
            OsString::from("-180"),
        ];
        assert_eq!(
            parse_action(arguments.into_iter()).expect("diagnóstico de SaveData"),
            DiagnosticAction::RunSaveInit {
                save_path: PathBuf::from("/tmp/platinum.sav"),
                local_utc_offset_minutes: -180,
            }
        );
    }

    #[test]
    fn rejects_out_of_range_save_initialization_timezone() {
        let arguments = [
            OsString::from("--run-save-init"),
            OsString::from("/tmp/platinum.sav"),
            OsString::from("900"),
        ];
        assert!(parse_action(arguments.into_iter()).is_err());
    }

    #[test]
    fn accepts_explicit_huffman_member_inspection() {
        let arguments = [
            OsString::from("--inspect-narc-member"),
            OsString::from("/a/data.narc"),
            OsString::from("0"),
            OsString::from("--decompress-huffman"),
        ];
        assert_eq!(
            parse_action(arguments.into_iter()).expect("descomprimir membro Huffman"),
            DiagnosticAction::InspectNarcMember {
                archive_path: "/a/data.narc".to_owned(),
                member_index: 0,
                decompress_lz: false,
                decompress_rle: false,
                decompress_huffman: true,
            }
        );
    }

    #[test]
    fn recognizes_uncompressed_nitro_headers_without_lz_inference() {
        let mut resource = [0_u8; 16];
        resource[..4].copy_from_slice(b"RLCN");
        resource[4..6].copy_from_slice(&[0xFF, 0xFE]);
        resource[6..8].copy_from_slice(&0x0100_u16.to_le_bytes());
        resource[8..12].copy_from_slice(&16_u32.to_le_bytes());
        resource[12..14].copy_from_slice(&16_u16.to_le_bytes());
        resource[14..16].copy_from_slice(&0_u16.to_le_bytes());
        assert!(super::has_uncompressed_nitro_header(&resource));

        resource[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(!super::has_uncompressed_nitro_header(&resource));
        assert!(!super::has_uncompressed_nitro_header(&resource[..8]));
    }

    #[test]
    fn rejects_invalid_narc_member_index() {
        let arguments = [
            OsString::from("--inspect-narc-member"),
            OsString::from("/a/data.narc"),
            OsString::from("not-a-number"),
        ];
        assert!(parse_action(arguments.into_iter()).is_err());
    }

    #[test]
    fn rejects_unknown_diagnostic_mode() {
        let arguments = [OsString::from("--unknown")];
        assert!(parse_action(arguments.into_iter()).is_err());
    }
}

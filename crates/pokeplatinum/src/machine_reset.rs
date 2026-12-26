//! Estado de "power-on" das globais graváveis das unidades C de Platinum.
//!
//! No Nintendo DS, um reset recarrega a Main RAM e o crt0 zera o BSS antes de
//! `NitroMain`. No Arkeon as unidades originais são compiladas para o host, e
//! suas globais vivem na memória do processo; um reset de máquina precisa,
//! portanto, devolver cada uma explicitamente ao estado inicial.
//!
//! Referência Eidos consultada: `Project-Holon/eidos` main
//! `279f67100a5cc5f2bccd255cd6f02e6a8a8ac4ce` (08/12/2026), `docs/boot.md`
//! ("Restarting a running game"): `bw_port_reset` devolve a máquina ao estado
//! de power-on e só pode ocorrer depois de parar as threads do jogo.
//!
//! [`WRITABLE_UNIT_GLOBALS`] classifica toda global gravável definida pelas
//! unidades C ligadas nesta crate; o teste-guarda falha quando uma unidade nova
//! introduz uma global sem classificação, para que o reset não fique incompleto
//! em silêncio.

use core::ffi::c_void;

/// Como uma global C gravável volta ao estado de power-on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnitGlobalReset {
    /// Zerada por [`reset_unit_globals_for_machine_reset`] (equivale ao BSS).
    ClearedByMachineReset,
    /// Restaurada ao initializer original por uma rotina explícita de reset.
    RestoredToInitializerByMachineReset,
    /// Dado inicializado que o código original nunca escreve (tabela constante
    /// declarada sem `const` no upstream); o valor de power-on é o atual.
    NeverWrittenInitializedData,
    /// O próprio código original reinicializa a variável antes de cada uso;
    /// nenhuma rotina lê um valor anterior à sua escrita.
    ReinitializedByOriginalCodeBeforeUse,
    /// Dados estáticos locais: o código original atualiza campos de ponteiro
    /// antes de usá-los, enquanto os demais campos conservam o initializer.
    PartiallyReinitializedByOriginalCodeBeforeUse,
    /// Infraestrutura host instalada uma vez por processo e preservada em resets guest.
    HostProcessStatePreservedAcrossMachineReset,
}

/// Globais graváveis definidas pelas unidades C desta crate, por símbolo.
pub const WRITABLE_UNIT_GLOBALS: &[(&str, UnitGlobalReset)] = &[
    // NNS G2D renderer context and matrix stack. These host globals are
    // explicitly cleared before the next machine session.
    ("sCurrentRenderer", UnitGlobalReset::ClearedByMachineReset),
    (
        "sRendererMatrixStack",
        UnitGlobalReset::ClearedByMachineReset,
    ),
    (
        "sRendererMatrixDepth",
        UnitGlobalReset::ClearedByMachineReset,
    ),
    ("sGxObjDataCallback", UnitGlobalReset::ClearedByMachineReset),
    (
        "sGxObjPaletteCallback",
        UnitGlobalReset::ClearedByMachineReset,
    ),
    ("sGxOamCallback", UnitGlobalReset::ClearedByMachineReset),
    (
        "sRendererDrawProbeOamCount",
        UnitGlobalReset::ClearedByMachineReset,
    ),
    (
        "sRendererDrawProbeLastOam",
        UnitGlobalReset::ClearedByMachineReset,
    ),
    // C host-native Nitro thread info and its static launcher/idle records.
    ("OSi_ThreadInfo", UnitGlobalReset::ClearedByMachineReset),
    (
        "arkeon_launcher_thread",
        UnitGlobalReset::ClearedByMachineReset,
    ),
    ("arkeon_idle_thread", UnitGlobalReset::ClearedByMachineReset),
    // system.c original.
    ("gSystem", UnitGlobalReset::ClearedByMachineReset),
    // camera.c original: gBufferMode começa em GX_BUFFERMODE_W e é alterado
    // conforme o tipo de projeção ativo.
    (
        "gBufferMode",
        UnitGlobalReset::RestoredToInitializerByMachineReset,
    ),
    // camera.c original: ponteiro para a câmera ativa, inicialmente NULL.
    ("sActiveCamera", UnitGlobalReset::ClearedByMachineReset),
    // easy3d.c original: the active G3D pipeline handle is BSS on the DS.
    ("sPipelineBuffers", UnitGlobalReset::ClearedByMachineReset),
    // vram_transfer.c original: ponteiro do gerenciador, inicialmente NULL (BSS).
    (
        "sTransferTaskManager",
        UnitGlobalReset::ClearedByMachineReset,
    ),
    // Fila do gerenciador NNS Gfd de transferência de VRAM (BSS no DS) e seu
    // contador diagnóstico de registros recusados.
    (
        "sGfdVramTransferTasks",
        UnitGlobalReset::ClearedByMachineReset,
    ),
    (
        "sGfdVramTransferCapacity",
        UnitGlobalReset::ClearedByMachineReset,
    ),
    (
        "sGfdVramTransferCount",
        UnitGlobalReset::ClearedByMachineReset,
    ),
    (
        "sGfdVramTransferRejected",
        UnitGlobalReset::ClearedByMachineReset,
    ),
    // char_transfer.c / pltt_transfer.c originais: ponteiros dos
    // gerenciadores, inicialmente NULL (BSS).
    ("sTaskManager", UnitGlobalReset::ClearedByMachineReset),
    // Views host de NCGR/NCLR; são liberadas com Heap_Free e no reset de máquina.
    ("sResourceViews", UnitGlobalReset::ClearedByMachineReset),
    // graphics.c function-pointer tables are declared static const. ELF places
    // relocated pointer tables in .data.rel.ro, which nm reports as D, but
    // runtime code never mutates them and they become read-only after relocation.
    (
        "sDisplayObjectLoadFunc",
        UnitGlobalReset::NeverWrittenInitializedData,
    ),
    (
        "sImageLayoutLoadFuncs",
        UnitGlobalReset::NeverWrittenInitializedData,
    ),
    (
        "sImageLayoutLoadFuncs2",
        UnitGlobalReset::NeverWrittenInitializedData,
    ),
    (
        "sPaletteLoadFuncs",
        UnitGlobalReset::NeverWrittenInitializedData,
    ),
    // NNS g2d host (nns_g2d_host.c): contador de recusas, sombras de OAM e o
    // gerenciador de estados de transferência de células, todos BSS no DS.
    ("sOamManager", UnitGlobalReset::ClearedByMachineReset),
    ("sRejected", UnitGlobalReset::ClearedByMachineReset),
    ("sOamShadow", UnitGlobalReset::ClearedByMachineReset),
    ("sCellStates", UnitGlobalReset::ClearedByMachineReset),
    ("sCellStateCount", UnitGlobalReset::ClearedByMachineReset),
    ("sCellRegister", UnitGlobalReset::ClearedByMachineReset),
    // Stack-local probe callback expectations; assigned before use and cleared
    // before the transfer probe returns.
    (
        "sCellTransferProbeNCGR",
        UnitGlobalReset::ReinitializedByOriginalCodeBeforeUse,
    ),
    (
        "sCellTransferProbeNCBR",
        UnitGlobalReset::ReinitializedByOriginalCodeBeforeUse,
    ),
    (
        "sCellTransferProbeCallCount",
        UnitGlobalReset::ReinitializedByOriginalCodeBeforeUse,
    ),
    (
        "sCellTransferProbeSeenMask",
        UnitGlobalReset::ReinitializedByOriginalCodeBeforeUse,
    ),
    (
        "sCellTransferProbeReject3DOnce",
        UnitGlobalReset::ReinitializedByOriginalCodeBeforeUse,
    ),
    // NNS G3D global camera/projection matrices restored to identity on reset.
    (
        "sNnsGlobalState",
        UnitGlobalReset::RestoredToInitializerByMachineReset,
    ),
    // O contador de falhas NNS é diagnóstico e volta a zero junto do estado G3D.
    (
        "sNnsG3dGeometryCommandFailures",
        UnitGlobalReset::ClearedByMachineReset,
    ),
    // Callback stateless do host: precisa continuar instalado entre resets guest.
    (
        "sNnsG3dGeometryCommandSink",
        UnitGlobalReset::HostProcessStatePreservedAcrossMachineReset,
    ),
    // Sidecars Eidos dos recursos NSBMD são descartados no reset de máquina.
    (
        "sArkeonNnsG3dResources",
        UnitGlobalReset::ClearedByMachineReset,
    ),
    (
        "sArkeonNnsG3dModelFailures",
        UnitGlobalReset::ClearedByMachineReset,
    ),
    (
        "sArkeonNnsG3dTextureFailures",
        UnitGlobalReset::ClearedByMachineReset,
    ),
    // Registry BCA0/NSBTX e sidecars dos NNSG3dAnmObj; ModelReset chama
    // AnimationsReset para liberar os handles e apagar os três registries.
    (
        "sAnimationResources",
        UnitGlobalReset::ClearedByMachineReset,
    ),
    ("sAnimationSidecars", UnitGlobalReset::ClearedByMachineReset),
    ("sAnimationFailures", UnitGlobalReset::ClearedByMachineReset),
    // Callbacks NNS VRAM são bridges stateless para o binding TLS do engine;
    // permanecem instalados no processo, mas não retêm sessão guest.
    (
        "sTextureRangeCallback",
        UnitGlobalReset::HostProcessStatePreservedAcrossMachineReset,
    ),
    (
        "sTextureWriteCallback",
        UnitGlobalReset::HostProcessStatePreservedAcrossMachineReset,
    ),
    (
        "sPaletteRangeCallback",
        UnitGlobalReset::HostProcessStatePreservedAcrossMachineReset,
    ),
    (
        "sPaletteWriteCallback",
        UnitGlobalReset::HostProcessStatePreservedAcrossMachineReset,
    ),
    (
        "sGfdAllocTextureCallback",
        UnitGlobalReset::HostProcessStatePreservedAcrossMachineReset,
    ),
    (
        "sGfdFreeTextureCallback",
        UnitGlobalReset::HostProcessStatePreservedAcrossMachineReset,
    ),
    (
        "sGfdAllocPaletteCallback",
        UnitGlobalReset::HostProcessStatePreservedAcrossMachineReset,
    ),
    (
        "sGfdFreePaletteCallback",
        UnitGlobalReset::HostProcessStatePreservedAcrossMachineReset,
    ),
    (
        "sGfdConfigureVramLimitsCallback",
        UnitGlobalReset::HostProcessStatePreservedAcrossMachineReset,
    ),
    // Buffers usados somente pelos probes de SendDL; ambos são BSS de teste.
    ("sNnsG3dCaptured", UnitGlobalReset::ClearedByMachineReset),
    (
        "sNnsG3dCaptureCount",
        UnitGlobalReset::ClearedByMachineReset,
    ),
    ("sCache", UnitGlobalReset::ClearedByMachineReset),
    // Callback counters used only by the synthetic NNS G2D controller probe;
    // the probe explicitly resets both values before observing them.
    (
        "sAnimCtrlProbeCallbackCount",
        UnitGlobalReset::ReinitializedByOriginalCodeBeforeUse,
    ),
    (
        "sAnimCtrlProbeCallbackFrame",
        UnitGlobalReset::ReinitializedByOriginalCodeBeforeUse,
    ),
    // Subconjunto original de rtc.c.
    ("sRTCState", UnitGlobalReset::ClearedByMachineReset),
    // brightness_controller.c original: transições das telas superior e inferior.
    ("controllerMain", UnitGlobalReset::ClearedByMachineReset),
    ("controllerSub", UnitGlobalReset::ClearedByMachineReset),
    // screen_fade.c: manager do arquivo isolado; o reset helper já existe,
    // mas só será chamado ao ativar o módulo após a integração dos providers GX.
    ("sScreenFadeManager", UnitGlobalReset::ClearedByMachineReset),
    // screen_fade_funcs.c: 12 objetos locais v1 persistentes. Cada algoritmo
    // reatribui o ponteiro de tabela antes da rotina consumidora; os outros
    // campos conservam os initializers da revisão original.
    (
        "v1.1",
        UnitGlobalReset::PartiallyReinitializedByOriginalCodeBeforeUse,
    ),
    (
        "v1.11",
        UnitGlobalReset::PartiallyReinitializedByOriginalCodeBeforeUse,
    ),
    (
        "v1.3",
        UnitGlobalReset::PartiallyReinitializedByOriginalCodeBeforeUse,
    ),
    (
        "v1.35",
        UnitGlobalReset::PartiallyReinitializedByOriginalCodeBeforeUse,
    ),
    (
        "v1.37",
        UnitGlobalReset::PartiallyReinitializedByOriginalCodeBeforeUse,
    ),
    (
        "v1.39",
        UnitGlobalReset::PartiallyReinitializedByOriginalCodeBeforeUse,
    ),
    (
        "v1.41",
        UnitGlobalReset::PartiallyReinitializedByOriginalCodeBeforeUse,
    ),
    (
        "v1.45",
        UnitGlobalReset::PartiallyReinitializedByOriginalCodeBeforeUse,
    ),
    (
        "v1.47",
        UnitGlobalReset::PartiallyReinitializedByOriginalCodeBeforeUse,
    ),
    (
        "v1.49",
        UnitGlobalReset::PartiallyReinitializedByOriginalCodeBeforeUse,
    ),
    (
        "v1.51",
        UnitGlobalReset::PartiallyReinitializedByOriginalCodeBeforeUse,
    ),
    (
        "v1.9",
        UnitGlobalReset::PartiallyReinitializedByOriginalCodeBeforeUse,
    ),
    // Tabela const de callbacks dos algoritmos originais de fade.
    (
        "sScreenFadeFuncs",
        UnitGlobalReset::NeverWrittenInitializedData,
    ),
    // play_time_manager.c original.
    ("sStarted", UnitGlobalReset::ClearedByMachineReset),
    ("sDummy", UnitGlobalReset::ClearedByMachineReset),
    ("sLastTimestamp", UnitGlobalReset::ClearedByMachineReset),
    ("sCurrentTimestamp", UnitGlobalReset::ClearedByMachineReset),
    ("sPlayTime", UnitGlobalReset::ClearedByMachineReset),
    // Estado original de cena/swap de unk_0202419C.c.
    (
        "sPlatinumSceneSwapState",
        UnitGlobalReset::ClearedByMachineReset,
    ),
    // Ponteiro C thread-local do SaveData host. Cada escopo o restaura; o
    // reset explícito limpa o contexto da thread chamadora depois de parar workers.
    ("sSaveDataPtr", UnitGlobalReset::ClearedByMachineReset),
    // Callback C thread-local de PCBoxes_Init; o reset limpa o vínculo residual
    // depois de todas as guards/rotinas da sessão terem sido encerradas.
    (
        "sArkeonPCBoxesInitCallback",
        UnitGlobalReset::ClearedByMachineReset,
    ),
    // Identidade pseudo Nitro-DWC local, vinculada somente à thread de save.
    (
        "sArkeonDwcHostIdentity",
        UnitGlobalReset::ClearedByMachineReset,
    ),
    // Ponteiro global da unidade original de RecordMixedRNG_Init.
    ("sRNGCollection", UnitGlobalReset::ClearedByMachineReset),
    // Fluxo LCRNG original de math_util.c.
    ("sLCRNGState", UnitGlobalReset::ClearedByMachineReset),
    // Estado MT19937 original de math_util.c.
    ("sMTRNGState", UnitGlobalReset::ClearedByMachineReset),
    ("sMTRNGIndex", UnitGlobalReset::ClearedByMachineReset),
    ("sMTRNGXor", UnitGlobalReset::NeverWrittenInitializedData),
    // main.c: NitroMain chama InitApplication antes de RunApplication; os três
    // campos de ApplicationArgs são escritos no fluxo que enfileira a aplicação.
    (
        "sApplication",
        UnitGlobalReset::ReinitializedByOriginalCodeBeforeUse,
    ),
    // main.c: o resultado é escrito pelo responder PM antes de HandleConsoleFold.
    (
        "sSavedBacklightState",
        UnitGlobalReset::ReinitializedByOriginalCodeBeforeUse,
    ),
    // main.c wrapper zera a flag como o crt0 faria, antes da entrada upstream.
    (
        "gIgnoreCartridgeForWake",
        UnitGlobalReset::ReinitializedByOriginalCodeBeforeUse,
    ),
    // SaveData_CardSave_Init limpa a flag antes de iniciar cada gravação.
    (
        "sSaveComplete",
        UnitGlobalReset::ReinitializedByOriginalCodeBeforeUse,
    ),
    // Tabela de entradas da SaveTable: somente leitura na prática.
    ("gSaveTable", UnitGlobalReset::NeverWrittenInitializedData),
    // Metadados de saves extras gerados a partir da gExtraSaveTable upstream;
    // contém sizeFunc, mas o código só consulta suas entradas durante load.
    (
        "gExtraSaveTable",
        UnitGlobalReset::NeverWrittenInitializedData,
    ),
    // Harness host SaveData_Clear: a flag de falha é zerada antes de cada execução.
    (
        "sArkeonSaveDataClearFailed",
        UnitGlobalReset::ReinitializedByOriginalCodeBeforeUse,
    ),
    // Tabela estática const do harness SaveData_Clear, apenas consultada por SaveTable_Clear.
    (
        "sArkeonSaveDataClearTable",
        UnitGlobalReset::NeverWrittenInitializedData,
    ),
    // Estado do probe que executa o corpo original SaveData_Init; ambos são BSS.
    (
        "sArkeonSaveDataInitProbeLoadResult",
        UnitGlobalReset::ClearedByMachineReset,
    ),
    (
        "sArkeonSaveDataInitProbePointer",
        UnitGlobalReset::ClearedByMachineReset,
    ),
    // Outcomes dos wrappers C de SaveDataState_Load e SaveDataExtra_LoadCheck.
    (
        "sArkeonSaveDataInitProbeStateLoadResult",
        UnitGlobalReset::ReinitializedByOriginalCodeBeforeUse,
    ),
    (
        "sArkeonSaveDataInitProbeExtraLoadCheckCalled",
        UnitGlobalReset::ReinitializedByOriginalCodeBeforeUse,
    ),
    (
        "sArkeonSaveDataInitProbeFrontierResult",
        UnitGlobalReset::ReinitializedByOriginalCodeBeforeUse,
    ),
    (
        "sArkeonSaveDataInitProbeVideoResult",
        UnitGlobalReset::ReinitializedByOriginalCodeBeforeUse,
    ),
    // narc.c: tabela NarcID -> caminho ROM. Array de ponteiros (seção de
    // dados relocada), apenas indexado para leitura pelo código original.
    ("sNarcPaths", UnitGlobalReset::NeverWrittenInitializedData),
    // font.c (subconjunto original): FontWork e o ponteiro para ela.
    ("work", UnitGlobalReset::ClearedByMachineReset),
    ("sFontWork", UnitGlobalReset::ClearedByMachineReset),
    // text.c (rotinas de glifo): atributos, tabela de meia-linha e cores.
    ("sFontAttributesPtr", UnitGlobalReset::ClearedByMachineReset),
    (
        "sFontHalfRowLookupTable",
        UnitGlobalReset::ClearedByMachineReset,
    ),
    ("sBgColor", UnitGlobalReset::ClearedByMachineReset),
    ("sFgColor", UnitGlobalReset::ClearedByMachineReset),
    ("sShadowColor", UnitGlobalReset::ClearedByMachineReset),
    // font_manager.c: tabelas const de ponteiros de função (dados relocados).
    (
        "sLoadGlyphFuncs",
        UnitGlobalReset::NeverWrittenInitializedData,
    ),
    (
        "sFreeGlyphFuncs",
        UnitGlobalReset::NeverWrittenInitializedData,
    ),
    // game_start.c: templates `const` de ApplicationManager com ponteiros de
    // função (dados relocados); o código original só os lê para enfileirar
    // a próxima aplicação.
    (
        "gGameStartRowanIntroAppTemplate",
        UnitGlobalReset::NeverWrittenInitializedData,
    ),
    (
        "gGameStartNewSaveAppTemplate",
        UnitGlobalReset::NeverWrittenInitializedData,
    ),
    (
        "gGameStartLoadSaveAppTemplate",
        UnitGlobalReset::NeverWrittenInitializedData,
    ),
    // game_overlay.c: tabelas de overlays carregados por região (BSS no DS).
    ("Unk_021BF370", UnitGlobalReset::ClearedByMachineReset),
    // nitro_fs_overlay.c: tabela y9 instalada, residência, DMA padrão e
    // diagnóstico; `Arkeon_NitroOverlay_Reset` restaura todos (sDefaultDma
    // volta a FS_DMA_NOT_USE, o valor da imagem).
    ("sOverlayTable", UnitGlobalReset::ClearedByMachineReset),
    ("sOverlayCount", UnitGlobalReset::ClearedByMachineReset),
    ("sOverlayResident", UnitGlobalReset::ClearedByMachineReset),
    ("sDefaultDma", UnitGlobalReset::ClearedByMachineReset),
    ("sLastError", UnitGlobalReset::ClearedByMachineReset),
    ("sLastDiagnosis", UnitGlobalReset::ClearedByMachineReset),
    // native_overlay_modules.c: tabela const de módulos com ponteiros
    // (dados relocados), somente lida.
    (
        "gArkeonNativeOverlayModules",
        UnitGlobalReset::NeverWrittenInitializedData,
    ),
    // gx_layers.c: estado das máscaras de planos visíveis dos dois engines.
    ("sEngineALayers", UnitGlobalReset::ClearedByMachineReset),
    ("sEngineBLayers", UnitGlobalReset::ClearedByMachineReset),
    // bg_window.c: tabelas `static const WindowFunc[]` que selecionam
    // implementações por tipo de BG. O host as coloca em .data pelas
    // relocations dos ponteiros, mas o código original só as indexa/le.
    (
        "sCopyWindowToVramFuncs",
        UnitGlobalReset::NeverWrittenInitializedData,
    ),
    (
        "sScheduleCopyWindowToVramFuncs",
        UnitGlobalReset::NeverWrittenInitializedData,
    ),
    (
        "sClearAndCopyWindowToVramFuncs",
        UnitGlobalReset::NeverWrittenInitializedData,
    ),
    (
        "sClearAndScheduleCopyWindowToVramFuncs",
        UnitGlobalReset::NeverWrittenInitializedData,
    ),
    (
        "sPutWindowToTilemapFuncs",
        UnitGlobalReset::NeverWrittenInitializedData,
    ),
    (
        "sClearWindowTilemapFuncs",
        UnitGlobalReset::NeverWrittenInitializedData,
    ),
    // Quatro unidades do overlay game_opening (ID 77) compiladas para host.
    // Os valores são arrays de dados de animação; os corpos originais só os leem.
    (
        "Unk_ov77_021D79B8",
        UnitGlobalReset::NeverWrittenInitializedData,
    ),
    ("dummy", UnitGlobalReset::NeverWrittenInitializedData),
    (
        "Unk_ov77_021D79AC",
        UnitGlobalReset::NeverWrittenInitializedData,
    ),
    (
        "Unk_ov77_021D79A0",
        UnitGlobalReset::NeverWrittenInitializedData,
    ),
    (
        "Unk_ov77_021D79A4",
        UnitGlobalReset::NeverWrittenInitializedData,
    ),
    // game_opening: tabela const de callbacks de partículas; relocations a
    // colocam em .data no host, mas o código original só consulta os ponteiros.
    (
        "Unk_ov77_021D7940",
        UnitGlobalReset::NeverWrittenInitializedData,
    ),
    // application templates const da tela de título e da cutscene; também
    // contêm ponteiros relocados e nunca são escritos pelo jogo.
    (
        "gOpeningCutsceneAppTemplate",
        UnitGlobalReset::NeverWrittenInitializedData,
    ),
    (
        "gTitleScreenAppTemplate",
        UnitGlobalReset::NeverWrittenInitializedData,
    ),
];

#[allow(unsafe_code)]
unsafe extern "C" {
    fn Arkeon_Pokeplatinum_ResetSystemUnitGlobals();
    fn Arkeon_Pokeplatinum_ResetOsThreadHostState();
    fn Arkeon_Pokeplatinum_ResetCameraUnitGlobals();
    fn Arkeon_Pokeplatinum_ResetVramTransferUnitGlobals();
    fn Arkeon_Pokeplatinum_ResetCharTransferUnitGlobals();
    fn Arkeon_Pokeplatinum_ResetPlttTransferUnitGlobals();
    fn Arkeon_Pokeplatinum_ResetCellTransferUnitGlobals();
    fn Arkeon_Pokeplatinum_ResetRenderOamUnitGlobals();
    fn Arkeon_Pokeplatinum_ResetRtcUnitGlobals();
    fn Arkeon_Pokeplatinum_ResetBrightnessUnitGlobals();
    fn Arkeon_Pokeplatinum_ResetPlayTimeUnitGlobals();
    fn Arkeon_Pokeplatinum_ResetSceneStateUnitGlobals();
    fn Arkeon_Pokeplatinum_ResetRngUnitGlobals();
    fn Arkeon_Pokeplatinum_ResetFontUnitGlobals();
    fn Arkeon_Pokeplatinum_ResetGameOverlayUnitGlobals();
    fn Arkeon_NNS_G3dResetProbeCaptureState();
    fn Arkeon_NNS_G3dModelReset();
    fn Arkeon_NNS_G2dResourceReset();
    fn Arkeon_NNS_G2dResetRendererState();
    fn Arkeon_SaveData_Init_EmptySaveProbe_ResetGlobals();
    fn Arkeon_NitroOverlay_Reset();
    // Declarado como `RecordMixedRNG *` pela unidade original; a representação
    // de ponteiro de dados é idêntica no ABI C das plataformas suportadas.
    #[allow(non_upper_case_globals)]
    static mut sRNGCollection: *mut c_void;
}

/// Devolve ao power-on todas as globais `ClearedByMachineReset`.
///
/// # Safety
///
/// Nenhuma thread do jogo, callback de IRQ/VBlank, task manager ou worker pode
/// estar executando código C de Platinum, nem guardar ponteiros para essas
/// globais. O chamador também deve ter desvinculado os task managers e heaps
/// que `gSystem` referencia antes de liberar suas memórias de suporte.
#[allow(unsafe_code)]
pub unsafe fn reset_unit_globals_for_machine_reset() {
    // SAFETY: o contrato acima garante acesso exclusivo às globais C.
    unsafe {
        Arkeon_Pokeplatinum_ResetSystemUnitGlobals();
        Arkeon_Pokeplatinum_ResetCameraUnitGlobals();
        Arkeon_Pokeplatinum_ResetVramTransferUnitGlobals();
        Arkeon_Pokeplatinum_ResetCharTransferUnitGlobals();
        Arkeon_Pokeplatinum_ResetPlttTransferUnitGlobals();
        Arkeon_Pokeplatinum_ResetCellTransferUnitGlobals();
        Arkeon_Pokeplatinum_ResetRenderOamUnitGlobals();
        Arkeon_Pokeplatinum_ResetRtcUnitGlobals();
        Arkeon_Pokeplatinum_ResetBrightnessUnitGlobals();
        Arkeon_Pokeplatinum_ResetPlayTimeUnitGlobals();
        Arkeon_Pokeplatinum_ResetSceneStateUnitGlobals();
        Arkeon_Pokeplatinum_ResetRngUnitGlobals();
        Arkeon_Pokeplatinum_ResetFontUnitGlobals();
        Arkeon_Pokeplatinum_ResetGameOverlayUnitGlobals();
        Arkeon_Pokeplatinum_ResetOsThreadHostState();
        Arkeon_NNS_G3dResetProbeCaptureState();
        Arkeon_NNS_G3dModelReset();
        Arkeon_NNS_G2dResourceReset();
        Arkeon_NNS_G2dResetRendererState();
        Arkeon_SaveData_Init_EmptySaveProbe_ResetGlobals();
        Arkeon_NitroOverlay_Reset();
        crate::savedata_session::reset_current_thread();
        crate::pc_boxes_session::reset_current_thread();
        crate::dwc_user_data::reset_current_thread();
        core::ptr::addr_of_mut!(sRNGCollection).write(core::ptr::null_mut());
    }
}

#[cfg(test)]
mod tests {
    use super::WRITABLE_UNIT_GLOBALS;
    use std::collections::BTreeSet;
    use std::path::Path;
    use std::process::Command;

    /// Lista os símbolos de dados graváveis (BSS/data/common) definidos nos
    /// arquivos estáticos C gerados pelo build desta crate.
    fn writable_symbols_in(out_dir: &Path) -> Option<BTreeSet<String>> {
        let mut symbols = BTreeSet::new();
        let mut archives = 0;
        for entry in std::fs::read_dir(out_dir).ok()? {
            let path = entry.ok()?.path();
            if path.extension().is_none_or(|extension| extension != "a") {
                continue;
            }
            archives += 1;
            let output = Command::new("nm")
                .arg("--defined-only")
                .arg(&path)
                .output()
                .ok()?;
            if !output.status.success() {
                return None;
            }
            for line in String::from_utf8_lossy(&output.stdout).lines() {
                let mut fields = line.split_whitespace().rev();
                let (Some(name), Some(kind)) = (fields.next(), fields.next()) else {
                    continue;
                };
                if matches!(kind, "b" | "B" | "d" | "D" | "C" | "s" | "S" | "g" | "G") {
                    symbols.insert(name.to_owned());
                }
            }
        }
        (archives > 0).then_some(symbols)
    }

    #[test]
    fn every_writable_c_global_has_a_machine_reset_classification() {
        if !cfg!(all(target_os = "linux", target_env = "gnu")) {
            eprintln!("guarda de globais C verificado somente em Linux/ELF com nm");
            return;
        }
        let Some(symbols) = writable_symbols_in(Path::new(env!("OUT_DIR"))) else {
            eprintln!("nm indisponível; guarda de globais C não executado");
            return;
        };
        let classified: BTreeSet<&str> = WRITABLE_UNIT_GLOBALS
            .iter()
            .map(|(name, _)| *name)
            .collect();
        let unclassified: Vec<&String> = symbols
            .iter()
            .filter(|symbol| !classified.contains(symbol.as_str()))
            .collect();
        assert!(
            unclassified.is_empty(),
            "globais C graváveis sem estado de power-on: {unclassified:?}. Classifique-as em \
             machine_reset::WRITABLE_UNIT_GLOBALS e, se forem BSS, zere-as em \
             reset_unit_globals_for_machine_reset"
        );
        let stale: Vec<&&str> = classified
            .iter()
            .filter(|name| !symbols.contains(**name))
            .collect();
        assert!(
            stale.is_empty(),
            "classificação para globais que não existem mais: {stale:?}"
        );
    }

    // A execução de reset_unit_globals_for_machine_reset é testada no engine
    // (platinum_machine_reset): a unidade system.c precisa dos serviços Nitro
    // que só o engine exporta, e o link MSVC desta crate isolada não os tem.
}

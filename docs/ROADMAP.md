# Plano de desenvolvimento

O Eidos é a referência principal e contínua de comportamento e amplitude funcional; módulos genéricos cobertos pela licença MIT podem ser reutilizados somente após auditoria e registro de proveniência, conforme `docs/EIDOS_REUSE_POLICY.md`. Antes de cada incremento relevante, conferir a referência atual, mapear o equivalente real de Platinum e documentar o que foi reutilizado, adaptado ou implementado de forma própria. Não incorporar gameplay, assets ou dados de Black/White, nem código de `aletheia`. Cada etapa deve produzir uma fatia testável sem declarar que o jogo está funcional antes de comprovar isso.

## Auditoria de cobertura Eidos (17/12/2026)

- [x] Comparar a árvore atual do Eidos com os arquivos presentes em `third_party/eidos`.
- [x] Comparar as fontes realmente compiladas por `crates/eidos-native/build.rs` com as fontes apenas vendorizadas.
- [x] Mapear a sobreposição entre os serviços Eidos `sdk/` e os crates DS/Rust do Arkeon.
- [x] Separar as dependências do primeiro boot das migrações de plataforma e das metas de paridade posteriores.
- [x] Auditar a diferença entre o pin Eidos e o HEAD atual e entre o pin Platinum e o HEAD atual, sem atualizar nenhum pin automaticamente.
- [ ] Fechar os bloqueadores P0 da matriz em [docs/EIDOS_FUNCTION_COVERAGE.md](EIDOS_FUNCTION_COVERAGE.md): ABI OS/threads/IRQ, closure NitroFS restante para overlays, SaveData, `game_opening` e primeiro framebuffer real.
- [ ] Confirmar na CI a fixture independente C/Rust de NitroFS adicionada em `crates/ffi-probe`; ela chama a ABI C existente contra um cartucho sintético e cobre FS_Init, FAT/FNT, open/read/seek/close.
- [ ] Só depois ampliar o uso de SDK/ARM7, migrar os backends de plataforma e expandir os overlays de gameplay.

A matriz registra separadamente código vendorizado, compilado, integrado por bridge e executado pelo jogo. A presença de um arquivo ou a aprovação de um teste sintético não muda um item para concluído no runtime de Platinum.


## Fase 0 — Fundação

- [x] Definir identidade e estrutura do repositório.
- [x] Criar workspace Rust.
- [x] Implementar leitura inicial do cabeçalho NDS e validação CRC16.
- [x] Identificar códigos regionais `CPUE` e `CPUF`.
- [x] Criar ciclo de vida inicial do motor.
- [x] Gerar emblema vetorial por código.
- [x] Exibir o emblema na página inicial do GitHub via README.
- [x] Definir política para ROM e dados extraídos.
- [x] Adotar oficialmente a arquitetura de port nativo guiado por descompilação.

## Fase 1 — Viabilidade da integração nativa

- [x] Auditar o build de referência: Meson/Ninja, toolchain ARM, pré-cabeçalho e dependências NitroSDK/NitroSystem/NitroWiFi/NitroDWC.
- [x] Fixar a revisão de referência de `pret/pokeplatinum` e documentar sua origem.
- [x] Receber autorização direta para o uso da fonte upstream, condicionada à preservação dos créditos de pret.
- [x] Registrar a atribuição, o hash da revisão e as instruções de sincronização em `docs/UPSTREAM_ATTRIBUTION.md`.
- [ ] Auditar as condições comunicadas para cada tipo de integração e manter os avisos de autoria/licença dos arquivos integrados.
- [x] Mapear uma unidade de piloto pequena: `src/coins.c`, com dependências limitadas de lógica, mas acoplada ao pré-cabeçalho NitroSDK.
- [x] Compilar `src/coins.c` localmente para objeto ELF x86-64 com Clang 17 e shim temporário, sem copiar a fonte para Arkeon.
- [x] Auditar o pré-cabeçalho e os chamadores de `coins.c`, registrando dependências NitroSDK, `GF_ASSERT` e contrato de scripts.
- [ ] Separar sistematicamente as demais unidades de código de jogo de chamadas de SO/hardware.
- [x] Definir e testar uma primeira fronteira C/Rust sintética: `repr(C)`, tipos fixos, status inteiro e verificação de layout.
- [x] Conferir no compilador C os offsets/tamanhos das cinco tabelas `Heap_InitSystem` contra o planejador Rust, usando largura/alinhamento de ponteiros do alvo host.
- [x] Reservar o bloco físico contíguo de `Heap_InitSystem` com alinhamento nativo, inicializar ponteiros com NULL do lado C e índices/contadores em seus offsets; verificar pelo C a memória preenchida pelo Rust.
- [x] Medir o layout de `PlayerSave` diretamente dos headers upstream com `sizeof`, `_Alignof` e `offsetof`, comparando com a representação `#[repr(C)]` Rust em Linux/Windows; Android arm64 compila e liga o probe.
- [ ] Auditar o ABI completo do NitroSDK e os serviços dependentes do hardware; o probe de heap confirma somente o cálculo das cinco tabelas no ABI de ponteiros host e não representa o SDK inteiro.
- [ ] Registrar incompatibilidades Metrowerks/ARM e soluções na camada hospedeira.
- [ ] Garantir que a build host não gere ROM Nintendo DS nem utilize toolchain ARM como executável final.

## Fase 2 — Serviços hospedeiros e boot

- [x] Latch hospedeiro de flags IRQ em `arkeon-ds-services::irq`: sinalização, espera bloqueante por máscara, consumo opcional, consulta e limpeza, com testes concorrentes.
- [x] Expor sinalização/espera de flags IRQ pelo `GameRuntime`, preservando máscaras fornecidas pelo adaptador e sem executar callbacks sob lock.
- [x] Integrar o sinal de VBlank ao `FrameClock`: avançar o frame antes de sinalizar o latch e permitir espera que retorna o contador atualizado.
- [x] Adicionar `arkeon-ds-services::rtc`: data/hora civil local derivada de timestamp Unix + offset fornecido pela plataforma, data fixa para testes, dia da semana, registradores BCD do DS e compactação de data para TV Records. Ver `docs/RTC_SERVICE.md`.
- [x] Integrar `HostRtcClock` ao caminho de TV Records em `arkeon-engine::tv_records`: avaliar a Party original e, somente quando superar o recorde, fornecer timestamp e callbacks de checksum por um contexto C local que vive durante a chamada síncrona. A ponte possui testes sintéticos; não representa uma sessão real de Platinum.
- [x] Manter um único `HostRtcClock` opcional no `GameRuntime`, configurado pelo adaptador com o offset UTC local e atualizável sem recriar o relógio. O runtime recusa offsets inválidos e não presume que UTC seja o horário local.
- [ ] Ligar a atualização do offset UTC local aos adaptadores Windows/Linux/Android e construir os callbacks de checksum sobre o `SaveData` da sessão real.
- [ ] Ponto de commit visual no VBlank (`signal_vblank_with_commit`): implementação e testes adicionados; validação CI ainda pendente.
- [ ] Pacer DS em prazos absolutos e driver headless `step -> VBlank/commit -> render`: código e testes adicionados; falta validar CI e integrar o adaptador de tempo/espera da plataforma. O driver não substitui NitroMain/OS_WaitIrq no boot real de Platinum. Ver `docs/FRAME_EXECUTION.md`.
- [ ] Ligar o evento real de VBlank do compositor/apresentador ao runtime e definir o ciclo de produtor/consumidor do loop original do jogo.
- [x] Exportar os serviços host de flags, espera e contador (`OS_GetIrqCheckFlag`, `OS_ClearIrqCheckFlag`, `OS_SetIrqCheckFlag`, `OS_WaitIrq`, `OS_WaitVBlankIntr`, `OS_GetVBlankCount`), controle lógico IE/IME (`OS_GetIrqMask`, `OS_SetIrqMask`, `OS_EnableIrqMask`, `OS_DisableIrqMask`, `OS_EnableIrq`, `OS_DisableIrq`, `OS_RestoreIrq`) e tabela de ponteiros (`OS_InitIrqTable`, `OS_SetIrqFunction`, `OS_GetIrqFunction`). Fixtures C/Rust cobrem flags, consumo single-waiter de VBlank, contador/reset, retornos anteriores IE/IME e round-trip de ponteiro de função. As máscaras/IME são estado lógico host; o dispatcher chama callbacks registrados somente para fontes habilitadas e modela Timer0–Timer3 como one-shot. Os handlers internos DMA/Timer e os registradores físicos ainda não estão completos. O scheduler host já possui run-token cooperativo, hook Idle/Halt e wrappers C de yield, reagendamento, bloqueio aninhado e sleep temporizado; a ABI C host-native de `OSThread*` e o worker GDS continuam pendentes.


- [x] Camada MI ampliada: MIi_CpuCopy/Clear 16/32 e MI_CpuFill/Clear 16, com origem MIT e proveniência preservada.
- [x] Variantes MI_CpuCopyFast/FillFast/ClearFast implementadas pelo Arkeon conforme o contrato documentado; testes de alinhamento, tamanho e cauda.
- [x] Fundação genérica de arenas e heaps aninhados em `crates/ds-services`: alocação low/high, alinhamento, coalescência, handles e validação de propriedade.
- [x] Modelo host específico de Platinum: header de alocação de 16 bytes, heap ID de 8 bits no offset 12, payload isolado e validação de `free`/`free_explicit` em `PlatinumHeapSystem`.
- [x] Backing storage das arenas com alinhamento físico configurável (64 bytes padrão), endereço estável e validação de alinhamento de cada reserva/alocação.
- [x] Calcular e validar o layout da tabela `Heap_InitSystem`: arrays de handles, handles-pai, ponteiros de subheap, contadores e índices lógicos para ponteiros 32/64-bit; reserva de 24 slots e sentinela.
- [x] Modelo hospedeiro independente das arenas `Main`/`MainEx`, com backing alinhado, cursores low/high, reservas opacas e liberação LIFO segura.
- [x] Modelo hospedeiro de ExpHeap: alocação low/high, alinhamento físico, tradução do sinal `+/-` usada pelos chamadores Platinum, liberação arbitrária, coalescência, redução de alocação, estatísticas de fragmentação e destruição segura.
- [x] Expandir o modelo hospedeiro de ExpHeap com IDs de grupo por heap, liberação coletiva por grupo e callbacks ordenados para inspeção/alteração de blocos, sem declarar equivalência ABI NNS.
- [x] Materializar o estado lógico das cinco tabelas de `Heap_InitSystem` como vetores Rust tipados, com handles-raiz, sentinela, índices lógicos, vínculos pai/filho, tokens de backing e contadores por ID lógico.
- [x] Manter um bloco físico de ABI hospedeiro dentro de `PlatinumHeapRuntime`, sincronizando índices e contadores após criar/destruir heaps dinâmicos e alocar/liberar, mesmo quando a tabela lógica foi planejada com largura de ponteiro diferente.
- [x] Reservar `preSize` (arredondado para múltiplo de quatro) e o bloco físico das cinco tabelas em reservas low sucessivas da mesma arena `Main`, quando fornecida ao runtime; manter a reserva do bloco viva e impedir sua liberação enquanto o C/Rust a acessa.
- [x] Permitir que `MemoryManager`/`PlatinumHeapSystem` criem arenas e heaps-raiz diretamente sobre reservas OS Main/MainEx, usando o mesmo backing físico e acesso escopado; manter handles de alocação sem ponteiros crus.
- [x] Coordenar o estado lógico com `PlatinumHeapSystem`: IDs lógicos independentes de handles físicos, contadores em alloc/free, transações de heap filho com rollback e preflight de destruição.
- [x] Inicializar os heaps-raiz diretamente dos templates de `Heap_InitSystem`, na ordem `preSize` Main low → metadados Main low → templates Main low/MainEx high; reservar cada backing uma única vez e criar o heap hospedeiro sobre os mesmos bytes.
- [x] Expor o perfil canônico dos quatro heaps-raiz de Platinum (System/Save/Debug/Application), com capacidades e IDs auditados em `src/system.c`/ `include/constants/heap.h`; reproduzir a fórmula determinística de alinhamento de `preSize` a partir do digest MD5.
- [ ] Preencher os slots de ponteiro com handles NNS reais e validar leitura/escrita pelos chamadores C; os IDs atuais continuam opacos e os ponteiros do bloco permanecem nulos.
- [ ] Implementar semântica/ABI OS completa (`OS_InitAlloc`, `OS_CreateHeap`, cursores e retorno), validar ExpHeap contra NNS e expor símbolos C exatos.
- [x] `FrameClock` para contagem determinística de frames/VBlank, sem avançar tempo por quantidade de leituras.
- [x] `OsTickClock` para converter amostras monotônicas do host em ticks DS pela razão exata 33.513.982/64, com testes sintéticos de sub-frame, regressão e ausência de deriva; ver `docs/OS_TICK_CLOCK.md`.
- [x] Símbolos C host `OS_InitTick`, `OS_IsTickAvailable`, `OS_GetTick` e `OS_GetTickLo`, com estado global sincronizado, retorno BOOL/OSTick/u16 de largura fixa, fallback diagnóstico antes da inicialização e fixture C/Rust; timer físico/IRQ DS e integração real do loop C continuam pendentes.
- [x] `HostMonotonicClock` baseado em `Instant`, integrado a `GameRuntime` para inicializar/amostrar ticks e consultar alarmes sem relógio civil.
- [x] Integrar a amostragem de ticks ao `GameRuntime` com erro explícito para relógio regressivo; o adaptador de tempo monotônico da plataforma e a ABI C continuam pendentes.
- [x] Fila hospedeira determinística de alarmes em ticks: alarmes únicos/periódicos, cancelamento, ordenação estável, coalescência de períodos atrasados e proteção contra overflow (`arkeon_engine::alarm`); não executa callbacks nem declara ABI OS.
- [x] Integrar `AlarmQueue` ao `GameRuntime`, com prazos derivados do `OsTickClock`, cancelamento e retorno dos eventos vencidos sem callbacks dentro da fila.
- [x] Auditar usos de `OS_InitTick`, `OS_GetTick`, `OS_WaitIrq` e `Timer_Start` na revisão fixada de Platinum; não foram encontradas chamadas a `OS_CreateAlarm`/`OS_SetAlarm`.
- [x] Modelo host de Timer 3 em `arkeon_engine::timer3`, com epoch próprio, timestamp de 64 bits, parte baixa/overflows, reinício e integração ao `GameRuntime`; sem declarar IRQ física. Ver `docs/TIMER3_CLOCK.md`.
- [x] Fixture C/Rust para as assinaturas de `Timer_Start`/timestamp/conversões declaradas em `include/timer.h`, além da composição high/low do timestamp; valida ABI de aplicação Platinum sem importar headers ou binários NitroSDK.
- [x] Implementar a ponte C host de `OS_InitTick`, `OS_IsTickAvailable`, `OS_GetTick` e `OS_GetTickLo`, com origem monotônica global e fixture C/Rust.
- [x] Exportar a ABI C de `Timer_Start`, `Timer_GetCurrentTimestamp`, `Timer_TicksToMilliSeconds` e `Timer_TicksToSeconds`, usando o epoch monotônico `Timer3Clock`; `Timer_Start` registra o handler Timer 3, habilita a máscara IE e a callback host sinaliza/re-registra após cada dispatch one-shot. Fixture C/Rust valida assinaturas, monotonicidade, reinício, mask e conversões.
- [x] Expor `GameRuntime::deliver_timer3_overflow` como entrada de overflow confirmado pelo adaptador: aplicar gates IE/IME, despachar a callback C e acordar waiters Rust da sessão; teste cobre bloqueio por IME/IE e re-registro one-shot.
- [x] Implementar polling de overflow Timer 3 sobre a mesma origem monotônica da ABI C; manter um evento pendente enquanto IE/IME bloqueiam a entrega e coalescer overflows adicionais.
- [ ] Integrar o polling ao loop de eventos da janela/plataforma e definir a política de pausa/retomada; ainda não existe uma janela nem um produtor em background.
- [ ] Definir o ponto de despacho do scheduler, política de callbacks/reentrância e integração com os serviços de mods; não atribuir a fila a uma API do NitroSDK sem uso confirmado.
- [x] Sessão NitroFS Rust (`NitroFsArchiveSession`) reúne `NitroFsRuntime`, registry de FSFile e registry compartilhado de `FSArchive`; modela `FS_Init`/`FS_GetTableSize`/`FS_LoadTable`, carrega FAT/FNT no backing da Main Arena via `PlatinumHeapRuntime` (low, 32-byte aligned), mantém leases para arquivos e views, e libera tabelas só após close/unload com regra LIFO. A sessão converte caminhos FNT em `NitroFsArchiveFileId` vinculado ao token guest, chave de sessão e geração do archive; abre apenas IDs do ROM ativo e rejeita IDs de outra sessão ou geração antiga. Testes/Clippy/ABI passaram em Windows, Linux e Android arm64 na CI. **Ainda não é o NitroSDK C completo:** wire `FSArchive`, símbolos C `FS_ConvertPathToFileID`/`FS_OpenFileFast`, campos/status FSFile, archives arbitrários/FS_OpenFileDirect, I/O assíncrono, overlays nativos e boot real ainda pendem. O par wire `FSFileID` de oito bytes já existe em Rust/C, com asserts de layout; a forma wire não inclui geração, ao contrário do ID Rust interno. Ver `docs/NITRO_FS_TABLES.md`, `docs/NITRO_FS_API.md`, `docs/NITRO_FS_ARCHIVES.md`, `docs/PLATINUM_FS_CALLSITE_INVENTORY.md` e `docs/HOST_FILE_SYSTEM_AUDIT.md`.
- [ ] Interrupções, IPC e estados necessários para o caminho de boot.
- [ ] Stubs explícitos para símbolos ainda não integrados; nenhum stub pode simular sucesso.
- [x] Compilar e testar `src/coins.c` do upstream no host, isolado em crate Rust/C com shim Nitro mínima.
- [x] Compilar/ligar o crate de Coins em Linux x64, Windows x64 e Android arm64 na CI.
- [x] Conectar `CoinCase` ao `GameRuntime` como estado econômico headless; carregar somente em `LoadingGameData` e exigir esse estado antes de `Ready`.
- [x] Mapear a cadeia upstream `SaveData_GetCoins → SaveData_SaveTable → pageInfo → gSaveTable` e registrar os limites em `docs/SAVE_DATA_INTEGRATION_AUDIT.md`.
- [x] Criar `PlayerSaveView` que valida o layout C/Rust e permite ler/alterar somente `PlayerSave.coins` em uma página já isolada, sem modificar campos vizinhos.
- [x] Reproduzir em Rust a fórmula de `SaveTableEntry_BodySize` e o cálculo de `pageInfo`/`blockInfo` usando tamanhos fornecidos, com fixtures de offsets, footers, setores e limites.
- [x] Medir as 38 `sizeFunc` originais de `gSaveTable` em unidades C isoladas e gerar o mapa completo de páginas/blocos com tamanhos e offsets reais; CI Linux x64 e Windows x64 passou com valores idênticos. O resultado é uma medição host x64 e ainda não substitui a verificação de ABI ARM32 do formato DS. Ver `docs/SAVE_DATA_INTEGRATION_AUDIT.md`.
- [x] Executar `SavePageInfo_Init` e `SaveBlockInfo_Init` originais num harness C e comparar os 200 campos de página/bloco com o mapa Rust; Linux x64 e Windows x64 passaram. O layout ARM32 do DS continua pendente.
- [x] Implementar `load_save_image` para ler as regiões primária/backup do .sav, validar footers Normal/Boxes e reconstruir o corpo SaveData com mapa derivado das 38 funções originais.
- [x] Validar footer de um bloco Normal/Boxes já reconstruído: layout C/Rust, tamanho, assinatura, ID e CRC16/CCITT do conteúdo anterior ao footer, com fixtures sintéticas.
- [x] Reproduzir a seleção de cópias do `SaveData_LoadCheck`, incluindo wrap de contadores, estados inválidos/parciais/válidos e seleção de pares recuperáveis; cobertura com fixtures sintéticas.
- [x] Medir as seis entradas de `gExtraSaveTable` e suas três `sizeFunc` originais; validar os footers extras.
- [x] Persistir a entrada não espelhada Hall of Fame (ID 0), com contador derivado da cópia íntegra, atualização das duas cópias, releitura/validação e substituição atômica na sessão.
- [x] Persistir as entradas espelhadas (IDs 1..=5) coordenando payload, `currKey`, `oldKey`, `keyFlag` e `MiscSaveBlock` na mesma transação, com validação do candidato antes da troca atômica.
- [x] Conectar `PlayerSaveView` ao `GameRuntime`: restaurar moedas de uma página PlayerSave previamente isolada e gravar o saldo de volta no mesmo campo.
- [x] Alimentar o construtor com as 38 `sizeFunc` compiladas do upstream e conferir `pageInfo`/`blockInfo` contra os inicializadores C originais. Verificação Linux/Windows; ABI ARM32 continua pendente.
- [x] Extrair a página Player reconstruída pelo ID `SAVE_TABLE_ENTRY_PLAYER = 1` e conectar a leitura/escrita de Coins ao `GameRuntime`; testar ida/volta com buffer sintético e atualizar o CRC16 da página. O boot ainda não inicializa um SaveData real.
- [ ] Persistir alterações com footer/checksum e cópia primária/backup consistentes, somente depois que a reconstrução e seleção de blocos estiverem validadas.
- [ ] Logs de diagnóstico para símbolo/serviço não implementado.

## Fase 3 — Cartucho e dados

- [x] Leitor NitroFS/FAT/FNT com validação de limites e leitura sob demanda.
- [x] Ler offsets ARM9/ARM7 e validar tabelas de overlays; `NitroFs::read_overlay_payload` escolhe `compressed_size` (BLZ) ou `ram_size` (sem compressão), valida o limite FAT e prepara bytes com teto de expansão. `NdsOverlayPayload::validate_image_layout` confere `ram_size`, BSS e `sinit`; `NdsOverlayImagePlan::materialize_staging_buffer` monta imagem + BSS zerado num buffer hospedeiro limitado. HMAC MultiBoot, mapeamento/limpeza em RAM virtual, execução de inicializadores e ciclo de vida Nitro OS continuam pendentes. Ver `docs/NDS_OVERLAY_TABLES.md`.
- [x] Leitor NARC com acesso zero-copy aos membros e inspeção pela linha de comando.
- [x] Descompressor LZ10/LZ11 com limite explícito de saída, validação de referências e suporte a padding.
- [x] Descompressor BLZ reverso com trailer/padding validados, prefixo literal, dados anexados, limites de saída e erros de referência/truncamento; ligado à preparação de payload dos overlays, mas não ao mapeamento de memória/execução. Ver `docs/NINTENDO_BLZ.md`.
- [x] Parser do cabeçalho Nitro comum e indexação zero-copy de seções para recursos gráficos/animação.
- [x] Leitor NCGR: seção RAHC, dimensões em tiles, profundidade 4bpp/8bpp, flags e dados de pixels zero-copy; preserva SOPC opcional sem interpretá-la.
- [x] Expansão linear dos índices de paleta NCGR para 4bpp (nibble baixo primeiro) e 8bpp; não aplica paletas nem layout de tiles.
- [x] Leitor NCLR: PLTT 16/256 cores, PMCP opcional, slots não sequenciais, BGR555 e reconhecimento de lengthDataColor físico/complementar.
- [x] Tabela trigonométrica fx16 de 4096 pares e wrappers FX_SinIdx/FX_CosIdx, com verificação integral na ROM USA Rev. 1.
- [x] Fallback host FX_MulFunc com arredondamento 20.12, overflow modular e testes de extremos.
- [x] API genérica RLE Nintendo com limite de saída e testes sintéticos; a presença de RLE válido nos recursos auditados de Platinum permanece não confirmada.
- [x] Decodificador Huffman genérico 4/8 bits com limite de saída, validação de árvore e testes sintéticos; confirmação de recursos Huffman reais de Platinum permanece pendente.
- [ ] Cache local versionado, verificável e fora da árvore Git.
- [ ] Validação de identidade/revisão antes da preparação dos dados.
- [ ] Pipeline de extração privada sem assets no Git, CI ou releases.
- [x] Testes sintéticos negativos: tabelas sobrepostas, diretório FNT truncado, FAT fora dos limites, chunk NARC truncado e membro fora do GMIF.
- [ ] Testar o leitor Rust com a ROM local do usuário em execução de desktop; manter a ROM fora de CI/Git.
- [x] Validar a compilação e ligação C/Rust para Windows x64 e Android arm64; Linux x64 também passa pela CI.

## Fase 4 — Hardware hospedeiro, imagem e áudio

- [ ] Completar a camada geral de memória, DMA, barramento, IRQ e periféricos necessária aos módulos integrados. A memória guest, VRAM/WRAM e a rota MMIO/FIFO GX já cobrem partes específicas, mas não equivalem ao mapa DS e ao barramento completos.
- [x] Renderer 2D, parte 1 (`crates/renderer`): conversão BGR555→RGBA e camada BG em modo texto (4/8 bpp, 4 tamanhos de mapa, espelhamento, banco de paleta, rolagem com wrap, erro explícito para tile ausente).
- [x] Renderer 2D, parte 2: sprites OBJ da OAM (formas/tamanhos, Y com wrap, X com sinal, 4/8 bpp, espelhos, mapeamento 1D/2D, prioridade e empate por índice) e compositor por prioridade com cor de fundo (`obj`, `compose`).
- [x] Renderer 2D, parte 2b: OBJ afim com matriz PA/PB/PC/PD 8.8 lida dos quatro slots attr3 da OAM selecionados por attr1[13:9], rotação/escala inversa, double-size, recorte e prioridade preservada (veja `docs/OBJ_AFFINE.md`).
- [x] Renderer 2D, parte 3a: operações BGR555 de alpha blend, brighten e darken, coeficientes 0..16, máscaras de primeiro/segundo alvo e composição com a segunda camada visível.
- [x] Renderer 2D, parte 3b1: BG afim tiled regular (mapa 8-bit row-major, tiles 8bpp, tamanhos 128/256/512/1024, matriz 8.8, referência 20.8 assinada e wrap/recorte).
- [x] Renderer 2D, parte 3b2: bitmap affine 8bpp indexado e 16bpp direct-color com bit 15 alpha, quatro tamanhos padrão e large bitmap 8bpp do engine A (modo 6) como extensão de hardware além do Eidos; CI 1761 aprovada em Linux, Windows e Android arm64 cross-compile.
- [x] Renderer 2D, parte 3b3a: janelas WIN0/WIN1/OBJ-mask/outside, prioridade por região, filtros BG/OBJ por pixel e bit EFFECT aplicado antes dos efeitos BGR555; `ObjLayer::render_frame_with_mosaic` agora gera a máscara a partir dos OBJ OAM mode 2 (veja `docs/2D_WINDOWS_MOSAIC.md`; CI 1785/1800 passaram Linux/Windows/Android arm64 cross-compile).
- [x] Renderer 2D, parte 3b3b1: BG extended affine com mapa row-major de 16 bits, tile 8bpp, H/V flip, linha de paleta, matriz 8.8, referência signed 20.8 e wrap (veja `docs/EXTENDED_AFFINE.md`; CI 1814 passou Linux/Windows/Android arm64 cross-compile).
- [x] Renderer 2D, parte 3b3b2: BG texto 8bpp com slot de paleta estendida 16x256 e seleção BG0/BG1 entre slots 0/1 e 2/3 pelo bit de seleção (CI 1816 em validação).
- [x] VRAM guest data plane: MMIO VRAMCNT_A–I/WRAMCNT em `GuestMemorySession`; memória física A–I; janelas CPU 0x06000000–0x07000000 com MST/offset, espelhamento e páginas sem banco; snapshot físico para sincronizar o renderer (`docs/VRAM_MAPPING.md`).
- [x] Armazenamento físico VRAM A–I e mapeamento controlado por VRAMCNT: janelas Main/Sub BG/OBJ e LCDC, slots de textura, paletas estendidas e ARM7; espelhamento, limites e testes sintéticos (veja `docs/VRAM_MAPPING.md`). A política de bancos sobrepostos ainda é determinística por primeira atribuição, não o barramento OR completo.
- [x] Decodificador DISPCNT/BGxCNT/HOFS/VOFS em `arkeon_renderer::display`: BG mode 0–7, BG0 3D, tipos Text/Affine/Extended/Large, bases main/sub, scroll, mosaic, profundidade, paleta estendida e configuração OBJ (veja `docs/DISPLAY_REGISTERS.md`; ainda falta a leitura dos registradores pelo runtime).
- [ ] Primeiro caminho vertical BG texto: ler mapa/tile data pelas janelas VRAM, consumir paleta normal ou slot estendido e rasterizar 256×192 (veja `docs/BG_TEXT_VRAM_BUILDER.md`; aguardando CI).
- [ ] Renderer 2D, parte 3b3b4: ligar as escritas DISPCNT/BGxCNT/HOFS/VOFS/VRAMCNT ao runtime DS; construir automaticamente BG affine/extended/bitmap e OBJ a partir de VRAM/OAM; compor, sincronizar e apresentar os dois engines.
- [x] Renderer 2D, parte 3b4: MOSAIC decodifica os quatro campos H/V de 1..16; BG indexado/RGBA usa a grade global e OBJ attr0 bit 12 usa a mesma fase em canvas (CI 1799 passou em Linux/Windows/Android arm64 cross-compile).
- [x] Primitivas de construção de matrizes fixas 2x2/3x3/4x3/4x4: identidade, rotações, escala e conversão de layout, com proveniência e testes de contrato.
- [x] Renderer 3D, estágio 1: matrizes 4x4 fx32, transformação de posição, projeção homogênea inicial e rasterização de triângulos por software com interpolação RGBA e depth buffer.
- [x] Renderer 3D, estágio 1b: clipping homogêneo Sutherland–Hodgman nos seis planos, interpolação XYZW/RGBA e descarte de polígonos inteiramente fora (veja `docs/G3D_PIPELINE.md`; ainda falta ligar o clipping à FIFO/display lists GX).
- [x] Renderer 3D, estágio 1c: decodificação estrutural de command words e parâmetros do FIFO GX (opcodes 0x10–0x72 conhecidos), com validação de slots, truncamento e larguras; veja `docs/GX_FIFO_DECODER.md`. Ainda não executa os comandos nem produz geometria.
- [x] Renderer 3D, estágio 1d: executar MTX_MODE, IDENTITY, LOAD/MULT 4×4/4×3/3×3, SCALE, TRANS e pilhas PUSH/POP/STORE/RESTORE, com ponteiros/erro parcial de GXSTAT. CI aprovado em Linux, Windows e Android arm64; a ligação aos registradores MMIO e os bits busy/FIFO continuam pendentes (veja `docs/GX_MATRIX_EXECUTION.md`).
- [x] Renderer 3D, estágio 1e: executar VTX_16/10/XY/XZ/YZ/DIFF, COLOR/NORMAL/TEXCOORD e BEGIN_VTXS; montar triângulos/quads/strips, clipping e rasterização por cor em `G3dFrameBuffer`. CI aprovado em Linux, Windows e Android arm64; a ingestão ainda é fornecida pelo chamador (veja `docs/GX_VERTEX_EXECUTION.md`).
- [x] Renderer 3D, estágio 1f: MMIO guest para GXFIFO direto, portas indiretas, FIFO de 256 entradas, PIPE de quatro entradas e GXSTAT parcial. GuestMemorySession despacha os acessos ARM9 alinhados; veja `docs/GX_COMMAND_FIFO.md`.
- [x] Renderer 3D, estágio 1g: consumidor GxGeometryHostSession drena PIPE por orçamento, agrega e executa comandos suportados, atualiza status matricial e aplica SWAP_BUFFERS com rasterização/troca de framebuffers de software. PlatinumFrameHostSession entrega o buffer frontal ao compositor 2D como BG0.
- [x] Renderer 3D, estágio 1h: PlatinumFrameCallbacks liga o host composto ao FrameDriver na ordem step -> VBlank/commit -> render. O host fornece callbacks de lógica/commit guest; execução CPU ARM9/NitroMain ainda não existe (veja `docs/GX_FRAME_HOST.md`).
- [x] Integração da Geometry Engine Eidos: `GxGeometryHostSession` envia comandos completos montados pela FIFO guest aos ports diretos de `hw3d.c`, com binding de I/O e snapshots de TextureData/TexturePalette da VRAM guest; `SWAP_BUFFERS` publica o framebuffer Eidos como BG0 para o compositor.
- [x] Readback de registradores GX: publicar GXSTAT, RAM_COUNT, POS/VEC_TEST e resultados de matrizes no backing MMIO guest; incluir diagnóstico de frame/decodificação e contadores de rejeição da rasterização.
- [x] Teste de integração 3D com textura proveniente de VRAM LCDC: validar caminho guest VRAM → binding Eidos → rasterização → framebuffer após `SWAP_BUFFERS`.
- [ ] Completar equivalência de estados/opcodes GX e semântica de FIFO/PIPE, status busy/IRQ e sincronização temporal; o executor host atual não é uma simulação ciclo a ciclo do hardware DS.
- [ ] Fechar o caminho 3D para o jogo real: alimentar a engine com display lists e recursos NSBMD/NSBTX chamados por Platinum, validar câmeras, materiais, transparência, iluminação, fog, edge marking e cenas reais; cobrir recursos/opcodes ausentes (incluindo shadow polygons), sincronização e eventual backend GPU. O caminho sintético de FIFO, textura e framebuffer já está integrado, mas não é alimentado por uma execução real de NitroMain.
- [x] Matemática de layout de telas (dual, uma tela e receitas unificadas) e mapeamento janela→toque em `arkeon_engine::display_layout`; veja `docs/ONE_SCREEN_MODE.md`.
- [x] Canvas widescreen, alargamento horizontal do 3D e escala inteira da interface (matemática) para o modo Remaster.
- [ ] Apresentação real das telas (depende do compositor 2D) e fallback por cena.
- [ ] Modo uma tela Remaster: receitas por cena de Platinum, interface refeita e batalhas no mapa real (veja `docs/ONE_SCREEN_MODE.md`).
- [x] Player host SSEQ/SDAT, headless: resolução de notas PCM/PSG, agenda por frames, note-on/key-off no instante previsto, ganho de sequência/volume/expressão/velocity, pan e envelope ADSR; gate mínimo PSG de 50 ms e sustentação de one-shot PCM até o gate/release.
- [x] SSEQ Tie no player host: estado propagado pela timeline e resolução SDAT; retunagem PCM/PSG sem recriar voz, handle, cursor/fase ou envelope; liberação de vozes em cada comando C8 e no fim de trilha; fontes contínuas/loopadas de duração zero permanecem ativas até a liberação da trilha. Testes sintéticos cobrem reuso de canal e fim de trilha; ainda falta validar com sequências reais de Platinum.
- [x] Alocador host dos 16 canais físicos: primeiro slot livre, retenção do canal durante release, descarte/contador quando todos estão ocupados e reutilização do menor canal livre; CI 1741 aprovada em Linux/Windows e Android arm64 cross-compile.
- [x] Variáveis, comparações e prefixos SSEQ A0/A1/A2 na linha do tempo, com variáveis do chamador e laços condicionais; testes sintéticos, ainda sem sequências reais. Ver `docs/SSEQ_FORMAT.md`.
- [ ] Áudio completo: portamento, sweep e modulação SSEQ (pitch bend já aplicado a vozes ativas), seleção MIDI de bancos não zero, parâmetros e prioridades completos, SSAR/STRM, arbitragem compatível com o driver ARM7 e saída de dispositivo Windows/Linux/Android ligada às chamadas ARM9/SND/ARM7 do jogo.
- [ ] Primeiro boot visual, com captura e logs reproduzíveis.

## Fase 5 — Progressão funcional

- [ ] Carregamento do jogo após o boot inicial.
- [ ] Campo, colisão, movimento e transições.
- [ ] Objetos, NPCs, diálogos, gatilhos e eventos.
- [ ] Menus, equipe, mochila, Pokédex e armazenamento.
- [ ] Encontros, batalhas e progressão.
- [ ] Salvamento e recuperação de dados corrompidos.

A lógica dessas áreas deve vir, sempre que possível, das unidades de código do jogo integradas ao host, e não de uma VM paralela escrita para reproduzir manualmente os scripts.

## Fase 6 — Plataforma e distribuição

- [x] Modelo tipado de preferências do aplicativo em `arkeon_engine::settings`, com validação de versão de esquema, janela, escalas, áudio e conflitos de controles.
- [x] `stage_save_data_block_image` + `SaveDataFileSession::persist_block`: reproduz `SaveData_SaveBlock` para um único bloco Normal/Boxes já existente e íntegro; mantém o contador global, incrementa o contador do bloco, recalcula footer/CRC16, grava na cópia inativa e relê o candidato antes da troca atômica. A sessão compara o arquivo em disco com o snapshot de abertura e recusa alterações externas já observáveis. Fixtures sintéticas cobrem round-trip de Coins, preservação do outro bloco e recusa de snapshot obsoleto; CI run 1656 passou integralmente em Linux, Windows e Android arm64. Não cobre `fullSaveRequired`, gravação inicial de jogo novo nem transação dos saves extras.
- [x] `stage_full_save_recovery_image` + `SaveDataFileSession::persist_full_save_recovery`: reconcilia Normal/Boxes em saves existentes com relatório `Ok` ou `Corrupt`; incrementa o contador global e os dois contadores de bloco, grava as duas cópias inativas e exige novo resultado `Ok` pelo leitor antes da troca atômica. Testes sintéticos cobrem uma gravação Normal interrompida e recusa de imagem `Empty`; CI 1675 passou integralmente em Linux, Windows e Android arm64. Não inicializa um save novo: a chamada das 38 `initFunc` originais ainda falta.
- [x] `arkeon_engine::save_data_session::SaveDataFileSession`: abre o `.sav` com limite explícito, monta o mapa usando as 38 `sizeFunc` originais, reconstrói Normal/Boxes via `load_save_image` e entrega `ReconstructedSaveData` para `GameRuntime`. `persist_validated_image` redecodifica e exige `SaveDataLoadResult::Ok` antes da troca atômica. Fixtures sintéticas cobrem abertura, Coins via PlayerSave, transferência ao runtime, arquivo ausente/grande e recusa de candidata inválida; CI run 1640 aprovada em Linux/Windows, cross-compile Android arm64 em andamento.
- [x] `arkeon_engine::save_file_store`: leitura com limite escolhido pelo chamador e gravação atômica da imagem completa por temporário irmão sincronizado, seguida de `rename` POSIX (Linux/Android) ou `MoveFileExW` com substituição/write-through (Windows); falhas pré-troca preservam o arquivo anterior e removem o temporário. Cobertura sintética para arquivo ausente/vazio, limite, substituição e falha; CI run 1629 aprovada em Linux/Windows e compilação cruzada Android arm64.
- [x] Persistência v1 em `arkeon_engine::settings_store`: gravação temporária sincronizada, backup da geração anterior, recuperação de arquivo corrompido, migração v0 e limites defensivos de leitura; CI aprovada em Linux/Windows e compilação cruzada Android arm64 (run 46878072531). Falta seleção de diretório por plataforma.
- [ ] Interface nativa de aplicativo e configurações no PC, integrada ao armazenamento e aos adaptadores reais de janela/renderer/áudio/entrada.
- [ ] Entrada por teclado/controle e mapeamento para as entradas do jogo.
- [x] Política de avanço rápido (`arkeon_engine::fast_forward`): segurar/alternar, 2×/4×/sem limite, modificadores de teclado, foco, atalhos do sistema e bloqueio; `FrameDriver::execute_burst` executa todos os frames de lógica e renderiza o último. Testes sintéticos. Ver `docs/FAST_FORWARD.md`.
- [ ] Ligar o avanço rápido a janela/entrada reais: associações padrão (Tab e clique do analógico direito), indicador de velocidade na tela e comportamento do áudio.
- [ ] Android arm64: ciclo de vida, toque, pausa/resume, armazenamento e APK.
- [ ] Build e smoke test Windows x64.
- [ ] Build e smoke test Linux x64.
- [ ] Build e smoke test Android arm64 em dispositivo real.
- [ ] Pacotes sem ROM e sem dados extraídos.

## Critério de conclusão

Um item só passa para concluído com implementação, testes reproduzíveis e documentação. Uma unidade compilada não representa um jogo funcional; um boot visual não representa progressão completa; uma build sem teste em dispositivo não comprova suporte à plataforma.
## Etapa 1 — Auditoria do bootstrap nativo (05/12/2026)

- [x] Consultar o boot atual do Eidos e registrar o HEAD usado como referência comportamental: \`31a542acc007757dd01994fec61a02289ed066fe\`.
- [x] Auditar a sequência \`NitroMain\` → \`InitSystem\` → loop VBlank de Pokémon Platinum na revisão upstream fixada \`79f40c44924565dc1e88a498db9728f633dabe01\`.
- [x] Confirmar que \`FieldSystem\` só nasce depois, por um template de ApplicationManager; não tratá-lo como entrada direta do boot.
- [x] Registrar a cobertura real e os bloqueios entre os serviços host existentes e as chamadas originais em \`docs/NATIVE_BOOTSTRAP_AUDIT.md\`.
- [ ] Implementar o contrato inicial de \`OS_Init\` e ligar o estado de OS/IRQ/arenas sem declarar serviços incompletos como disponíveis.
- [ ] Ligar a sequência original de \`InitHeapSystem\`, os quatro task managers e a entrega real de VBlank.
- [ ] Conectar NitroFS e SaveData à ABI e ao contexto de memória da sessão real.
- [ ] Executar \`NitroMain\` e atingir abertura/título antes de avançar para New Game/Continue e \`FieldSystem\`.

A auditoria está concluída; o bootstrap executável ainda não está. A próxima alteração de código deve começar no primeiro serviço real de \`InitSystem\`, não em um simulador paralelo de frames.
### Subetapa 1.1 — Contrato ARM9 de \`OS_Init\` (05/12/2026)

- [x] Consultar o contrato NitroSDK de \`OS_Init\`, \`OS_InitArena\`, \`OS_InitThread\` e a semântica de registro de handlers.
- [x] Confirmar no código Platinum que \`OS_InitTick\` é chamado separadamente depois de \`OS_Init\` e \`GX_Init\`.
- [x] Registrar a cobertura de cada serviço e recusar um shim \`OS_Init\` parcial que declare sucesso com dependências ausentes.
- [x] Implementar o núcleo scheduler host em Rust: launcher, idle, prioridades, estados executável/dormindo/encerrado, run-token cooperativo e transferência entre workers host.
- [x] Ligar as operações cooperativas `OS_Sleep`, `OS_YieldThread`, `OS_RescheduleThread`, `OS_DisableScheduler`, `OS_EnableScheduler` e os waiters IRQ ao token da sessão, com testes Rust e fixtures C.
- [x] Definir e medir os tipos C host-native `OSThread`/`OSThreadInfo`/filas e publicar os registros iniciais launcher/idle em `OSi_ThreadInfo`, com reset de máquina testável.
- [ ] Completar a ABI C de threads de usuário (`OS_CreateThread`, `OS_WakeupThreadDirect`, `OS_ExitThread`, filas/join/destrutores e registry/lifetime de `OSThread*`), sincronizar `OSi_ThreadInfo.current` com os handoffs e publicar `OSThreadInfoWire` no campo guest `OSSystemWork.threadinfo_mainp`.
- [ ] Completar a composição das arenas/IRQ e dos demais serviços de \`OS_Init\` antes de exportar o símbolo \`OS_Init\`.

A referência Eidos continua sendo consultada por comportamento. A implementação do scheduler, as estruturas e a ponte C serão próprias do Arkeon.

### Subetapa 1.2 — Núcleo determinístico de threads (05/12/2026)

- [x] Criar em Rust o modelo de estados/prioridades de threads, com launcher 16 e idle 32.
- [x] Modelar criação em Sleeping, wakeup explícito, preempção por prioridade, sleep, yield, encerramento de thread de usuário e Disable/EnableScheduler aninhados.
- [x] Adicionar testes unitários sintéticos para as transições e publicar os limites em \`docs/OS_THREAD_SCHEDULER.md\`.
- [x] Validar formatação, testes do workspace, SaveTable, ABI C/Rust, Clippy e ícone em Linux/Windows pela CI (run 2015).
- [x] Cross-compilar runtime e crates de compatibilidade para Android arm64 pela CI (run 2015; compilação cruzada, não execução em dispositivo).
- [x] Implementar execução concorrente hospedeira e transferência efetiva do run-token por pontos cooperativos.
- [x] Criar o hook host Idle/Halt e o `IdleFramePump` com produtor de display/VBlank independente e despacho de IRQs após o hook.
- [x] Exportar a fatia C de scheduler usada sem ponteiros de thread: `OS_Sleep`, `OS_YieldThread`, `OS_RescheduleThread`, `OS_DisableScheduler` e `OS_EnableScheduler`.
- [ ] Integrar o pump ao proprietário da sessão PC interativa e ao loop real de `NitroMain`.
- [ ] Completar a ABI C de objetos `OSThread`/`OSThreadQueue`, criação/wakeup/saída e o ciclo de vida do worker GDS.

O scheduler já transfere o run-token entre workers host em pontos cooperativos; ainda não é a ABI C Nitro completa e não comprova um boot jogável.

### Subetapa 1.3 — Filas de espera do scheduler (05/12/2026)

- [x] Adicionar IDs de filas de espera por sessão.
- [x] Modelar sleep em fila, wakeup de todos os waiters e wakeup direto que remove a associação anterior.
- [x] Adicionar testes para ordenação por prioridade, wakeup direto e filas desconhecidas.
- [ ] Validar formatação, workspace tests e Clippy em Linux/Windows, mais cross-compile Android arm64.
- [ ] Implementar a camada de execução hospedeira com um único run token de jogo e sincronização real.
- [ ] Ligar espera de IRQ/VBlank ao handoff de execução.
- [ ] Expor a ABI C Nitro só depois de provar layouts e contrato de cada chamada.

Esta subetapa ainda é um modelo determinístico de filas e estados, não execução de threads real nem boot.

### Subetapa 1.4 — Handoff cooperativo entre threads host (05/12/2026)

- [x] Acrescentar coordenador de execução com \`Arc<Mutex<_>>\` e \`Condvar\`.
- [x] Exigir o token corrente para operações de wake/sleep/yield/término.
- [x] Bloquear a thread host que cede o token até ela voltar a ser selecionada.
- [x] Adicionar teste concorrente de wakeup, sleep em fila, retomada e encerramento.
- [x] Validar formatação, testes do workspace, SaveTable, ABI C/Rust, Clippy e ícone em Linux/Windows; cross-compile do runtime/ABI Android arm64 (run 2021).
- [ ] Ligar \`OS_WaitIrq\`, dispatcher e VBlank ao handoff no ponto correto do loop de Platinum.
- [ ] Criar o idle/Halt event pump e integrar as quatro task managers.
- [ ] Medir layouts e expor ABI C das funções Nitro de thread.
- [ ] Só depois compor o \`OS_Init\` e executar \`NitroMain\`.

O runtime host de handoff é cooperativo e testável, mas ainda não está conectado ao jogo original.


### Subetapa 1.5 — Handoff de OS_WaitIrq para o run token (05/12/2026)

- [x] Vincular uma thread host à identidade Nitro e à fila IRQ da sessão.
- [x] Fazer OS_WaitIrq/OS_WaitVBlankIntr em threads vinculadas dormir na fila Nitro e liberar o token.
- [x] Sincronizar checagem do latch e entrada em Sleeping para evitar lost wakeups.
- [x] Manter fallback Condvar para chamadas host sem binding.
- [x] Adicionar teste concorrente com launcher produtora e worker aguardando IRQ.
- [x] Validar formatação, testes do workspace, SaveTable, ABI C/Rust, Clippy e SVG em Linux/Windows; cross-compile do runtime e ABI C/Rust Android arm64 (CI run 2025).
- [ ] Implementar event/idle-Halt pump e produtor de VBlank que participe do scheduler.
- [ ] Ligar a espera C e os callsites reais ao loop de NitroMain e provar a primeira tela de Platinum.

A subetapa integra o bloqueio C com o scheduler em sessões explicitamente vinculadas; ainda não fornece um produtor automático de eventos nem bootstrap completo.


Resultado da subetapa 1.5: CI run 2025 passou em Linux, Windows e Android arm64 (cross-compile). O teste concorrente de IRQ/run token foi executado nas duas plataformas desktop. O próximo bloqueio é o event/idle-Halt pump e a geração de VBlank/Timer, não mais a entrega cooperativa do token em OS_WaitIrq para threads explicitamente vinculadas.


### Subetapa 1.6 — Idle/Halt pump, eventos e task managers de Platinum (05/12/2026)

Referência Eidos reconsultada: HEAD `47f24e5d8721e3535ac6a2d9cfd2170c1d457341`, documentos `docs/boot.md` e `docs/runtime.md`, além de `sdk/os_interrupt.c`, `sdk/os_thread.c` e `demo/eidos_boot.c`. Para os contratos específicos de Platinum, a autoridade é a revisão fixada `pret/pokeplatinum` `79f40c44924565dc1e88a498db9728f633dabe01`.

- [x] Criar uma thread host dedicada à identidade Nitro Idle, acionada somente quando recebe o run token.
- [x] Permitir que o Idle acorde waiters com handoff adiado, devolvendo o token ao jogo ao fim do halt hook.
- [x] Criar `IdleFramePump` com prazos absolutos de `FramePacer`, usando a razão exata do clock DS.
- [x] Separar o frame de boot do loop de gameplay: o pump atualiza periféricos, confirma VBlank, renderiza e entrega a IRQ; não executa um callback substituto para NitroMain.
- [x] Consultar Timer 3 durante o ciclo idle; se o overflow ceder o token a uma thread do jogo, preservar o prazo do VBlank ainda não concluído.
- [x] Criar `signal_vblank_after_render` para que o caminho idle só sinalize/despache VBlank depois do commit e da renderização.
- [x] Implementar um modelo Rust de `SysTaskManager` e os quatro gerenciadores com as capacidades originais 160/32/32/4, ordenação estável, Active/Inactive e mutações seguras durante callbacks.
- [x] Validar a ABI C/Rust de `SysTask`/manager com fixture C, comportamento e layout nas toolchains desktop e Android arm64 (cross-compile).
- [x] Reservar/inicializar os quatro managers na arena Main, em ordem Main/VBlank/PostVBlank/Print, com capacidades 160/32/32/4 e rollback em falha.
- [x] Adicionar binding guard para wrappers globais e validar AddTask através de `SysTask_Start`; o binding único é removido ao descartar o guard.
- [x] Implementar ABI C host-native de arenas Main/MainEx: configuração de backing, OS_InitArena one-shot, OS_Get/SetArenaLo/Hi e OS_AllocFromArenaLo/Hi com wrappers Main/MainEx.
- [x] Adicionar fixture C/Rust para limites, alinhamento low/high, recuo de cursor, arena indisponível e falha por falta de espaço.
- [x] Validar formatação, workspace tests, SaveTable, ABI C/Rust, Clippy e ícone em Linux/Windows; cross-compile Android arm64 (CI run 2075).
- [ ] Ligar os ponteiros dos managers aos campos `gSystem.*TaskMgr` e executar cada manager nos callsites originais de `NitroMain`, `VBlankIntr` e `DummyVBlankIntr`.
- [ ] Derivar o tamanho/base do backing Main do layout de memória de Platinum e configurar `Arkeon_ConfigureHostArena` no launcher antes de `NitroMain`.
- [ ] Integrar `OS_InitArena` ao `OS_Init` real; atualmente o serviço de arena é configurável e independente, e não inicializa sozinho a partir de endereços do linker.
- [ ] Completar os IDs de arena que Platinum realmente usar além de Main/MainEx e validar os serviços de heap/arena adicionais.
- [x] Definir os layouts C host-native `OSThread`/`OSThreadInfo`/`OSThreadQueue` e medir os tamanhos, alinhamentos e offsets no compilador C host; manter os tipos wire guest separados.
- [ ] Completar o dispatcher C de threads, registry/lifetime de `OSThread*` de usuário, sincronização do `current` e publicação de `OSThreadInfoWire` no `OSSystemWork` guest.
- [ ] Conectar `OS_Halt`, o dispatcher físico/lógico, DISPSTAT/IF/IE/IME, periféricos e o bootstrap real ao fluxo original de Platinum.
- [ ] Executar `NitroMain` com dados de jogo fornecidos localmente e comprovar o primeiro boot visual reproduzível antes de declarar `OS_Init` completo.

O Eidos comprova o modelo do host/idle para a sua própria plataforma de Pokémon Black; ele não substitui o contrato dos quatro `SysTaskManager` de Platinum. A lista de task callbacks do Eidos não foi copiada nem usada como implementação dos gerenciadores Platinum.


### Validação integrada da arena e ABI SysTask (05/12/2026)

A CI 2069 passou integralmente: [GitHub Actions run 2069](https://github.com/CarlosCosta07-s/Arkeon/actions/runs/47541094011).

- Linux e Windows: formatação, testes do workspace, auditoria SaveTable, fixture C/Rust, Clippy e verificação do SVG passaram.
- Android arm64: runtime e crates de compatibilidade/ABI compilaram para o alvo; não houve execução em aparelho.
- Os testes incluem alocação de quatro managers na arena Main, verificação de capacidade e liberação LIFO, rollback em arena pequena, binding global com exclusão de binding duplicado e rejeição de `SysTask_Start` após unbind.

Essa validação não liga os managers a `gSystem` nem executa os callsites originais de Platinum. A próxima integração precisa ser feita dentro do caminho `InitSystem`/dispatcher, não por um segundo loop de tarefas.


### Validação da ABI C de arenas Main/MainEx (05/12/2026)

A CI 2075 passou integralmente: [GitHub Actions run 2075](https://github.com/CarlosCosta07-s/Arkeon/actions/runs/47542295124).

- Linux e Windows: formatação, testes do workspace, SaveTable, ABI C/Rust, Clippy e verificação do SVG passaram.
- Android arm64: runtime e crates de compatibilidade/ABI passaram pela compilação cruzada; não houve execução em aparelho.
- A fixture C chama a implementação Rust e valida configuração anterior a `OS_InitArena`, limites, alocação low/high, arredondamento de alinhamento, reposicionamento/recuo dos limites, rejeição de espaço insuficiente e reset controlado.

A implementação cobre somente os IDs ARM9 Main (0) e MainEx (2). O tamanho do backing Main ainda deve vir do layout de memória específico de Platinum e ser configurado pelo launcher. Isso não equivale ao `OS_InitArena` completo de nove arenas nem à integração dentro de `OS_Init`.



### Integração Nitro PXI de Platinum (06/12/2026)

Auditoria do contrato e mapa de inserção registrados em [docs/PXI_NITRO_INTEGRATION.md](PXI_NITRO_INTEGRATION.md). A referência Eidos foi revisada em `docs/boot.md` e `docs/runtime.md`; os contratos de PXI foram conferidos no NitroSDK fixado em `subprojects/NitroSDK.wrap`, e os callsites foram conferidos em `src/system.c` e `src/main.c` da revisão Platinum autorizada.

- [x] Documentar os protótipos/status e o protocolo de `PXI_InitFifo`, callbacks, readiness, envio e handler de recepção a partir do NitroSDK fixado.
- [x] Mapear o backing compartilhado `OSSystemWork.pxiHandleChecker[0..1]` e os endereços guest `0x027FFF88`/ `0x027FFF8C`.
- [x] Definir as fronteiras de inserção: ABI C/Rust, register file IPC, dispatcher IRQ, peer ARM7 e ciclo de vida da sessão.
- [ ] Criar binding de sessão PXI por instância guest e exportar ABI C para `PXI_SetFifoRecvCallback` e `PXI_IsCallbackReady`.
- [ ] Ligar `IPCSYNC`, `IPCFIFOCNT`, `IPCFIFOSEND` e `IPCFIFORECV` ao register file guest.
- [ ] Ligar envio, drenagem da FIFO e callbacks ao dispatcher `OS_IE_FIFO_RECV`, respeitando IE/IME e sem callbacks sob lock.
- [ ] Implementar responders ARM7 somente para tags/protocolos confirmados no caminho de Platinum.
- [ ] Executar testes C/Rust e headless que provem a integração PXI dentro da ordem original de `InitSystem`/ `NitroMain`.

A documentação e o mapa de integração não significam que PXI esteja completo. O transporte, handshake e checker compartilhado existentes ainda são primitivas de serviço; ABI Nitro, registradores, IRQ FIFO e peer ARM7 permanecem pendentes.


### Subetapa 1.7 — Handshake cooperativo de OS_InitLock (06/12/2026)

Referência de comportamento Eidos reconsultada: `5a0ea3f9ba0b20afb08a9e762999dbb31b58fc45`, especialmente `docs/boot.md` e `docs/runtime.md`. O contrato e os detalhes de Platinum seguem o NitroSDK fixado em `eaae40f199c0a8827947afbc33227b6ba2f9d45c`.

- [x] Expor uma execução cooperativa, limitada por orçamento, que intercala o estado de inicialização ARM9 com o peer ARM7 host.
- [x] Reutilizar o backing compartilhado `OsSystemWork` e as operações MP/CP de `MiExMemcntRegister`.
- [x] Compor a chamada one-shot de `OS_InitArena` com o handshake da sessão, após o loader preparar a Main Arena.
- [ ] Expandir de Main Arena para os demais serviços de `OS_Init` exigidos pelo caminho Platinum.
- [x] Relatar término e esgotamento do orçamento sem deixar o host preso num spin infinito.
- [x] Executar o handshake uma vez por `GuestMemorySession`, usando o `OSSystemWork` e o `MI_EXMEMCNT` compartilhados com os acessos guest.
- [x] Encaminhar para o backing compartilhado as máscaras de lock ARM9/ARM7 e os sete lock words em `0x027FFFB0–0x027FFFF8`.
- [x] Mapear os 0x400 bytes de `OSSystemWork` na sessão guest Rust; documentado em `docs/NATIVE_BOOTSTRAP_AUDIT.md`, seção 18.21.
- [ ] Conectar acessos C volatile à mesma região e exportar o símbolo C `OS_InitLock`.
- [ ] Ligar o inicializador ao `OS_Init` compilado e demonstrar a passagem para `InitSystem` de Platinum.
- [ ] Executar `NitroMain` e comprovar um boot visual reproduzível com os dados locais do jogo.

A rotina reutiliza a sequência de locks Nitro, mas o peer ARM7 só atende o handshake de inicialização. Ela não executa firmware ARM7 nem representa o boot do jogo. Consulte o detalhamento e os limites em [docs/NATIVE_BOOTSTRAP_AUDIT.md](NATIVE_BOOTSTRAP_AUDIT.md), seção 18.18.


### Subetapa 1.8 — Entrada pública PXI_Init e diagnóstico de binding (07/12/2026)

Referência de comportamento Eidos atualizada para `main` em `0c81629e7cc720aa484e047ae3275cbe0351fdd0` (07/12/2026). O contrato NitroSDK fixado confirma que `PXI_Init` delega a `PXI_InitFifo`; o ponto que exige adaptação host continua isolado no shim de inicialização FIFO.

- [x] Exportar o símbolo C `PXI_Init(void)` na camada PXI do Arkeon e delegar a `PXI_InitFifo`, sem duplicar o handshake nem a configuração do hardware.
- [x] Fazer a fixture C entrar pelo símbolo público `PXI_Init` e manter uma chamada C direta a `PXI_InitFifo` para validar a inicialização one-shot.
- [x] Expor diagnóstico host para chamadas sem sessão ARM9 vinculada, já que a ABI Nitro retorna void e não transporta código de erro.
- [ ] Instalar automaticamente o binding da sessão em torno da closure C original chamada por `OS_Init`.
- [ ] Executar `OS_Init` na ordem original e registrar a etapa real alcançada antes de permitir `InitSystem`/ `NitroMain`.

A conclusão desta subetapa fecha somente a aresta ABI `PXI_Init → PXI_InitFifo`; não declara PXI, OS_Init ou o boot completo como concluídos.


### Subetapa 1.9 — Prefixo PXI na ordem de OS_Init (07/12/2026)

A sequência foi conferida no `libraries/os/src/os_init.c` do NitroSDK fixado. A adaptação segue o mesmo princípio organizacional do Eidos: código compatível permanece separado dos shims host que coordenam sessões e hardware.

- [x] Executar `PXI_Init` depois de `OS_InitArena` e antes do handshake `OS_InitLock`.
- [x] Vincular os símbolos C PXI à sessão ARM9 apenas durante a chamada síncrona de inicialização.
- [x] Validar por sessão a inicialização dos endpoints ARM9/ARM7 e o término do handshake IPCSYNC em zero.
- [x] Testar a entrada através da fixture C/Rust e confirmar que o binding temporário é removido sem perder o estado da sessão.
- [ ] Manter binding PXI persistente durante a execução do código C original e o despacho de IRQs ao longo dos frames.
- [ ] Implementar as etapas restantes de `OS_Init`: ArenaEx, IRQ table, stack checker, exceções, MI, VAlarm, VRAM, threads e serviços.
- [ ] Ligar `OS_Init`/`InitSystem`/`NitroMain` ao executável nativo de Platinum e comprovar boot visual reproduzível.

O helper continua sendo um prefixo host verificável, não uma implementação completa de `OS_Init` nem um boot jogável.


### Subetapa 1.10 — Preservar o handler PXI durante OS_InitIrqTable (07/12/2026)

Contrato conferido em `libraries/os/src/os_interrupt.c` e `os_irqTable.c` do NitroSDK fixado (`eaae40f199c0a8827947afbc33227b6ba2f9d45c`): no ARM9, `OS_InitIrqTable` prepara a fila de espera por IRQ e não limpa `OS_IRQTable`.

- [x] Corrigir o shim host para preservar handlers registrados antes de `OS_InitIrqTable`.
- [x] Preservar solicitações IF, máscara IE/IME e contador VBlank do ARM9 nessa função.
- [x] Adicionar regressão C/Rust/Rust para garantir que o handler IRQ18 instalado por PXI sobreviva à inicialização da tabela.
- [ ] Ligar o restante da sequência OS_Init após OS_InitLock, começando por `OS_InitArenaEx` e a fila de espera IRQ associada ao scheduler.
- [ ] Manter o binding PXI da sessão durante a execução prolongada do código original e durante o dispatcher de IRQ.


### Subetapa 1.11 — ArenaEx e IRQ table após OS_InitLock (07/12/2026)

- [x] Executar `OS_InitArenaEx` após o handshake `OS_InitLock`.
- [x] Executar `OS_InitIrqTable` na posição confirmada pelo NitroSDK.
- [x] Verificar que o handler IRQ18 registrado em `PXI_Init` continua disponível após `OS_InitIrqTable`.
- [ ] Implementar a etapa de stack checker, exceções e MI antes de VAlarm, segundo a sequência SDK.
- [ ] Conectar VAlarm/VRAM/threads e os serviços restantes sem pular a ordem original.
- [ ] Manter o binding PXI pelo ciclo de vida do código C original e do dispatcher IRQ.


### Subetapa 1.12 — Reconstrução DTCM e stacks Platinum (07/12/2026)

A medição de bootstrap agora reconstrói Main Arena e DTCM a partir da mesma expansão da imagem ARM9. O layout DTCM usa as seções copy/autoload reais, incluindo BSS, e rejeita conteúdo que invada as stacks de sistema/IRQ.

- [x] Confirmar no `main.lsf.in` fixado de Platinum `Autoload DTCM Address 0x027E0000` e `StackSize 0 2048`.
- [x] Confirmar no NitroSDK fixado DTCM de 16 KiB, stack SVC/reservada, e stack IRQ terminando em `HW_DTCM_SVC_STACK`.
- [x] Confirmar que Platinum não define `IrqStackSize`; o `makelcf` fixado aplica `DEFAULT_IRQSTACKSIZE = 0x800`.
- [x] Derivar o intervalo IRQ `0x027E3780..0x027E3F80` e o system stack `0x027E2F80..0x027E3780`.
- [x] Validar autoload DTCM e BSS contra o começo da system stack.
- [x] Materializar o backing DTCM da imagem ARM9 e instalá-lo em uma região guest de 16 KiB no endereço DS correto para o diagnóstico.
- [x] Implementar os marcadores de `OS_SetIrqStackChecker` depois da instalação do DTCM na sessão de diagnóstico.
- [ ] Compor `OS_InitException`, `MI_Init` e `OS_InitVAlarm` seguindo as dependências reais de CPU, WRAM, DMA e VCount.


### Subetapa 1.15 — Exercitar a instalação DTCM pelo aplicativo (07/12/2026)

- [x] Integrar `install_dtcm` ao comando de diagnóstico `--prepare-main-arena`.
- [x] Criar sessão guest limitada a 16 KiB e instalar o backing no endereço ARM9 fixo.
- [x] Validar leituras guest nas duas extremidades da janela DTCM.
- [ ] Reutilizar a sessão persistente do runtime no fluxo de lançamento real, em vez da sessão temporária de diagnóstico.
- [ ] Executar stack checker IRQ depois de a instalação estar integrada ao boot persistente.


### Subetapa 1.16 — Pré-condição DTCM para o prefixo OS_Init (07/12/2026)

- [x] Bloquear o prefixo host se a janela DTCM ARM9 completa não estiver mapeada.
- [x] Adicionar teste que confirma rejeição sem DTCM antes de inicializar estado global de OS.
- [x] Adicionar `--prepare-os-init` para instalar DTCM e executar o prefixo host atual em uma sessão de diagnóstico.
- [ ] Ligar a mesma ordem ao runner persistente do jogo e manter a sessão viva para os frames/callbacks.
- [ ] Executar as etapas seguintes de OS_Init conforme o SDK, sem declarar NitroMain ativo antes da execução real.

### Subetapa 1.17 — Checker ARM9 da pilha IRQ e ABI Nitro C (07/12/2026)

- [x] Gravar os marcadores superior/inferior originais do NitroSDK na pilha IRQ ARM9 de Platinum.
- [x] Reproduzir os quatro estados de `OSStackStatus` e a ordem de prioridade de `OS_GetIrqStackStatus`.
- [x] Implementar marcador de aviso intermediário com configuração isolada por `GuestMemorySession`.
- [x] Validar offset não zero, alinhamento de quatro bytes, limite estrito inferior a `0x800` e isolamento entre sessões.
- [x] Exportar `OS_SetIrqStackChecker`, `OS_SetIrqStackWarningOffset` e `OS_GetIrqStackStatus` com os nomes C do NitroSDK.
- [x] Vincular a API C à sessão guest por guarda thread-local, com duração limitada ao borrow e sem singleton global de cartucho.
- [x] Testar uma fixture C chamando os três símbolos exportados e validar os códigos de status Nitro `0/1/2/3`.
- [x] Fazer o prefixo host chamar o checker pelo binding C após `OS_InitIrqTable`.
- [ ] Usar a sessão persistente do runtime para DTCM, checker e callbacks de jogo.
- [ ] Implementar `OS_InitException` e `MI_Init` a partir dos contratos NitroSDK antes de VAlarm/VRAM.

A validação cobre o prefixo host na sessão temporária de `--prepare-os-init`; não comprova ainda execução completa de `OS_Init`, `InitSystem`, `NitroMain` ou gameplay.


### Subetapa 1.18 — Fundamentos One Screen e Battle Remaster (07/12/2026)

- [x] Introduzir resolução de cena explícita com Dual Screen, One Screen Remaster e fallback quando uma cena não possui receita.
- [x] Separar origem lógica do motor principal da posição física TOP/BOTTOM, pois Platinum pode trocar o roteamento com GX_SetDispSelect.
- [x] Modelar a geometria de HUD/controles de batalha Single e Double, golpes, alvos, mensagens e hit regions sem alterar BattleContext.
- [x] Criar catálogo de câmeras por cabeçalho de mapa/formação com validação de âncora e pose; manter vazio até calibrar dados reais.
- [x] Registrar proveniência, limites e testes em docs/ONE_SCREEN_BATTLE_REMASTER.md.
- [x] Adicionar compositor RGBA genérico com fontes independentes, recorte, nearest-neighbour, opacidade e alpha source-over em arkeon-renderer::unified_present.
- [x] Converter SceneRecipe em LayerBlit para os buffers main engine reais e a camada RGBA do overlay.
- [x] Integrar Hardware2dHostSession::render_unified/render_unified_and_submit ao caminho de apresentação WGPU, preservando o Dual Screen como fallback.
- [x] Consumir ApplicationSettings.screen.presentation/orientation/gap/swap em render_configured, validando as preferências antes de aplicá-las ao host.
- [ ] Conectar render_configured ao futuro loop de janela/jogo e à tela de opções do aplicativo; o app atual ainda é CLI de diagnóstico.
- [x] Renderizar o esqueleto de HUD de batalha (comandos, slots genéricos de golpe/alvo, painéis e retorno modal) em RGBA transparente.
- [x] Expor battle_action_at para converter coordenadas lógicas 640×360 em ações semânticas.
- [x] Converter coordenadas de janela pela Viewport e mapear Fight/Bag/Pokemon/Run e quatro slots de golpe para pontos verificados do touch panel original de Platinum.
- [x] Atualizar apenas o stylus pendente em GuestMemorySession, preservando botões/tampa e deixando publicação/amostragem para o ciclo normal.
- [ ] Ligar eventos reais de ponteiro da janela e o ciclo GameRuntime/VBlank/Touch Panel ARM7 ao helper de stylus.
- [ ] Detectar Field/Battle e página de menu a partir do estado/process stack real de Platinum.
- [ ] Validar a leitura desses pontos pelo BattleSystem_MenuInput/BattleSubscreen numa sessão real, inclusive o toque de confirmação.
- [ ] Substituir os painéis/slots genéricos por nomes, HP, golpes, alvos e mensagens vindos do BattleSystem.
- [x] Aceitar framebuffer BG0 3D pré-rasterizado (256×192) e compô-lo no main engine com prioridades reais de BG1–BG3/OBJ.
- [x] Conectar a FIFO GX guest/MMIO ao assembler e ao executor Eidos no host de frame, incluindo readback GX e `SWAP_BUFFERS`; o teste sintético comprova amostragem de textura escrita pela sessão guest em VRAM LCDC.
- [ ] Alimentar esse caminho com comandos e recursos produzidos pela execução nativa de Platinum e validar o BG0 3D em batalhas reais; o bootstrap ainda não executa `NitroMain`.
- [ ] Capturar posição mundial do jogador antes da transição para a batalha e calibrar câmeras em mapas reais.
- [ ] Criar receitas restantes para Pokétch, Bolsa, equipe, Pokédex, diálogos, transições e overlays.
- [ ] Validar capturas visuais e touch em batalhas Single e Double no runtime real.

A composição host está integrada para os buffers 2D atualmente renderizados e o HUD geométrico. One Screen/Battle Remaster ainda não equivalem a uma partida jogável: falta detectar o estado real, ligar dados/ações de batalha, integrar BG0 3D e calibrar câmeras por mapa.

### Subetapa 1.19 — ABI host de MI_Init (08/12/2026)

- [x] Conferir `MI_Init`, `MI_SetWramBank` e `MI_StopDma` contra a revisão NitroSDK fixada e medir os campos WRAMCNT/DMA0CNT.
- [x] Implementar backing MMIO de registradores DMA com estado independente para ARM9 e ARM7.
- [x] Ligar leituras/escritas DMA da GuestMemorySession ao backing e rejeitar acessos fora da janela suportada.
- [x] Exportar `MI_SetWramBank` e `MI_GetWramBank` com binding de sessão e cobrir os modos WRAM 0–3 pela ABI C.
- [x] Exportar `MI_Init` com binding de sessão; atribuir WRAM ao ARM7, parar DMA0 e restaurar o estado de IRQ.
- [x] Expor uma etapa independente `initialize_platinum_mi_after_exception` com readback dos registradores.
- [x] Cobrir máscara, preservação de bits, isolamento entre endpoints, bindings aninhados e falha sem sessão em testes.
- [ ] Implementar a adaptação host de `OS_InitException`; só então chamar a composição pós-exceção `initialize_platinum_post_exception_services` a partir do runner persistente.
- [ ] Implementar execução de transferências DMA e seus requisitos de barramento/IRQ antes de declarar DMA completo.

A etapa MI está implementada e testável como serviço host independente. Ela ainda não está conectada ao prefixo de OS_Init, deliberadamente, porque a etapa anterior (`OS_InitException`) ainda não foi fechada. Ver [NATIVE_BOOTSTRAP_AUDIT.md](NATIVE_BOOTSTRAP_AUDIT.md), seção 18.22.

### Subetapa 1.20 — OSi_InitVramExclusive e ownership A–I (08/12/2026)

- [x] Conferir `OSi_InitVramExclusive`, `OSi_TryLockVram`, `OSi_UnlockVram` e máscaras A–I no NitroSDK fixado.
- [x] Implementar bitmap de exclusividade e nove lock IDs por sessão guest.
- [x] Reproduzir aquisição all-or-nothing, reaquisição pelo mesmo lock ID e liberação apenas pelo proprietário.
- [x] Exportar a ABI C Nitro `OSi_InitVramExclusive`, `OSi_TryLockVram` e `OSi_UnlockVram`.
- [x] Adicionar fixture C que chama os símbolos exportados e cobre conflito, reaquisição e liberação seletiva.
- [x] Adicionar etapa host `initialize_platinum_vram_exclusive` com readback do bitmap.
- [x] Implementar o prefixo one-shot de `OS_InitVAlarm`, `OS_IsVAlarmAvailable` e a desabilitação inicial de `OS_IE_V_COUNT`.
- [x] Compor `MI_Init → OS_InitVAlarm → OSi_InitVramExclusive` em `initialize_platinum_post_exception_services`, com validação de ordem.
- [ ] Implementar fila/callbacks de VAlarm, compare de scanline e avanço por VCount real.
- [ ] Integrar as operações de lock com o ciclo de vida do renderer e chamadas de Platinum que usam VRAM exclusiva.

A inicialização one-shot VAlarm e a sequência pós-exceção estão implementadas em isolamento. O scheduler de VAlarm por scanline/VCount e a ligação dessa composição ao `OS_Init` persistente continuam pendentes; ver seção 18.24.
### Subetapa 1.21 — Sequência de serviços Nitro pós-exceção (08/12/2026)

- [x] Implementar `VAlarmInitState` por sessão com disponibilidade one-shot, frame count e último VCount.
- [x] Exportar `OS_InitVAlarm` e `OS_IsVAlarmAvailable` pela ABI C Nitro com binding por sessão.
- [x] Adicionar `OS_IE_V_COUNT` (`1 << 2`) e desabilitar esse IRQ somente na primeira chamada de inicialização.
- [x] Criar fixture C para exercitar a disponibilidade, a máscara V_COUNT e a idempotência de `OS_InitVAlarm`.
- [x] Expor `initialize_platinum_v_alarm` com verificação de readback.
- [x] Expor `initialize_platinum_post_exception_services`, encadeando MI_Init, VAlarm e VRAM-exclusive na ordem Nitro.
- [ ] Implementar o scheduler VAlarm completo: filas de `OSVAlarm`, período/delay, cancelamento, comparação de linhas e callbacks.
- [ ] Produzir eventos VCount reais no ciclo de apresentação; VBlank por frame não basta.
- [ ] Implementar `OS_InitException` e invocar a composição pós-exceção na inicialização persistente do jogo.

A sequência pós-exceção é um serviço host verificável, mas ainda não é executada pelo `OS_Init` do jogo. O prefixo `OS_InitThread` inicializa apenas launcher/idle no scheduler host; não oferece ainda `OSThread` C nem o worker GDS. Sem o handler de exceção e o scheduler de VCount, não há comprovação de `InitSystem`, `NitroMain` ou gameplay.
### Subetapa 1.22 — Shared WRAM e mudança de proprietário por WRAMCNT (08/12/2026)

- [x] Conferir modos 0/1/2/3 de WRAMCNT no NitroSDK ARM9 e a janela guest de 32 KiB em `0x037F8000`.
- [x] Criar um único backing físico de 32 KiB compartilhado entre ARM9 e ARM7.
- [x] Implementar as duas metades de 16 KiB com atribuição oposta nos modos divididos e o espelhamento da janela guest.
- [x] Encaminhar leituras/escritas guest e resolução de ponteiros para o mesmo backing, conforme WRAMCNT.
- [x] Rejeitar resolução de ponteiro não contígua que cruza o limite do espelho de 16 KiB.
- [x] Adicionar testes para visibilidade por processador nos quatro modos e preservação de bytes ao alternar o proprietário.
- [x] Estender o teste de `MI_Init` para comprovar que os bytes escritos antes da chamada passam a ser lidos pelo ARM7 depois de `MI_WRAM_ARM7_ALL`.
- [x] Exportar `MI_SetWramBank` e `MI_GetWramBank` pela ABI C e testar os modos 0–3 em uma fixture C.
- [ ] Implementar WRAM privada ARM7, buffers reservados e demais regiões do mapa de memória antes de declarar o mapa completo.
- [ ] Implementar transferências DMA, arbitragem de barramento e IRQ de conclusão; o backing atual ainda cobre somente registradores e `MI_StopDma(0)`.

A Shared WRAM agora muda de proprietário de verdade quando WRAMCNT é escrito; não é apenas um registrador armazenado. Ver seção 18.25. O estado de validação foi atualizado nas subetapas posteriores.
### Subetapa 1.23 — Prefixo de inicialização Nitro OS_InitThread (08/12/2026)

- [x] Guardar o runtime de threads por `GuestMemorySession`.
- [x] Exportar `OS_InitThread` e `OS_IsThreadAvailable` com binding C/Rust por sessão.
- [x] Inicializar launcher ID 0/prioridade 16/Running e idle ID 1/prioridade 32/Ready.
- [x] Corrigir a numeração para que a primeira thread de usuário receba ID 2.
- [x] Adicionar fixture C para disponibilidade antes/depois e inicialização one-shot.
- [x] Adicionar `initialize_platinum_os_thread_host` e anexar a etapa à sequência pós-exceção depois de `OSi_InitVramExclusive`.
- [x] Implementar os tipos C host-native `OSThread`/`OSThreadQueue`/`OSThreadInfo` e medir ABI/layout no compilador C para host x64.
- [x] Inicializar os registros estáticos C launcher/idle e `OSi_ThreadInfo` dentro de `OS_InitThread`; limpar os três objetos no reset de máquina.
- [ ] Reservar `OSThreadInfoWire` em memória guest e publicar seu endereço em `OSSystemWork.threadinfo_mainp`.
- [ ] Criar registry/lifetime que associe `OSThread*` nativo de usuário a `OsThreadId` e sincronize `OSi_ThreadInfo.current` com o token.
- [ ] Implementar `OS_CreateThread`/`OS_WakeupThreadDirect` para o único callsite GDS de Platinum usando o run-token cooperativo.
- [x] Implementar `OS_Sleep` temporizado por ticks DS, devolvendo o run-token durante a espera.
- [x] Exportar `OS_YieldThread`, `OS_RescheduleThread`, `OS_DisableScheduler` e `OS_EnableScheduler` com validação do binding/token Nitro e fixtures C.
- [ ] Ligar o idle halt pump ao proprietário da sessão PC interativa antes de iniciar a execução contínua do jogo.

O scheduler host exporta yield, reagendamento, bloqueio aninhado e sleep temporizado. Em 21/12/2026, a ABI C host-native foi medida e `OS_InitThread` passou a inicializar `OSi_ThreadInfo` com os registros launcher/idle, que também são limpos no reset de máquina. A ABI de threads de usuário e o worker GDS permanecem bloqueados pelo registry/lifetime de `OSThread*`, sincronização do `current`, criação/wakeup/saída e filas C; ver seção 18.43 de `NATIVE_BOOTSTRAP_AUDIT.md`.

A validação do commit de código `7f746ecc70ac` passou nos quatro jobs: Linux (formatação, testes, SaveTable, ABI C/Rust, Clippy e ícone), Windows (os mesmos checks), compilação SDL3/OpenGL e compilação cruzada do runtime/ABI Android ARM64. Execução: https://github.com/CarlosCosta07-s/Arkeon/actions/runs/48145208671. Isso valida o prefixo e os testes automatizados, não o boot de Platinum.

### Subetapa 1.24 — Geometry Engine 3D Eidos no host Platinum (09/12/2026)

Esta etapa conecta o consumidor da FIFO GX guest ao núcleo 3D nativo do Eidos. A sessão Rust do Arkeon continua responsável pela memória guest, pelo assembler da FIFO e pelo ciclo host; o bridge C fornece ao `hw3d.c` os registradores de I/O e as vistas temporárias de textura/paleta.

- [x] Compilar `engine/g3d/hw3d.c` no alvo isolado `arkeon-eidos-native`, preservando os avisos de licença e a separação de código específico de Black/White.
- [x] Integrar `EidosHardware3dSession` a `GxGeometryHostSession` e encaminhar comandos GX montados pela FIFO aos ports diretos do Eidos.
- [x] Vincular I/O guest, TextureData e TexturePalette; aplicar controle de display/power e publicar o framebuffer Eidos no `SWAP_BUFFERS`.
- [x] Publicar resultados de GXSTAT, RAM_COUNT, POS/VEC_TEST e matrizes de clip/vector no espaço MMIO guest.
- [x] Expor diagnósticos do frame 3D: contagens de primitivas/rasterização, rejeições, lookups de textura e dados de diagnóstico de primeiro estado.
- [x] Testar a passagem de textura escrita via VRAM LCDC até o pixel final do framebuffer, incluindo o valor correto de CLEAR_DEPTH no cenário de teste.
- [x] Resolver os dois diagnósticos do Clippy: agrupar os empréstimos do executor em `GxDrainContext` e encerrar o estado 2D pelo escopo lexical, sem `drop` explícito.
- [x] Reutilizar o snapshot VRAM e os buffers de I/O, TextureData e TexturePalette entre drenagens GX; os buffers são atualizados in-place e não criam novos `Vec` por drain.
- [ ] Medir o custo das cópias de VRAM/snapshots e do rasterizador por frame; a otimização atual remove alocações recorrentes, mas mantém cópias para preservar coerência da memória guest.
- [ ] Completar a semântica de FIFO/PIPE, timing, busy/IRQ e estados GX ainda não cobertos; o núcleo host não é cycle-accurate e recursos como shadow polygons permanecem sem suporte comprovado.
- [ ] Ligar a execução de código Platinum que produz comandos GX ao caminho integrado. Sem execução real de ARM9/NitroMain, o caminho atual é exercitado por fixtures e chamadas sintéticas, não por gameplay.
- [ ] Validar modelos, materiais, câmeras, transparência e cenas com recursos reais de Platinum, sem incluir ROM ou assets no repositório.

A execução [GitHub Actions #48304072193](https://github.com/CarlosCosta07-s/Arkeon/actions/runs/48304072193), para o commit `9d2ab3c600bf26033e15ed0486befa25c3d032ce108090f3769c3032e640053e`, passou integralmente nos quatro jobs: Linux, Windows, SDL3/OpenGL e Android arm64. Linux/Windows passaram formatação, testes do workspace (incluindo os novos testes de reutilização), SaveTable, ABI C/Rust, Clippy e verificação do ícone; Android arm64 concluiu a compilação cruzada do runtime/ABI. O teste de textura/VRAM e os testes de estabilidade dos buffers não substituem uma inicialização de Platinum nem uma validação de gameplay.

### Subetapa 1.25 — ABI Nitro de arquivos e entrada host Platinum (09/12/2026)

Esta etapa fecha duas fronteiras chamadas diretamente por unidades originais de Platinum. O trabalho usa os serviços próprios do Arkeon e os contratos wire Nitro; não adiciona um núcleo ARM nem traz lógica de Black/White do Eidos.

- [x] Exportar FS_InitFile, FS_OpenFile, FS_ReadFile e FS_CloseFile na ABI C do host.
- [x] Ligar essas chamadas ao NitroFsFileRuntime e ao registry NitroFsFileRegistry já existentes, preservando o estado wire de FSFile.
- [x] Validar abertura, leitura curta no EOF e fechamento por uma fixture C/Rust com ROM sintética.
- [x] Implementar PAD_DetectFold e PAD_Read sobre um snapshot de entrada host.
- [x] Implementar TP_Init, TP_GetUserInfo (sem calibração persistida, para usar o fallback original de Platinum), TP_SetCalibrateParam, TP_RequestRawSampling, TP_GetLatestRawPointInAuto e TP_GetCalibratedPoint.
- [x] Publicar o estado normalizado do mapper Winit/WGPU no mesmo contrato Nitro; SDL3 também publica seu snapshot ao fazer polling.
- [ ] Completar as demais operações FSFile/FSArchive exigidas pelo inventário de callsites, incluindo seek, fast/direct e variantes assíncronas quando chamadas pelo jogo.
- [ ] Integrar os serviços de entrada à sessão persistente do loop NitroMain; os adaptadores estão disponíveis, mas NitroMain ainda não é executado.
- [ ] Confirmar as exportações e a ABI C/Rust nas matrizes Windows/Linux/Android após a CI desta alteração.

A amostra de touchscreen host já chega calibrada e normalizada em 256×192; o adaptador não reaplica a calibração analógica do hardware. TP_RequestRawSampling escreve a amostra mais recente e retorna FALSE, encerrando o polling síncrono do SDK sem spinning. Isso fecha a API de input usada por system.c, mas não representa ainda o ciclo completo de amostragem ARM7 nem comprova gameplay.

A nova ABI de FSFile é síncrona e ROM-only para os callsites integrados nesta etapa. Escrita em arquivo, operações por archive arbitrário, fila assíncrona e DMA real permanecem fora do escopo. A aprovação da compilação do host e dos testes ainda depende da execução dos workflows gerados por estes commits.

### Subetapa 1.27 — Prova C da ABI NitroFS principal (17/12/2026)

Esta subetapa acrescenta um chamador C independente para os exports NitroFS que já existem no engine. A fixture não usa ROM, save ou conteúdo extraído: ela monta em Rust um cartucho NDS sintético mínimo, vincula um `NitroFsRuntime` e deixa o C chamar diretamente a ABI exportada.

- [x] Compilar `crates/ffi-probe/src/nitro_fs_abi_probe.c` como fixture C11 no crate `arkeon-ffi-probe`.
- [x] Chamar pelo C `FS_Init`, `FS_IsAvailable`, `FS_GetTableSize`, `FS_LoadTable`, `FS_InitFile`, `FS_OpenFile`, `FS_ReadFile`, `FS_SeekFile` e `FS_CloseFile`.
- [x] Verificar a ordem de inicialização, FAT/FNT carregadas, leitura dos bytes sintéticos `DATA`, seek e leitura `AT`, e fechamento do handle.
- [ ] Confirmar formatação, compilação e execução do novo teste na CI Linux e Windows; não marcar a prova como aprovada até a conclusão dos jobs.
- [ ] Depois da prova, expandir somente as funções NitroFS adicionais comprovadamente chamadas pelo fluxo `game_opening` e validar o ABI com a revisão NitroSDK fixada.

O binding da fixture dura somente durante a chamada C e é liberado antes das verificações Rust posteriores. O runner `run_platinum_init_system` já mantém o mesmo tipo de binding enquanto chama `InitSystem` original. O novo teste verifica a fronteira C e o runtime NitroFS sobre dados sintéticos; não executa `NitroMain`, não testa a tabela FAT/FNT dentro da Main Arena real de uma sessão de jogo e não comprova a abertura/título.

### Subetapa 1.26 — Execução das rotinas originais InitVRAM e input (09/12/2026)

Esta etapa estende o caminho depois de InitSystem sem substituir as funções de Pokémon Platinum por simulações. Os probes C expõem os endereços reais de InitVRAM e InitKeypadAndTouchpad; o runner Rust os chama sob um único binding ARM9 compartilhado por DS address, GX LCDC, OS e MI.

- [x] Unificar os serviços de endereço guest, GX LCDC e bootstrap OS/MI no mesmo guard ARM9, evitando duas sessões/bindings concorrentes para o mesmo GuestMemorySession.
- [x] Ligar as primitivas MI genéricas derivadas do Eidos ao callback de tradução de ponteiros DS do Arkeon; ponteiros host continuam sem alteração.
- [x] Preservar o alinhamento do endereço guest e permitir backings host byte-aligned, pois as rotinas MI selecionadas usam acessos little-endian byte a byte.
- [x] Corrigir a assinatura de MI_CpuFillFast para o valor de 32 bits do contrato Nitro; InitVRAM preenche OAM com a palavra 0x000000C0, não com repetição do byte 0xC0.
- [x] Expor probes para InitVRAM e InitKeypadAndTouchpad no objeto C original e adicionar run_platinum_post_init.
- [x] Adicionar teste integrado que prepara backings VRAM/palette/OAM com um padrão e chama as duas rotinas upstream, verificando o resultado e os contadores de falha.
- [x] Aprovar formatação, compilação, testes integrados, ABI C/Rust e Clippy no Linux e Windows; build SDL3/OpenGL também aprovado na execução #48431427046.
- [x] Integrar a chamada de InitVRAM e InitKeypadAndTouchpad ao diagnóstico `--run-init-system`, imediatamente depois do InitSystem original.
- [ ] Integrar o mesmo estágio ao runtime persistente que manterá a sessão durante NitroMain e o loop de frames.
- [ ] Validar o primeiro frame e a tela inicial com uma imagem ARM9 e um cartucho Platinum legítimos no ambiente do usuário.

O tradutor MI só converte valores de ponteiro dentro das janelas DS guest conhecidas (0x02xxxxxx–0x07xxxxxx) quando existe binding de sessão. O callback resolve o intervalo por meio dos backings especializados de VRAM LCDC, palette/OAM ou memória comum; nenhuma rotina C recebe um ponteiro host fabricado para um intervalo não mapeado. Os testes sem ROM verificam as rotinas originais de hardware e os adaptadores host, não o boot completo do jogo.

### Subetapa 1.27 — Serviços PM e RTC do prefixo NitroMain (10/12/2026)

Esta etapa liga o início de NitroMain aos responders ARM7 já existentes no Arkeon. Não cria outro relógio nem duplica o dispositivo de energia: a consulta usa a FIFO PXI tag 8 (PM) e a leitura RTC usa a FIFO tag 5, atualizando os registradores compartilhados da sessão.

- [x] Configurar o dispositivo RTC por sessão antes de PXI_InitFifo, preservando um relógio/offset fornecido pelo frontend; o diagnóstico sem configuração usa UTC como fallback explícito.
- [x] Expor a leitura dos registradores RTC do OSSystemWork ao serviço PXI da sessão.
- [x] Implementar a ponte C RTC_Init / RTC_GetDateTimeAsync / RTC_ConvertDateTimeToSecond usando a resposta do responder ARM7 e os registradores BCD DS.
- [x] Importar o ciclo de vida/cache C de RTC de Platinum em uma unidade host isolada, evitando incluir inlines de campo/overlays e suas dependências gráficas não disponíveis nesta etapa.
- [x] Exportar PM_GetBackLight pela ABI C e disponibilizar consulta Rust segura do estado das duas telas.
- [x] Estender o diagnóstico `--run-init-system` para executar a consulta PM e o InitRTC C original depois das rotinas VRAM/input.
- [ ] Aprovar os testes RTC/PM, ABI C/Rust e Clippy nas matrizes Linux/Windows/Android.
- [ ] Obter o deslocamento UTC local real do adaptador Winit/SDL3; o fallback atual do diagnóstico é UTC (offset zero), não o fuso local do usuário.
- [ ] Promover essa sequência do diagnóstico CLI para o runtime persistente antes de InitApplication/NitroMain.

O teste RTC usa hora fixa para validar a ida/volta PXI, os registradores BCD e o cache C original. Isso não comprova ainda um relógio local correto em todos os hosts, execução assíncrona real do RTC ou atualização por VBlank dentro do loop do jogo.

### Subetapa 1.28 — Estado de cena e ABI GX original antes de InitRTC (10/12/2026)

O corpo original de `sub_0202419C` limpa o estado estático usado pelo pedido de troca de buffers. A integração foi ampliada: `G3_ResetG3X` e `G3_RequestSwapBuffers/sub_020241CC` agora passam pelas APIs GX do Arkeon; o reset registra o acknowledge da pilha de matrizes e restaura a cauda de registradores Nitro antes do comando `SWAP_BUFFERS`. O consumidor `GxGeometryHostSession` encaminha o reset e a troca ao núcleo 3D do Eidos.

- [x] Importar o corpo original de sub_0202419C e adicionar um probe estreito para o estado pendente.
- [x] Compilar a unidade C com a biblioteca Platinum host.
- [x] Executar sub_0202419C no diagnóstico entre PM_GetBackLight e InitRTC e falhar se o estado continuar pendente.
- [x] Exportar `G3X_Reset` na ABI host, validar GXSTAT.BUSY/W1C e registrar o reset da pilha de matrizes na sessão guest.
- [x] Restaurar POLYGON_ATTR, TEXIMAGE_PARAM e TEXPLTT_BASE pela FIFO antes de uma troca de buffers subsequente.
- [x] Exportar `G3_SwapBuffers`, validar os enums Nitro e enfileirar o opcode `SWAP_BUFFERS` com os parâmetros de ordenação/buffer.
- [x] Exercitar as rotinas C originais de estado de cena/reset/swap e consumir as quatro entradas esperadas pelo caminho Eidos em uma sessão guest sintética.
- [ ] Aprovar novamente formatação, compilação, testes, ABI C/Rust, Clippy e cross-compile Android após corrigir os módulos de teste.
- [ ] Ligar a chamada de reset/swap ao ciclo real de cena e VBlank de Platinum; o teste atual usa memória sintética e não comprova gameplay.
- [ ] Executar NitroMain até InitApplication, fontes e SaveData_Init; esse estágio ainda não inicia overlays nem o loop de frames.

O teste de integração confirma a ordem reset → restauração de registradores → `SWAP_BUFFERS` → consumo pelo Eidos. Ele não valida ainda uma cena carregada de uma ROM real, temporização ciclo a ciclo, troca física em VBlank nem um primeiro frame de gameplay.


### Subetapa 1.29 — Contrato wire ARM9 de OSThread e OSThreadInfo (10/12/2026)

O NitroSDK fixado em ntrtwl/NitroSDK na revisão eaae40f199c0a8827947afbc33227b6ba2f9d45c declara SDK_VERSION_MAJOR = 4; portanto, SDK_THREAD_INFINITY está ativo. O layout precisa usar endereços guest de 32 bits, não ponteiros nativos do host. No wire Nitro ARM9, o CPContext ocupa 0x1C bytes e o OSContext 0x64 bytes, com alinhamento de palavra de 4 bytes; usar `u64` host com alinhamento de 8 bytes desloca incorretamente `OSThread.state`.

- [x] Definir os tipos wire Rust OsCpContextWire, OsContextWire, OsThreadWire, OsThreadInfoWire, OsThreadLinkWire, OsThreadQueueWire e OsMutexQueueWire, com ponteiros guest como u32.
- [x] Medir o contrato wire guest com fixture C11 e Rust: CPContext = 28/4, OSContext = 100/4, OSThread = 192/4 e OSThreadInfo = 16/4 (tamanho/alinhamento).
- [x] Adicionar fixture C11 com assertions e comparação de 56 valores sizeof/_Alignof/offsetof contra Rust.
- [ ] Reservar e manter um OSThreadInfoWire em endereço guest real e publicar esse endereço no campo OSSystemWork.thread_info_mainp da sessão.
- [ ] Implementar OS_CreateThread e OS_WakeupThreadDirect sobre a sessão, associando o endereço guest de OSThread ao OsThreadHostTask e preservando o ciclo de vida.
- [ ] Implementar a inicialização segura dos campos de stack guest (limites, canários e limpeza) sem confundir a stack ARM9 com a stack nativa do worker host.
- [ ] Implementar o retorno/encerramento da thread por ABI e recolher o worker somente depois do estado Nitro Terminated.
- [ ] Exercitar o único callsite Platinum do worker GDS (OS_CreateThread → OS_WakeupThreadDirect → OS_Sleep) numa sessão persistente com VBlank/IRQ, antes de habilitar esse caminho em NitroMain.

O wire mede o layout guest de 32 bits, não a estrutura C nativa usada por código Platinum compilado para host x64. Ele não implementa troca de contexto ARM nem a ABI das funções de criação/wakeup. O scheduler host transfere o token cooperativamente entre workers; a stack nativa do SO continua distinta da stack guest de 0x800 bytes fornecida pelo GDS.



### Subetapa 1.30 — Tradução reversa de ponteiros host para endereços guest (10/12/2026)

A ABI OS_CreateThread recebe ponteiros C que já passaram pela tradução guest→host. Antes de registrar OSThread ou stack, o Arkeon precisa provar que o ponteiro pertence a uma região viva da sessão e que todo o acesso cabe nessa região. Foi adicionada a tradução inversa no mapa de memória:

- [x] Resolver ponteiro host → guest somente dentro de uma região guest atualmente mapeada.
- [x] Validar tamanho integral do acesso, alinhamento e limites de 32 bits.
- [x] Rejeitar ponteiros nulos, externos, desalinhados, fora da região e acessos que cruzem o limite.
- [x] Aceitar regiões emprestadas e próprias sem desreferenciar o ponteiro fornecido.
- [x] Cobrir ida e volta guest→host→guest e rejeição de intervalos inválidos com testes unitários.
- [ ] Integrar a validação dos argumentos OSThread* e stack ao futuro dispatcher C de OS_CreateThread.
- [ ] Manter a sessão guest e os backings vivos durante a execução do worker; a tradução não resolve lifetime nem sincronização.

A API converte endereços numéricos e não torna o ponteiro seguro por si só. O chamador continua responsável por obter o run-token, impedir acesso Rust concorrente e não usar o endereço depois do teardown. Ela não implementa OS_CreateThread nem inicia GDS.


### Subetapa 1.31 — Orquestração host de OS_Init chamada pelo InitSystem original (10/12/2026)

O símbolo `OS_Init` exportado pelo Arkeon agora coordena as etapas host disponíveis na ordem Nitro, e o runner chama o `InitSystem` original de Platinum na mesma sessão guest/NitroFS. Isso fecha um marco de bootstrap de serviços, não a inicialização de uma partida.

- [x] Encadear a fundação Main Arena/PXI/OS_InitLock/ArenaEx/IRQ table/checker/exception.
- [x] Encadear MI_Init, VAlarm, exclusividade VRAM e o prefixo launcher/idle de OS_InitThread.
- [x] Executar Reset, CTRDG, CARD e PM; validar peers/serviços e registrar máscara de falhas.
- [x] Chamar o InitSystem original de `system.c` sob os bindings da sessão guest e NitroFS.
- [x] Validar o retorno por FX/GX, FAT/FNT NitroFS, heaps Platinum e quatro task managers de `gSystem`.
- [x] Executar no diagnóstico as rotinas originais InitVRAM, InitKeypadAndTouchpad, estado de cena e InitRTC depois de InitSystem.
- [ ] Tornar a sessão, arenas, heaps, System e bindings parte de um runtime interativo persistente com teardown seguro.
- [ ] Ligar VBlank/IRQ real ao presenter e ao `OS_WaitIrq`; `OSi_WaitVCount0` é no-op até esse produtor existir.
- [ ] Executar SaveData_Init para saves vazios/válidos/corrompidos e iniciar a aplicação/overlay inicial sem stubs falsos.
- [ ] Compilar e executar NitroMain original até título e primeiro frame real de Platinum.

A CI cobre os contratos e testes automatizados, não executa uma ROM real. O diagnóstico `--run-init-system` termina antes de `InitApplication`, `SaveData_Init`, ApplicationManager, overlays, NitroMain e loop de frames. O critério de conclusão do port continua sendo observar o título/primeiro frame a partir de dados reais do usuário.


### Subetapa 1.32 — Ampliar inicializadores originais autocontidos da SaveTable

- [x] Isolar WiFiPlazaQuestion_Init da revisão Platinum fixada e reutilizar sua WiFiPlazaQuestion_SaveSize original, já compilada no agregador das funções de tamanho.
- [x] Isolar FieldOverworldSave_Init, que usa apenas a rotina MI_CpuClear32 existente, e validar o zero completo da página.
- [x] Declarar no shim a rotina MI_CpuFill32 que o inicializador original utiliza.
- [x] Testar o sentinel questionNumber = 0xFFFFFFFF, o restante zerado e a proteção contra escrita fora da página.
- [x] Isolar e executar `Pokedex_Init` original, incluindo `WriteBit_Deoxys`, `UpdateFormArray_Deoxys` e `InitDeoxys`; validar o magic original e os quatro slots Deoxys nas matrizes caught/seen.
- [x] Isolar e executar `RecordMixedRNG_Init` original; validar registros de 44 bytes, terminadores `CHAR_EOS` e campos restantes zerados.
- [x] Isolar e executar `Poketch_Init` original junto de `Poketch_RegisterApp` e da tabela original de seis marcadores; validar layout, Digital Watch, estado inicial e posições do mapa.
- [x] Isolar e executar GameRecords_Init original com o contador OS_GetVBlankCount e o LCRNG original; validar EncodingSeed, primeiro halfword codificado e proteção contra escrita fora da página.
- [ ] Auditar e integrar gradualmente os outros 17 inicializadores; não chamar SaveTable_Clear enquanto a cobertura integral e suas dependências não estiverem fechadas.
- [ ] Implementar o dispositivo de backup flash separado do cartão-ROM, com 4/2 Mbit, operações CARD e testes de leitura/escrita verificadas.
- [ ] Integrar SaveData_Init original para save ausente, válido, parcial e corrompido; testar o fluxo de novo jogo e persistência inicial.

Esta etapa amplia a cobertura de inicialização de páginas, mas não implementa o SaveData completo nem permite chamar NitroMain.


### Subetapa 1.33 — Modelo de memória do backup flash Nitro

- [x] Representar flash Nitro de 2 Mbit e 4 Mbit com capacidades de 256 KiB e 512 KiB.
- [x] Inicializar chips novos com bytes apagados em 0xFF e exigir imagem exata ao restaurar estado existente.
- [x] Exigir ownership para identificação, leitura, gravação, snapshot e liberação do bloqueio.
- [x] Validar integralmente endereços/tamanhos antes de escrita e conferir bytes após gravação.
- [ ] Adaptar o dispositivo a uma sessão persistente vinculada ao arquivo .sav, com commits atômicos.
- [ ] Exportar a ABI CARD de identificação, lock, leitura e escrita assíncrona/verificada com callbacks e códigos de resultado.
- [ ] Ligar SaveData_CardBackupType, SaveData_CardLoad e o fluxo SaveData_Init original.

O modelo é host-memory apenas. Não simula latência, comandos de hardware, desgaste/erase sectors, nem persistência em disco; não é ainda um backend CARD funcional.



### Subetapa 1.34 — Persistência da memória backup flash em .sav

- [x] Adicionar criação condicional atômica de arquivo somente quando ausente.
- [x] Abrir .sav de 2/4 Mbit com tamanho físico exato ou criar chip apagado em memória.
- [x] Persistir a imagem flash completa por substituição atômica.
- [x] Impedir overwrites de sessões antigas por comparação de snapshot e CAS no arquivo.
- [x] Testar criação inicial concorrente, reopen/readback, conflito de sessões e tamanho inválido.
- [ ] Ligar a sessão a operações CARD Nitro síncronas/assíncronas, callbacks e CARDResult.
- [ ] Conectar a sessão aos exports CARD e ao C original de savedata.c.

Esta etapa cria a fronteira durável de arquivo do backup flash, mas não implementa o protocolo de comandos do NitroSDK nem SaveData_Init.


### Subetapa 1.36 — C ABI de backup flash com ownership e callbacks host

- [x] Criar binding explícita e thread-bound de um arquivo .sav ao C ABI CARD.
- [x] Reproduzir owner/refcount reentrante de CARD_LockBackup e validar IDs dinâmicos ARM9.
- [x] Implementar identificação e tamanhos Nitro reais para flash 2/4 Mbit.
- [x] Implementar leitura síncrona/assíncrona e gravação write-and-verify com persistência atômica.
- [x] Invocar callbacks após completar operação, sem reter empréstimo mutável no callback.
- [ ] Integrar a binding ao runtime persistente e ao lifecycle de CARD_Init/NitroMain.
- [ ] Compilar e executar savedata.c original depois de completar as initFuncs e dependências de erro/heap.

A API de host completa inline e não reproduz o worker CARD/ARM7 nem a temporização de hardware. A existência dos exports não prova boot nem SaveData_Init.


### Subetapa 1.37 — Ownership do backup flash no GameRuntime

- [x] Manter o arquivo .sav como recurso da sessão, junto da memória guest ARM9.
- [x] Restringir anexação do backup a LoadingGameData e teardown a Stopped.
- [x] Vincular OSSystemWork/OS_GetLockID e CARD backup ao mesmo escopo de chamadas C.
- [x] Falhar fechado quando guest, backup ou fase de runtime não estiverem disponíveis.
- [x] Exercitar identificação e gravação CARD por um ID real do pool Nitro dentro do runtime.
- [ ] Compilar savedata.c original e chamar SaveData_Init dentro desse escopo, depois de fechar a cobertura integral da SaveTable.

As bindings só valem durante a closure síncrona. Não simulam worker CARD, e a sessão ainda não é usada por NitroMain.



### Subetapa 1.38 — Validar SaveData_CardBackupType original com C ABI real

- [x] Extrair SaveData_CardBackupType da revisão upstream fixada durante o build.
- [x] Compilar a função original em C com os shims Nitro do Arkeon.
- [x] Chamá-la a partir do teste GameRuntime com OS_GetLockID e CARD_* vinculados ao mesmo runtime.
- [x] Validar retorno de detecção do chip 4 Mbit e continuação de leitura/gravação host.
- [ ] Ligar Savedata_CardLoad e SaveData_CardSave_Init originais; verificar leitura assíncrona, callback e persistência.
- [ ] Integrar SaveTable_Clear completo e executar SaveData_Init.

O probe valida apenas a função original de detecção de backup, não todo o subsistema de save.


### Subetapa 1.39 — Validar SaveData_CardLoad original

- [x] Extrair e compilar a função C original SaveData_CardLoad da revisão upstream fixada.
- [x] Manter o fluxo de sucesso original: OS_GetLockID, CARD_LockBackup, CARD_ReadFlashAsync, CARD_WaitBackupAsync, unlock e release.
- [x] Exercitar a leitura do payload gravado e validar os bytes no buffer host.
- [x] Confirmar que o lock ID é devolvido ao pool Nitro depois da leitura.
- [x] Manter a tela de erro headless como abort/fail-closed; não simular seu loop gráfico/VBlank.
- [ ] Extrair e validar SaveData_CardSave_Init/SaveData_CardSave_Main e callback de conclusão.
- [ ] Executar SaveData_Init original depois de fechar SaveTable_Clear e dependências restantes.

Este probe valida a leitura de backup original e não constitui a inicialização completa da estrutura SaveData.


### Subetapa 1.40 — Validar SaveData_CardSave original e callback C

- [x] Extrair CB_SaveComplete, SaveData_CardSave_Init, SaveData_CardSave_Main, SaveData_CardSave_Error e SaveData_CardSave da revisão upstream fixada.
- [x] Preservar o fluxo de sucesso original: lock Nitro, leitura inicial CARD, write-and-verify async, callback, flag sSaveComplete, unlock e leitura final de CARD_GetResultCode.
- [x] Corrigir CARD_LockBackup/CARD_UnlockBackup para não sobrescrever o último resultado da transferência.
- [x] Executar a gravação C pelo GameRuntime e validar leitura posterior do mesmo payload pela SaveData_CardLoad original.
- [x] Validar a devolução do lock ID ao pool e a preservação de CARD_RESULT_SUCCESS após o unlock.
- [ ] Ligar o CARD backend ao SaveData_LoadCheck/SaveData_CardBackupType e executar o carregamento inicial de um save vazio/válido.
- [ ] Integrar SaveTable_Clear completo e todas as 38 initFuncs antes de executar SaveData_Init original.

O callback async do Nitro é concluído inline no backend host. O probe cobre o caminho bem-sucedido e falha fechado nos caminhos gráficos de erro; não simula o worker de hardware nem constitui o boot jogável.


### Subetapa 1.41 — Compilação isolada do entrypoint original NitroMain (10/12/2026)

- [x] Compilar `src/main.c` da revisão autorizada `pret/pokeplatinum@79f40c44924565dc1e88a498db9728f633dabe01` como objeto C11 host dentro de `arkeon-pokeplatinum`.
- [x] Preservar o corpo original de `NitroMain`; exportar o símbolo esperado por um wrapper que só replica a limpeza BSS de `gIgnoreCartridgeForWake` que o `crt0` faria antes da entrada.
- [x] Gerar `fade_types.h` da tabela upstream fixada e acrescentar os contratos declarativos Nitro/NNS necessários à compilação, sem adicionar implementações de sucesso vazio.
- [x] Classificar as novas globais graváveis de `main.c` no guarda de reset; manter o teste de inventário ELF sem enfraquecê-lo.
- [x] Validar formatação, compilação host, testes do workspace, SaveTable, ABI C/Rust, Clippy e ícone em Linux e Windows; compilar SDL3/OpenGL e cross-compile Android arm64 na CI [#48624756420](https://github.com/CarlosCosta07-s/Arkeon/actions/runs/48624756420).
- [x] Gerar inventário reproduzível das referências indefinidas de `main_upstream.o`: 65 diretas, 13 resolvidas dentro de `arkeon-pokeplatinum`, 52 externas; 6 destas têm exports em outros arquivos estáticos/rlibs do workspace e 46 não foram encontradas no workspace (3 de toolchain/runtime C e 43 de jogo/serviços).
- [x] Confirmar por grafo de relocações de primeiro objeto as dependências alcançáveis de `NitroMain`: 13 funções internas e 64 referências externas; 13 resolvidas dentro da biblioteca Platinum, 6 no workspace e 45 ainda sem definição encontrada. Validado na CI [#48624756420](https://github.com/CarlosCosta07-s/Arkeon/actions/runs/48624756420).
- [ ] Implementar e testar a closure transitiva mínima de serviços reais, memória e scheduler necessária para a inicialização original.
- [ ] Ligar `NitroMain` ao `GameRuntime` e demonstrar execução headless com ROM local antes de solicitar a primeira apresentação de tela.

**Limite:** a unidade está compilada e arquivada, mas o objeto não é chamado pelo aplicativo. `NitroMain` não está ligado ao executável ativo nem foi executado; não há evidência de SaveData_Init, tela de título ou gameplay. A CI #48610411051 valida Linux, Windows e SDL3/OpenGL, não uma execução Android em dispositivo.


### Subetapa 1.42 — RNG original de Platinum e reset do estado global (10/12/2026)

- [x] Gerar `platinum_rng_upstream.c` a partir de `math_util.c`/`math_util.h` da revisão fixada, extraindo as macros por identificador exato, globais originais e os corpos de `LCRNG_GetSeed`, `LCRNG_SetSeed`, `LCRNG_Next`, `ARNG_Next`, `MTRNG_SetSeed` e `MTRNG_Next`.
- [x] Corrigir o extrator comum de macros para comparar o nome completo: `MT19937_U` não pode colidir com o prefixo de `MT19937_UMASK`. A extração mantém definições com parâmetros e macros continuadas.
- [x] Incluir a unidade C gerada no arquivo estático `arkeon-pokeplatinum`, sem reescrever as rotinas RNG em Rust e sem compilar desnecessariamente o restante de `math_util.c` (geometria/fixed-point/heap).
- [x] Integrar `Arkeon_Pokeplatinum_ResetRngUnitGlobals` ao reset de máquina: LCRNG retorna a seed BSS zero; MT19937 limpa o vetor de estado e restaura o índice inicial; o vetor XOR inicializado e nunca escrito é preservado.
- [x] Adicionar testes de ABI para a sequência LCRNG, ARNG, a sequência MT19937 de seed 5489 e a restauração de power-on.
- [x] Validar em [CI #48617474002](https://github.com/CarlosCosta07-s/Arkeon/actions/runs/48617474002): Linux e Windows passaram formatação, compilação host, testes, SaveTable, ABI C/Rust, Clippy e ícone; SDL3/OpenGL passou; Android arm64 cross-compile passou.
- [ ] Integrar os estados C de RNG ao escopo de execução do jogo e garantir que o reset ocorra somente depois da parada de todas as threads/callbacks. A unidade está disponível no arquivo estático, mas ainda não há execução do jogo.
- [x] Concluir a auditoria inicial de relocação de `NitroMain` na CI [#48624756420](https://github.com/CarlosCosta07-s/Arkeon/actions/runs/48624756420); a closure permanece limitada ao primeiro objeto e não substitui o link transitivo.

**Limite:** a presença destas funções na biblioteca não significa que toda a engine matemática esteja portada nem que uma ROM tenha executado RNG em gameplay. A auditoria de primeiro objeto de `NitroMain` passou, mas ainda não existe link transitivo nem chamada do entrypoint pelo aplicativo; não há tela de título nem primeiro frame de jogo.

 
### Subetapa 1.43 — Player_Init original e cobertura host da SaveTable

- [x] Adicionar o ID 1, `Player_Init`, à lista de inicializadores originais host-safe: cobertura de 21 para 22 de 38.
- [x] Extrair e compilar o corpo original de `Player_Init` com `Options_Init`, `TrainerInfo_SetGameCode`, `TrainerInfo_Init`, `Coins_Init` e `PlayTime_Init), preservando C original e renomeando apenas os símbolos auxiliares locais.
- [x] Preservar as definições de build Platinum/English do Meson upstream e sincronizar as três fontes adicionais exigidas pelo gerador.
- [x] Validar opções padrão, idioma/código de jogo, moedas, tempo e limites da página na suíte `upstream_save_table_tests`.
- [x] Passar Linux, Windows, SDL3/OpenGL e cross-compile Android arm64 na CI [#48624756420](https://github.com/CarlosCosta07-s/Arkeon/actions/runs/48624756420).
- [ ] Implementar e validar os outros 16 inicializadores restantes e então integrar `SaveTable_Clear` completo.
- [ ] Ligar `SaveData_Init` original ao CARD host persistente e testar a criação/carregamento de um save válido antes de ligar `NitroMain` ao ciclo de aplicação.

**Limite:** a execução isolada de 22 initFuncs não equivale a executar `SaveTable_Clear` com todas as 38 entradas. `SaveData_Init` continua sem execução, e o aplicativo ainda não chama `NitroMain`.

 
### Subetapa 1.44 — Mailbox_Init original e sentinelas de e-mail

- [x] Registrar `Mailbox_Init` na cobertura host-safe: ID 15, alinhamento de 4 bytes; cobertura total de 23/38 inicializadores.
- [x] Extrair o corpo upstream original de `Mailbox_Init` com `Mail_Reset`, `CharCode_FillWith`, `CharCode_FillWithEOS` e `EasyChatSentence_Init`, preservando a semântica C original.
- [x] Incluir `game_version.c`, `charcode_util.c` e `easy_chat_sentence.c` no sparse checkout, e preservar as definições Platinum/English do Meson.
- [x] Testar os 20 slots de Mail em página previamente zerada, inclusive nome EOS, gênero/idioma/versão, tipo vazio, ícones e sentenças; canário de limite da página.
- [x] Validar Linux, Windows, SDL3/OpenGL e cross-compile Android arm64 na CI [#48628668764](https://github.com/CarlosCosta07-s/Arkeon/actions/runs/48628668764).
- [ ] Ligar `SystemData_Clear` (ID 0) ao cache RTC de sessão. O Arkeon já tem `rtc_upstream.c` e a ABI RTC, mas a conversão `RTC_ConvertDateToDay` e a ordem de inicialização ainda precisam ser cobertas por teste determinístico.
- [ ] Implementar e validar os outros 14 inicializadores restantes e, então, integrar `SaveTable_Clear` completo.
- [ ] Ligar `SaveData_Init` original ao CARD persistente e testar a criação/carregamento de um save válido antes de ligar `NitroMain` ao ciclo de aplicação.

**Limite:** 23 initFuncs individuais testadas não equivalem a executar a sequência completa de 38 entradas. `SaveData_Init` continua sem execução, e o aplicativo ainda não chama `NitroMain`.
### Subetapa 1.45 — SystemData_Clear e conversão RTC de data

- [x] Implementar a ABI Nitro RTC_ConvertDateToDay conforme o NitroSDK fixado: época 2000, leap-year do hardware e validação de campos.
- [x] Compilar SystemData_Clear e GameTime_Clear originais de pret/pokeplatinum numa unidade host isolada; não recriar os valores padrão em Rust.
- [x] Testar a página SystemData com RTC determinístico, incluindo canário, data, hora, dia, timestamp, campos zerados e limite de escrita.
- [x] Ampliar a cobertura host-safe da SaveTable para 24/38 inicializadores.
- [ ] Validar o layout persistido de SystemData e das demais páginas sob ABI ARM32 do DS; a medição x64 não substitui essa verificação.
- [ ] Ligar o cache RTC ao VBlank persistente/frames do jogo e habilitar a inicialização completa de SaveData somente depois que as 38 initFuncs e SaveTable_Clear estiverem cobertos.

**Limite:** a nova rotina é uma unidade original testada no ABI host; não valida ainda um save retail nem habilita SaveData_Init ou NitroMain.
### Subetapa 1.46 — SpecialEncounter_Init e MT19937

- [x] Isolar a initFunc original SpecialEncounter_Init (ID 25) e reutilizar o MTRNG_Next original de math_util.c.
- [x] Adicionar probe de todos os campos inicializados, incluindo RNG, Trophy Garden, Honey Trees, radar, roamers e rotas.
- [x] Serializar os testes que compartilham o estado global do MT19937 e restaurar os globals após a fixture.
- [x] Validar compilação, testes e Clippy em Linux e Windows, ABI C/Rust e cross-compile Android arm64; cobertura confirmada 25/38.

**Limite:** inicializador individual de um bloco de save; não equivale à sequência completa SaveTable_Clear/SaveData_Init nem valida layout persistido ARM32.
### Subetapa 1.47 — Underground_Init, RTC e VBlank

- [x] Extrair a initFunc original Underground_Init (ID 12) e preservar a fórmula RTC/VBlank do código Platinum.
- [x] Incluir rtc.h e system.h da revisão upstream para usar GetCurrentDateTime e gSystem reais.
- [x] Criar fixture determinística de RTC/VBlank; proteger e restaurar gSystem.vblankCounter sob lock compartilhado.
- [x] Comparar a estrutura inteira com o estado esperado, incluindo randomSeed, bitfields, padding zerado e limite da página.
- [x] Validar Linux, Windows, testes, Clippy, ABI C/Rust, SDL3/OpenGL e cross-compile Android arm64; cobertura confirmada 26/38. Storage de `gSystem` isolado para manter a ligação host independente dos serviços Nitro de `system.c`.

**Limite:** initializer individual da página Underground; não habilita SaveData_Init/NitroMain nem comprova ainda compatibilidade de save retail ARM32.
### Subetapa 1.48 — PalParkTransfer_Init e Pokemon_Init original

- [x] Extrair PalParkTransfer_Init (ID 32) e preservar o corpo original de limpeza e iteração dos slots.
- [x] Extrair LCRNG_NextFrom, EncodeData, Pokemon_EncryptData e Pokemon_Init originais em uma unidade C local.
- [x] Substituir somente o GF_ASSERT que dependeria do Pokemon_GetValue amplo na unidade isolada; o probe verifica os seis Pokemon completos e o estado zero do histórico.
- [x] Adicionar comparação integral de MigratedPokemon e verificação dos bytes de guarda após a página.
- [x] Validar Linux, Windows, testes da SaveTable, Clippy, ABI C/Rust, SDL3/OpenGL e cross-compile Android arm64; cobertura confirmada 27/38.

**Limite:** initializer de save com Pokemon_Init original testado no ABI host; não valida layout serializado ARM32 nem habilita SaveData_Init/NitroMain.

### Subetapa 1.49 — Validação original de Party_Init e cobertura SaveTable 27/38 (10/12/2026)

- [x] Incluir o ID 2, `Party_Init`, no dispatcher host-safe com o corpo original de `Party_Init` e `Party_InitWithCapacity` da revisão Platinum fixada.
- [x] Extrair `Pokemon_Init`, `Pokemon_EncryptData`, `EncodeData` e `LCRNG_NextFrom` originais para inicializar os seis slots com a codificação Nitro correta; não substituir a criptografia por buffers zerados ou dados inventados.
- [x] Verificar capacidade 6, contagem inicial 0, tamanho divisível pelos seis slots, estado inicial coerente nos seis Pokémon e blocos codificados pelo LCRNG original.
- [x] Confirmar a exigência de alinhamento C da entrada e manter o teste dentro da página cujo tamanho vem da `sizeFunc` original.
- [x] Revalidar a suíte de SaveTable no CI [#48673440151](https://github.com/CarlosCosta07-s/Arkeon/actions/runs/48673440151).

**Limite:** a cobertura host-safe permanece em 27/38. Os outros 11 inicializadores não são expostos como suportados; os inicializadores individuais testados não equivalem à execução de `SaveTable_Clear` completo nem de `SaveData_Init`.

### Subetapa 1.50 — Shell NativeActivity e APK de diagnóstico Android arm64 (10/12/2026)

- [x] Adicionar o entrypoint Android NativeActivity com Winit e exportação de `android_main` sob a exceção de unsafe restrita ao módulo de entrada.
- [x] Configurar projeto Gradle, manifesto Android, NDK e build nativo arm64-v8a com API mínima 26.
- [x] Gerar `libarkeon.so`, montar o APK de diagnóstico e publicar `arkeon-android-arm64-debug` no CI.
- [x] Validar compilação e empacotamento no job Android do CI [#48673440151](https://github.com/CarlosCosta07-s/Arkeon/actions/runs/48673440151).
- [ ] Instalar e executar o APK em dispositivo físico Android; a CI ainda não comprova o ciclo de vida em aparelho.
- [ ] Conectar o host Android ao `GameRuntime` persistente, ao carregamento da ROM local e ao futuro fluxo real de `NitroMain`.

**Limite:** este APK abre somente o shell de janela/host. Não executa o jogo, não carrega ROM e não comprova renderização ou áudio de Pokémon Platinum.
### Subetapa 1.51 — ApplicationManager original de Platinum no host (11/12/2026)

- [x] Adicionar `src/overlay_manager.c` da revisão Platinum fixada ao sparse checkout e compilar o código original em `arkeon-pokeplatinum`.
- [x] Adaptar somente a declaração host de `ApplicationManagerTemplate.overlayID`: o header upstream qualifica o membro como `const`, embora `ApplicationManager_New` atribua o struct inteiro. A remoção do qualificador mantém os offsets e o tamanho da estrutura; o sentinel `FS_OVERLAY_ID_NONE` é tipado como `FSOverlayID`.
- [x] Criar fixture C que executa as funções originais `ApplicationManager_New/Free`, `NewData/Data/FreeData`, `Args` e `Exec`.
- [x] Verificar cinco chamadas de `Exec` com retorno `[0,0,0,0,1]`, duas chamadas de INIT, duas de MAIN, uma de EXIT, identidade dos argumentos, posse dos dados e liberação.
- [x] Manter o template de teste em `FS_OVERLAY_ID_NONE` e os contadores no bloco de argumentos; não introduzir globais C mutáveis no processo.
- [x] Validar Linux, Windows, SDL3/OpenGL e Android arm64 no CI [#48681680169](https://github.com/CarlosCosta07-s/Arkeon/actions/runs/48681680169).

**Limite:** a fixture desta subetapa valida a máquina de estados do `ApplicationManager` com `FS_OVERLAY_ID_NONE`; ela não carrega um overlay por si só. O carregador original Platinum (`game_overlay.c`) e a API Nitro host já são compilados separadamente e têm testes próprios para `Overlay_LoadByID`/`Overlay_UnloadByID` com `game_start`. O manager ainda não está conectado ao `NitroMain` ativo nem ao `GameRuntime` persistente. A auditoria de primeiro objeto de 11/12/2026 registra 28 referências alcançáveis sem definição no workspace, além de depender de uma análise transitiva posterior.

### Subetapa 1.52 — Derivação verificável dos 122 FSOverlayIDs ARM9 (11/12/2026)

- [x] Inspecionar o `AddOverlay` do NitroSDK fixado (`eaae40f199c0a8827947afbc33227b6ba2f9d45c`): cada bloco Overlay recebe `t->id = list->num++`, a partir de zero.
- [x] Confirmar no template `ARM9-TS.lcf.template` que `<OVERLAY.ID>` é gravado em `SDK_OVERLAY_<nome>_ID`, usado pelo macro `FS_OVERLAY_ID(nome)`.
- [x] Conferir que `createlcf.c:ForeachOverlays` mantém a ordem da lista de declarações e que o `tools/debug/overlay_mapper.py` do Platinum enumera os mesmos blocos na mesma ordem.
- [x] Implementar `OverlayIdMap::from_makelcf_order`, preservando os 122 registros, inclusive seções dummy vazias.
- [x] Testar IDs conhecidos: `game_start=57`, `game_opening=77`, `main_menu=97`, `dw_warp=121`, além de todas as 122 associações.
- [ ] Cruzar o mapa derivado com uma tabela Nitro de ROM Platinum original, quando disponível, para validação end-to-end dos metadados de runtime.

**Resultado:** o vínculo LSF→FSOverlayID ARM9 está resolvido para a revisão fixada sem depender de `main_defs.sbin` versionado. Os artefatos `main_defs.sbin`/`main_table.sbin` continuam relevantes para validar o build retail; não são mais bloqueio para derivar os IDs pelo algoritmo real do linker.

### Subetapa 1.53 — Correções NitroFS e dependências originais de MessageBank (11/12/2026)

- [x] Corrigir a fixture da ROM sintética para declarar a raiz e o diretório `msgdata` na FNT, em vez de anunciar zero diretórios.
- [x] Separar o tamanho do arquivo NARC do tamanho do membro retornado por `NARC_GetMemberSizeByIndexPair`; o teste agora valida o NARC inteiro pelo parser Rust e compara byte a byte o membro lido pelo código C original com o membro esperado.
- [x] Acrescentar a fonte `string_gf.c` ao sparse checkout fixado e gerar uma unidade estreita contendo os corpos originais de `String_Check`, `String_Init`, `String_Clear` e `String_CopyNumChars`. O wrapper limita a supressão de avisos à extração e mantém `-Werror` no restante da compilação.
- [x] Adicionar um probe C delimitado para exercitar `String_CopyNumChars` e `String_Clear` sobre o layout host de `String`; o teste Rust está registrado, mas sua primeira CI após a inclusão ainda precisa passar.
- [x] Validar no CI [#48859026722](https://github.com/CarlosCosta07-s/Arkeon/actions/runs/48859026722) a suíte Linux/Windows, NitroMain first-object audit, relatório SaveTable, ABI C/Rust, Clippy e SDL3/OpenGL. Esse commit antecede o novo probe isolado de strings; não é evidência de aprovação desse probe.

**SaveData:** os corpos originais `SaveData_FullSaveRequired` e `SaveData_SetFullSaveRequired` continuam compilados a partir de `savedata.c`, com `sSaveDataPtr` thread-local e bindings restauráveis. Além disso, `PCBoxes_Init` (ID 37) agora é encaminhado pelo dispatcher da SaveTable através de callback C thread-local (`PcBoxesInitThreadBinding`), vinculado pelo engine somente durante a sessão em que heap Platinum, NitroFS e `SaveDataThreadBinding` estão ativos. A fixture usa a função original e valida os Pokémon, nomes, wallpapers, flag `fullSaveRequired`, liberação de recursos e limite da página. O reset de máquina limpa esse callback TLS. Isso ainda não liga `SaveData_Init` ao `GameRuntime`.

**Cobertura SaveTable observada no código:** 38/38 `initFunc` estão habilitadas. `WiFiList_Init` (ID 29) usa o corpo original e o adaptador Nitro-DWC offline, com CRC32/dirty flag e identidade pseudo local; não implementa autenticação Nintendo nem WFC. `PCBoxes_Init` (ID 37) usa o corpo original e os serviços de sessão reais no host. A fixture de engine executa os corpos originais `SaveData_Clear` e `SaveTable_Clear` na ordem da tabela e verifica as 38 páginas no mapa calculado a partir das `sizeFunc` originais, os flags do novo save, os CRCs, o DWC, os dados de PC Boxes e um canário após `sizeof(SaveData)`. `SaveData_Init` ainda não está ligado ao `GameRuntime`: ainda faltam a alocação `HEAP_ID_SAVE`, detecção/identificação CARD, leitura e validação das cópias primária/backup e o fluxo Empty/Ok/Corrupt/Error.

### Subetapa 1.55 — WiFiList_Init e Nitro-DWC offline (11/12/2026)

- [x] Implementar o layout persistido de `DWCUserData` (64 bytes), CRC32, gamecode Platinum `ADAJ`, pseudo login ID e limpeza de `DWC_ACC_USERDATA_DIRTY`.
- [x] Vincular a identidade pseudo local por thread, restaurar bindings aninhados e limpar o estado durante reset de máquina.
- [x] Integrar `WiFiList_Init` (ID 29) com o corpo original e o helper original `sub_02039034`; não ativar autenticação Nintendo ou transporte WFC sem suas implementações.
- [x] Testar CRC com vetor independente, campos do registro, sentinelas dos 32 amigos e limites da página.
- [x] Validar Linux, Windows e SDL3/OpenGL na CI [#48878467110](https://github.com/CarlosCosta07-s/Arkeon/actions/runs/48878467110); Android arm64 ainda estava em execução na última verificação.

**Limite:** o suporte Nitro-DWC aqui é um registro de identidade pseudo local para inicialização do save. Não fornece Nintendo Wi-Fi ID autenticado, login, matchmaking, troca de dados ou conectividade WFC.

### Subetapa 1.56 — SaveData_Clear e SaveTable_Clear originais end-to-end (11/12/2026)

- [x] Gerar harness C com os corpos originais de `SaveData_Clear` e `SaveTable_Clear`, usando a ordem e os 38 wrappers originais de `gSaveTable`.
- [x] Alimentar o harness com o mapa de páginas medido pelo código original e validar offsets, tamanho, bloco e capacidade do `SaveDataBody`.
- [x] Executar a sequência completa no engine com heap Platinum, NitroFS sintético, RTC/RNG determinísticos, identidade Nitro-DWC local e callback original de PC Boxes.
- [x] Verificar `isNewGameData`, `fullSaveRequired`, CRC16 das páginas que possuem checksum, registro DWC, os dados de PC Boxes e o canário após `sizeof(SaveData)`.
- [x] Aprovar CI Linux, Windows e SDL3/OpenGL na execução [#48878467110](https://github.com/CarlosCosta07-s/Arkeon/actions/runs/48878467110).

**Limite:** a sequência `SaveData_Clear` está testada, mas o chamador `SaveData_Init` ainda não foi integrado. O teste não substitui a detecção do tipo de backup, a leitura/validação CARD e a escolha das cópias Normal/Boxes.

### Subetapa 1.57 — SaveData_Init original para backup apagado e ownership no GameRuntime (11/12/2026)

- [x] Extrair o corpo original de `SaveData_Init` da revisão Platinum fixada e adaptar somente o binding de `sSaveDataPtr`, a publicação dos metadados e a ponte para `SaveData_Clear`.
- [x] Executar um preflight com o `SaveData_LoadCheck` original sobre uma alocação descartável; permitir a execução completa somente para `LOAD_RESULT_EMPTY` e recusar os outros resultados antes dos stubs de recuperação.
- [x] Criar `SaveDataInitEmptySession` como owner da alocação do heap SAVE, com acesso de página delimitado e binding TLS restaurável.
- [x] Fazer o `GameRuntime` reter o objeto sob `Mutex`, restaurar o binding ao chamar C e liberar o SaveData antes de resetar os heaps.
- [x] Adicionar `GameRuntime::initialize_platinum_empty_save`: exigir InitSystem/InitRTC, NitroFS, ARM9/OS lock pool, CARD e OS tick; vincular identidade Nitro-DWC pseudo local e callback original PCBoxes; inicializar RNG/Underground e executar as 38 initFunc originais.
- [x] Cobrir os gates de pré-condição da nova orquestração e testar a permanência do owner no heap até `Stopped`, seguida da liberação.
- [x] Linux, Windows e SDL3/OpenGL da execução [#48889337922](https://github.com/CarlosCosta07-s/Arkeon/actions/runs/48889337922) passaram para a versão que integra SaveData_Init/owner; Android arm64 ainda estava em cross-compilação nessa verificação.
- [ ] Testar o método de orquestração de ponta a ponta com `InitSystem`, RTC, NitroFS e CARD pertencentes ao mesmo GameRuntime; os testes atuais validam a fixture de inicialização e, separadamente, os gates da API.
- [ ] Implementar `SaveDataState_Load` e `SaveDataExtra_LoadCheck` originais para resultados `Ok`/`Corrupt` e fechar os erros de leitura sem tela/modal headless.
- [ ] Executar a gravação inicial completa exigida por `fullSaveRequired` e validar leitura de volta; depois testar um save real fornecido pelo usuário sem colocá-lo no repositório.
- [ ] Ligar o objeto SaveData retido ao `FieldSystem`/ApplicationManager e à primeira cena/overlay antes de avançar para NitroMain.

**Limite:** a execução original de `SaveData_Init` está comprovada para backup apagado em harness host; o novo método de alto nível ainda não foi exercitado com todos os serviços da sessão real. Saves existentes continuam recusados antes dos stubs; não há gravação inicial completa, FieldSystem, tela de título ou gameplay.

### Subetapa 1.54 — PCBoxes_Init original no dispatcher SaveTable (11/12/2026)

- [x] Promover o ID 37 (`PCBoxes_Init`) ao conjunto suportado sem duplicar ou reescrever seu corpo: o dispatcher encaminha para a unidade C original por callback.
- [x] Vincular o callback por thread com `PcBoxesInitThreadBinding`, restaurando bindings aninhados em ordem LIFO e sem dependência estática de `FS_*`/heap no crate `arkeon-pokeplatinum`.
- [x] Exigir heap Platinum, NitroFS e `SaveDataThreadBinding` ativos na thread antes de despachar a inicialização.
- [x] Validar os 540 `BoxPokemon`, 18 nomes, wallpapers, estado `fullSaveRequired`, fechamento do arquivo NitroFS, recuperação da capacidade do heap e canário de 16 bytes após a página.
- [x] Classificar `sArkeonPCBoxesInitCallback` no inventário de globais graváveis e limpar o callback durante reset de máquina.
- [x] Validar CI [#48869988691](https://github.com/CarlosCosta07-s/Arkeon/actions/runs/48869988691): Linux (workspace, auditoria de `NitroMain`, SaveTable, ABI, Clippy e ícone), Windows (testes/Clippy) e SDL3/OpenGL passaram. Android arm64 ainda estava em preparação/cross-compilação na última verificação.

**Limite:** `PCBoxes_Init` não é `SaveTable_Clear`; a cobertura está em 37/38. `WiFiList_Init` (ID 29) segue bloqueado pelo contrato Nitro-DWC real, e `SaveData_Init` ainda não é chamado pelo `GameRuntime`.

**Overlay:** `Overlay_LoadByID`/`Overlay_UnloadByID` originais e a API Nitro host já estão implementados/testados para o overlay compilado e registrado `game_start` (ID 57). As cinco unidades C originais do `game_opening` (ID 77), incluindo `src/applications/title_screen.c`, agora são compiladas para o arquivo estático host. O build gera `titledemo.naix` e `res/text/bank/title_screen.h` a partir dos metadados upstream fixados. As globais C graváveis desse grupo também passaram pelo guarda de reset; três objetos `const` relocados foram classificados como dados inicializados somente de leitura. Apesar disso, `game_opening` **continua sem registro** e o loader o recusa até que a closure de serviços e símbolos esteja implementada.

**Auditoria parcial de link do game_opening:** o build Linux agora usa `ld -r` com raízes em `gTitleScreenAppTemplate` e `gOpeningCutsceneAppTemplate`, percorre os membros dos arquivos estáticos C desta crate e grava `game_opening_undefined_symbols.txt` em `OUT_DIR`. A primeira lista contém 363 símbolos indefinidos depois de resolver os arquivos C da própria crate. Esse número **não é** a contagem final do workspace: ainda precisa ser cruzado com providers Rust em outras crates e bibliotecas de runtime. A lista inclui grupos de BG/OBJ, câmeras, Easy3D/NNS G3D, GFD/VRAM, sprites, áudio, CARD/OS e outras rotinas de jogo. Não foram criados stubs para fazer os símbolos parecerem resolvidos.

**NitroMain:** a auditoria anterior do primeiro objeto encontrou 28 referências externas alcançáveis sem definição no workspace, além de serviços encontrados em outros arquivos estáticos/rlibs. É um grafo de relocações diretas, não uma closure transitiva nem prova de link/execução.
### Próximo bloqueio — transformar game_opening compilado em módulo carregável

- [x] Preservar no `OverlaySourceCatalog` os 122 nomes de seção e 662 entradas de objeto da revisão Platinum fixada.
- [x] Compilar as cinco unidades C da seção `game_opening` (ID 77), gerar os dois headers de recursos/títulos e classificar suas globais graváveis para reset.
- [x] Adicionar auditoria parcial de link com as raízes dos dois templates de aplicação; salvar a lista de símbolos indefinidos no `OUT_DIR`.
- [ ] Cruzar os 363 nomes com os símbolos exportados por outras crates Rust/rlibs e separar providers existentes de implementações realmente ausentes.
- [ ] Implementar, com serviços reais, os contratos usados pelo caminho de inicialização da tela de título e da cutscene; priorizar GX BG/OBJ, câmeras, Easy3D/NNS G3D/GFD, sprites e áudio sem criar funções de sucesso vazio.
- [ ] Reexecutar a auditoria de link após cada grupo e reduzir os indefinidos; só então criar `reset_globals` completo e registrar `game_opening` no catálogo nativo.
- [ ] Conectar o loader Nitro/Platinum ao caminho ativo de `ApplicationManager`/runtime persistente, com ownership por sessão e reset de globais em cada unload/reload.
- [ ] Só ligar `NitroMain` depois de resolver também `SaveData_Init`, áudio e os serviços da aplicação inicial, e provar o primeiro frame real.

**Validação local de recursos:** na ROM Pokémon Platinum USA Rev. 1 fornecida para a auditoria, o arquivo NitroFS `demo/title/titledemo.narc` existe e declara 29 membros. O arquivo upstream `titledemo.order` também enumera 29 membros, na mesma ordem de geração do índice. Essa verificação de contagem/ordem confirma a base dos índices gerados, mas não valida o renderer, animações ou uma tela de título executada. Nenhum asset da ROM foi copiado para o repositório.

**CI:** [#48977891166](https://github.com/CarlosCosta07-s/Arkeon/actions/runs/48977891166) passou Linux, Windows, SDL3/OpenGL e Android arm64 para a revisão que compila as cinco unidades. A execução [#48978747982](https://github.com/CarlosCosta07-s/Arkeon/actions/runs/48978747982) passou Linux e SDL3/OpenGL e produziu a auditoria de 363 nomes; o job Windows falhou uma vez por `PermissionDenied` ao gravar defaults no teste não relacionado `settings_store` e está sendo repetido.

**Limite:** os arquivos C de `game_opening` compilarem não significa que o overlay esteja ligado ou carregável. O staging de payloads e BSS continua sendo dados guest, não execução de código ARM. O loader host já existe e valida residência, mas apenas `game_start` está registrado; não há ainda execução da tela de título, `NitroMain` ou primeiro frame real.


### Subetapa 1.58 — brilho, tempo de jogo e acessores de SaveData originais (13/12/2026)

- [x] Compilar `brightness_controller.c`, `play_time.c` e `play_time_manager.c` originais sem alterações e classificar as globais para o reset de máquina.
- [x] Implementar `G2_SetBlendBrightness`/`G2S_SetBlendBrightness` sobre `BLDCNT`/`BLDY` da sessão ARM9. Referência: Eidos `main` `c2624cf264163c4746adf4f370f443485cc692a9` (10/12/2026), usada só para conferir o contrato de chamada.
- [x] Extrair `SaveData_Ptr`, `SaveData_BackupExists`, `SaveData_GetOptions` e `SaveData_GetChatotCry` originais.
- [x] Testes que executam o C original: transições de brilho nos dois engines, acúmulo de tempo pelo Timer 3 e acessores sobre um `SaveData` sintético.

**Verificação local (Linux x64):** `cargo test --workspace --all-targets` e `cargo fmt --check` passaram. `cargo clippy -D warnings` falha em `arkeon-renderer` (`needless_range_loop`, crate não alterado nesta etapa, Rust 1.97); passa ao permitir apenas esse lint. Windows, Android e CI não foram verificados.

**Auditoria de `NitroMain`:** as referências alcançáveis sem definição caíram de 27 para 19 (2 são da libc). Restam, por grupo:

- SaveData: `SaveData_Init` (faltam os caminhos Corrupt/Error), `SaveData_SaveStateCancel`;
- transições de tela: `ExecScreenFade`, `SetScreenColorBrightness` (`screen_fade.c`, `screen_fade_funcs.c`);
- touch/sleep: `BeforeSleep`, `AfterSleep` (exigem os serviços TP de amostragem automática);
- áudio: `SoundSystem_Init`, `SoundSystem_Tick`;
- comunicação e erros: `CommSys_Update`, quatro `CommManager_*`, `NetworkError_DisplayNetworkError`, `sub_02038FFC`, `sub_02039A64`, `sub_0209A74C`.

**Próxima tarefa:** `screen_fade.c` + `screen_fade_funcs.c`, depois os caminhos Corrupt/Error de `SaveData_Init`. `NitroMain` continua não ligado nem executado.


### Subetapa 1.59 — compilar as transições originais de tela (13/12/2026)

- [x] Incluir `screen_fade.c`, `screen_fade_funcs.c` e seus headers na sincronização sparse da revisão Platinum fixada.
- [x] Reutilizar o gerador existente de `generated/fade_types.txt` para produzir o enum `FadeType` no build host.
- [x] Compilar `screen_fade.c`, `screen_fade_funcs.c` e `hardware_window.c` originais no mesmo arquivo estático separado; a camada de janelas continua usando a fila `SysTask_ExecuteAfterVBlank` original.
- [x] Acrescentar as declarações NitroSDK GX/FX necessárias para compilar a unidade sem implementações fictícias.
- [x] Manter `-Werror`; suprimir somente as categorias de warning legadas identificadas nessa unidade original (`unused-parameter`, `unused-variable`, `unused-but-set-variable` e `switch`).
- [x] Classificar `sScreenFadeManager`, `sScreenFadeFuncs` e os 12 objetos locais `v1` como dados parcialmente reinicializados pelos fluxos originais antes de uso.
- [x] Preservar o helper de reset integral do manager, que limpa também `savedColor`.
- [ ] Conectar o helper ao reset de máquina quando o arquivo puder ser ligado sem dependências GX pendentes.
- [x] Implementar providers reais de master brightness (subetapa 1.60) e dos registradores WIN0/WIN1 (subetapa 1.61).
- [x] Inserir o hook no `InitSystem` host após criar os quatro managers e antes de habilitar VBlank; o engine injeta o callback validador antes da chamada original, sem dependência direta do crate do jogo para `arkeon-ds-services`.
- [x] Testar o dispatcher C/Rust do hook com callback sintético e validar a limpeza do callback durante reset; a validação real dos managers 160/32/32/4 permanece coberta pelos testes de `arkeon-ds-services`.
- [ ] Ligar `NitroMain` ao runtime ativo e exercitar os callsites originais de main/print/post-VBlank e `VBlankIntr`; manter `DummyVBlankIntr` sem execução do manager VBlank.
- [ ] Implementar e despachar HBlank/VCount/IRQ reais; só então ativar as solicitações adiadas das janelas no fluxo do jogo.
- [ ] Adicionar teste de reset executável e validação funcional de fade-in/fade-out nos dois ecrãs.
- [ ] Validar build/testes/Clippy em Linux e Windows, compilação SDL3/OpenGL e cross-compile Android arm64 na CI.

**Limite:** o arquivo de fade é compilado e armazenado separadamente, mas continua deliberadamente fora do caminho de link ativo. As declarações de GX/FX não são implementações nem stubs. `ExecScreenFade` não está ligado ao loop de frames e ainda não há transição de tela funcional para testar.


## Subetapa 1.60 — Providers C ABI de brilho mestre (13/12/2026)

- [x] Implementar GX_SetMasterBrightness e GXS_SetMasterBrightness sobre MASTER_BRIGHT da sessão ARM9 (0x0400006C e 0x0400106C), sem confundir esse controle com G2_SetBlendBrightness/BLDY.
- [x] Reproduzir o contrato de sinal e fator: negativo escurece, zero/positivo clareia, magnitude limitada a 16; o cálculo usa saturating_abs para não transbordar com entradas C extremas.
- [x] Testar os dois registradores independentemente, os modos de clarear/escurecer, zero e saturação.
- [x] Acrescentar teste do renderer que comprova a aplicação do registrador ao frame 3D composto e preserva alpha.
- [ ] Ligar o arquivo estático `arkeon_screen_fade` ao reset e ao runtime somente depois dos providers de HBlank/VCount/IRQ e da fila VBlank (`SysTask_ExecuteAfterVBlank`) estarem implementados e testados; os providers de registradores de janelas estão na subetapa 1.61.
- [ ] Executar e validar StartScreenFade/ExecScreenFade originais nos dois engines a partir do loop de Platinum.

Referências verificadas: Eidos main HEAD c2624cf264163c4746adf4f370f443485cc692a9, consultado em 13/12/2026 (docs/boot.md, docs/runtime.md); fonte de hardware devkitPro/libnds (include/nds/arm9/video.h e source/arm9/video.c, consultados em 13/12/2026); callsites originais de Platinum na revisão fixada 79f40c44924565dc1e88a498db9728f633dabe01.

Limite: os providers escrevem os registradores reais do modelo guest, e o renderer já aplica MASTER_BRIGHT no frame final. Isso não torna o módulo original de fade carregável: HBlank/VCount, callbacks de IRQ, janelas e sua agenda VBlank continuam bloqueios independentes. Nenhuma ROM ou asset foi adicionado ao repositório.


## Subetapa 1.61 — providers C ABI de janelas físicas DS (13/12/2026)

- [x] Implementar `GX_SetVisibleWnd`/`GXS_SetVisibleWnd`, controlando os bits WIN0/WIN1/OBJ em `DISPCNT` sem alterar os demais modos.
- [x] Implementar máscaras internas WIN0/WIN1 e máscara outside para os dois engines, incluindo a permissão de efeito de cor e preservando o byte da outra região.
- [x] Implementar posições WIN0/WIN1 para os dois engines, codificando os limites X/Y em oito bits no formato dos registradores físicos.
- [x] Adicionar quatro testes sintéticos: seleção de janelas e preservação de `DISPCNT`; packing de coordenadas nos dois engines; máscaras/efeitos e preservação das regiões; rejeição de máscaras inválidas sem mutação.
- [ ] Validar `cargo fmt`, `cargo test --workspace`, Clippy e CI Linux/Windows/SDL3/OpenGL/Android arm64 para esta revisão.
- [ ] Reexecutar a auditoria de símbolos do arquivo estático original e classificar os providers de janela agora resolvidos.
- [x] Ligar o wrapper existente `SysTask_ExecuteAfterVBlank` aos managers criados pelo `InitSystem` por meio do hook C/Rust, antes da habilitação do VBlank.
- [ ] Validar a execução de callbacks enfileirados em `postVBlankTaskMgr` após ligar `NitroMain` ao runtime ativo, sem executar tarefas VBlank no handler Dummy.
- [ ] Implementar e despachar HBlank/VCount/IRQ reais antes de conectar `hardware_window.c`/`screen_fade.c` ao runtime original.

Referências: Eidos `main` HEAD `c2624cf264163c4746adf4f370f443485cc692a9`, consultado em 13/12/2026 (`docs/engine-2d.md`, `engine/g2d/window.c`); contrato de callsites do código autorizado de Platinum na revisão fixada `79f40c44924565dc1e88a498db9728f633dabe01`. Nenhum código do Eidos, ROM ou asset foi incorporado.

Limite: os providers gravam os registradores da sessão guest e o renderer host já consome os registradores WINx. As solicitações adiadas por VBlank ainda não são executadas pelo runtime; fade original e primeiro boot continuam indisponíveis.


## Subetapa 1.62 — providers de leitura/controle DISPSTAT e VCOUNT (13/12/2026)

- [x] Implementar `GX_HBlankIntr` e `GX_VBlankIntr` em `platinum_gx_ffi`, no binding usado pelo boot original, sobre os bits HBI/VBI de `DISPSTAT`, preservando os demais campos e retornando o estado anterior no formato NitroSDK.
- [x] Implementar `GX_IsHBlank` e `GX_GetVCount` no mesmo binding como leituras dos bits HBLK e do registrador VCOUNT da sessão ARM9.
- [x] Alinhar as declarações C de `GX_HBlankIntr`, `GX_VBlankIntr`, `GX_IsHBlank` e `GX_GetVCount` às assinaturas inteiras do NitroSDK.
- [x] Adicionar testes sintéticos para preservação de bits/retorno anterior das IRQs e leitura do estado HBlank/VCOUNT previamente escrito no MMIO.
- [ ] Validar workspace tests, Clippy, Linux/Windows e compilação SDL3/OpenGL para esta revisão.
- [ ] Implementar um produtor de scanlines que atualize DISPSTAT.HBLK e VCOUNT e gere os pedidos IRQ no momento correto.
- [ ] Despachar IRQ HBlank/VCount pelo contexto host, mantendo o handler Dummy VBlank sem tarefas.
- [ ] Integrar e testar `screen_fade.c`/ `screen_fade_funcs.c` só depois do produtor de scanlines e do dispatcher estarem ativos.

Referências de contrato: NitroSDK `include/nitro/hw/ARM9/ioreg_GX.h` (endereços/bitfields DISPSTAT e VCOUNT), `include/nitro/gx/gx.h` (GX_IsHBlank/GX_GetVCount inline) e `libraries/gx/src/gx.c` (retorno anterior de GX_HBlankIntr/GX_VBlankIntr). Fonte consultada como referência técnica; nenhum código NitroSDK foi copiado.

Limite: esses providers fazem leitura/escrita C ABI dos registradores. Não criam eventos de scanline nem fazem o VCOUNT avançar; os resultados só refletem o estado que o runtime ou um teste escrever no backing guest. Portanto ainda não há callback HBlank, efeito de fade sincronizado ou primeiro boot visual.


## Subetapa 1.63 — relógio determinístico de scanline (14/12/2026)

- [x] Criar `arkeon_engine::scanline_clock` usando o clock exato do DS (33.513.982 Hz) e a razão de `CLOCKS_PER_FRAME`.
- [x] Modelar 355 dots por linha, 6 ciclos por dot, HBlank a partir do dot 256, 263 linhas por frame e VBlank nas linhas 192–261 (limpo ao iniciar a linha 262).
- [x] Converter amostras monotônicas absolutas em frame, VCOUNT, dot, fase HBlank e fase VBlank sem acumular deriva por chamadas perdidas.
- [x] Calcular deadlines absolutos do próximo HBlank e do próximo início de scanline com arredondamento para cima, rejeitando regressão do relógio.
- [x] Testar início de frame, HBlank no dot 256, início/fim de VBlank, rollover após 263 linhas, sequência de deadlines e relógio monotônico regressivo.
- [x] Implementar provider guest de DISPSTAT/VCOUNT: flags de status, VCOUNT de nove bits, comparador LYC de nove bits e preservação dos campos somente leitura.
- [x] Expor a atualização através de `GuestMemorySession` e devolver eventos de borda/solicitações conforme os enables do DISPSTAT.
- [x] Acrescentar `GameRuntime::update_platinum_display_timing` para publicar as IRQs habilitadas no IF host, sem executar handlers dentro da atualização MMIO.
- [ ] Ligar o relógio ao `IdleFramePump` com um waiter sub-frame e recuperação de bordas perdidas, preservando a cadência absoluta de `FramePacer`.
- [ ] Garantir que o pump atualize DISPSTAT/VCOUNT em todas as bordas e entregue HBlank/VBlank/VCount pelo dispatcher apenas após o retorno do halt hook.
- [ ] Alimentar VAlarm e somente depois habilitar os callbacks originais de `hardware_window.c`/`screen_fade.c` no runtime.

Referências: clock do sistema e geometria de frame de `frame_clock.rs`; [GBATEK — Nintendo DS Technical Info](https://mgba-emu.github.io/gbatek/) para DISPSTAT, VCOUNT, LYC e as fases de blanking. O código Arkeon é próprio; nenhum código de SDK ou de outro port foi incorporado nesta etapa.

Limite: o relógio e os providers MMIO/IF são testáveis, mas a fonte temporal ainda não chama essa API automaticamente. O `IdleFramePump` não gera HBlank/VCount por conta própria, e o fade original ainda não é funcional.


## Subetapa 1.64 — pump temporal de HBlank/VCOUNT no Nitro idle (16/12/2026)

- [x] Acrescentar `ScanlineClock::next_deadline_after`: a sequência de deadlines segue a borda anterior em vez de recalcular pela hora em que o waiter acordou, preservando HBlank e início de linha mesmo após pequenos atrasos.
- [x] Ligar o `IdleFramePump` ao clock DS: a primeira amostra inicializa VCOUNT/DISPSTAT na linha 0; o pump então processa HBlank (ciclo 1606) e início de cada scanline em ordem.
- [x] Atualizar `GameRuntime::update_platinum_display_timing` em cada borda e deixar o dispatcher entregar os pedidos IF somente depois do retorno do halt hook.
- [x] No início da linha 192, confirmar e renderizar o frame; com sessão ARM9 ativa, o bit de enable em DISPSTAT controla o pedido VBlank, sem levantar uma IRQ sintética duplicada.
- [x] Preservar o caminho de fallback VBlank quando não há sessão guest anexada.
- [x] Detectar atrasos maiores que quatro frames e reancorar o relógio no próximo frame lógico, evitando reproduzir uma fila ilimitada de bordas antigas após suspensão/pausa do host.
- [x] Adicionar testes de sequência HBlank → início de linha → HBlank e rollover da linha 262 para o frame seguinte; adicionar teste do publicador de frame sem IF sintética.
- [ ] Confirmar em sessão real que NitroMain habilita DISPSTAT corretamente e que handlers HBlank/VCOUNT/VBlank são atendidos sem starvation.
- [ ] Medir jitter/CPU do waiter nas plataformas Windows, Linux e Android; otimizar o waiter por plataforma antes de declarar temporização de hardware pronta.
- [ ] Integrar VAlarm e somente depois ativar os callbacks originais de `hardware_window.c`/`screen_fade.c`.

Referências de arquitetura: `Project-Holon/eidos` `main` em `c2624cf264163c4746adf4f370f443485cc692a9`, especialmente `docs/runtime.md` (o jogo conserva o loop NitroMain e o host entrega IRQ após sair do hook idle); implementação e contratos Platinum seguem a revisão fixada de `pret/pokeplatinum` `79f40c44924565dc1e88a498db9728f633dabe01`. Nenhum código/asset de jogo foi importado nesta subetapa.

Limite: o pump está conectado ao relógio e aos providers MMIO/IF, mas ainda não foi validado com NitroMain executando. O waiter padrão usa `thread::sleep`; a precisão/jitter e o custo de processar duas bordas por scanline precisam de medição real. Isso não representa boot visual nem confirma tela de título.


## Subetapa 1.65 — waiter Windows persistente para o relógio sub-frame (16/12/2026)

- [x] Reutilizar um único waitable timer de alta resolução durante a vida de `WindowsHighResolutionFrameWaiter`; remover criação/fechamento de HANDLE por deadline.
- [x] Fazer `IdleFramePump::start` selecionar automaticamente o waiter de alta resolução no Windows; manter `ThreadSleepFrameWaiter` como fallback nas plataformas sem waiter nativo dedicado.
- [x] Preservar o timer de alta resolução como first-choice e tentar waitable timer comum quando o sistema não oferecer o sinalizador high-resolution.
- [ ] Confirmar a compilação MSVC e o comportamento real do waiter após a alteração; medir jitter, CPU e taxa de reprogramação em Windows.
- [x] Implementar waiter POSIX para Linux e Android com `clock_nanosleep(CLOCK_MONOTONIC, TIMER_ABSTIME)`, repetindo `EINTR` sem reiniciar o deadline; `thread::sleep` fica somente como fallback de erro.
- [ ] Evitar declarar a temporização sub-frame como precisão de hardware até ter medição por plataforma e teste com NitroMain executando.

Referência técnica: API Windows waitable timer (`CreateWaitableTimerExW`, `SetWaitableTimer`, `WaitForSingleObject`). A implementação mantém o HANDLE no objeto do waiter e fecha-o no teardown; não cria um timer a cada borda.

Limite: o pump percorre deadlines DS quando a thread Idle possui o token; isso ainda não prova execução real de NitroMain nem precisão adequada do host. O waiter POSIX usa deadlines absolutos relativos ao relógio monotônico, mas jitter e consumo precisam ser medidos em execução.


## Subetapa 1.66 — sincronização do snapshot VAlarm com VCOUNT (16/12/2026)

- [x] Depois de cada atualização válida de DISPSTAT/VCOUNT, publicar o frame e a scanline no snapshot VAlarm da mesma sessão guest.
- [x] Preservar o estado de power-on enquanto `OS_InitVAlarm` ainda não foi executado; o snapshot só começa a acompanhar scanlines depois da inicialização.
- [x] Adicionar teste para avanço do display antes/depois de inicializar VAlarm e para a mudança entre frames/scanlines.
- [ ] Implementar a fila real de callbacks VAlarm (`OS_SetVAlarm`/cancelamento/dispatch) e associá-la ao pedido IRQ VCOUNT, com contratos do NitroSDK e testes de ordenação/cancelamento.
- [ ] Validar que a IRQ VCOUNT só acorda o jogo nos limites configurados e que callbacks não executam sob borrow da memória guest nem dentro do produtor MMIO.

Limite: esta subetapa sincroniza somente o snapshot interno `frame_count`/`previous_v_count`. Ela não agenda nem executa callbacks VAlarm, não implementa ainda a ABI de `OS_SetVAlarm` e não comprova o loop de IRQ do NitroMain.


## Subetapa 1.67 — entrega de IRQs em pontos seguros do guest (16/12/2026)

- [x] Acrescentar um dispatcher reentrancy-safe para pedidos IF elegíveis quando o guest restaura CPSR IRQs ou habilita/restaura IE/IME (`OS_EnableInterrupts`, `OS_RestoreInterrupts`, `OS_EnableIrq`, `OS_RestoreIrq`, `OS_EnableIrqMask` e `OS_SetIrqMask`).
- [x] Executar callbacks C registrados antes de publicar as flags de espera e acordar waiters Nitro; preservar a máscara bloqueada por CPSR, IE e IME.
- [x] Manter IRQ18 pendente no ponto seguro quando a entrada C ainda usa o handler vazio, para que o adaptador PXI do `GameRuntime` conserve a precedência do fallback Rust.
- [x] Adicionar testes para entrega após restaurar CPSR, habilitar IE e preservação do caminho de fallback PXI; comparar somente os bits da fonte testada porque a fila IF/flags é global e pode conter outras fontes legítimas.
- [ ] Validar a suíte Linux/Windows após a última correção das fixtures e confirmar os caminhos IE/IME/CPSR em runtime real.
- [x] Ligar um produtor de tempo/display independente da thread Idle: `arkeon-display-clock` avança HBlank/VCOUNT e confirma/renderiza frames sem precisar do token Nitro Idle; o hook Idle espera por sinal e só despacha IRQs quando recebe o token.

Limite: esta etapa melhora a tomada de pedidos IF já latched; não implementa preempção arbitrária de código guest nem comprova a execução de `NitroMain`. O worker já é exercitado pelo diagnóstico `--run-init-system`, mas ainda precisa ser integrado ao proprietário da sessão interativa/janela.

## Subetapa 1.68 — waiter POSIX monotônico (16/12/2026)

- [x] Adicionar `PosixMonotonicFrameWaiter` para Linux/Android usando `clock_gettime(CLOCK_MONOTONIC)` e `clock_nanosleep(..., TIMER_ABSTIME, ...)`.
- [x] Repetir `EINTR` com o mesmo deadline absoluto e usar `thread::sleep` somente quando a API retornar erro ou o deadline não puder ser representado.
- [x] Incluir testes de normalização de nanossegundos, precisão subsegundo e overflow de `time_t`.
- [ ] Confirmar build Linux e cross-build Android ARM64 na CI da revisão atual.
- [ ] Medir jitter e consumo em hardware/host reais; deadline absoluto reduz deriva de espera, mas não transforma o escalonador POSIX em relógio de scanline físico.


## Subetapa 1.69 — worker de display independente do token Nitro Idle (16/12/2026)

- [x] Separar o avanço do clock DS do hook Nitro Idle: a thread host `arkeon-display-clock` percorre deadlines HBlank/início de scanline independentemente do run-token guest.
- [x] Atualizar DISPSTAT/VCOUNT e latchear pedidos IF no worker; não executar handlers C nem fazer scheduler handoff a partir do produtor temporal.
- [x] No limite de linha 192, publicar input/frame, executar commit e renderização host e evitar VBlank IF sintética quando a sessão guest controla DISPSTAT.
- [x] Substituir o hook de Idle por espera em `IdleWakeSignal`; o dispatcher só roda no retorno do hook quando Idle possui o token.
- [x] Encerrar e aguardar o worker temporal antes do teardown do hook Idle para evitar thread presa em espera.
- [x] Adicionar teste de integração que mantém o launcher como thread corrente enquanto o contador de frames avança, e teste de handoff diferido até a saída do guard IRQ.
- [ ] Validar suíte Linux/Windows/Android da revisão atual, incluindo estabilidade do worker, teardown, ausência de frames duplicados e ordenação do dispatcher.
- [x] Iniciar `IdleFramePump` no diagnóstico `--run-init-system` usando o scheduler e a fila IRQ pertencentes à sessão ARM9 anexada; aguardar dois frames e ler DISPSTAT/VCOUNT depois do teardown dos workers.
- [ ] Integrar o mesmo pump ao proprietário da sessão PC interativa/janela e ligar `GameRuntime`/guest/NitroFS ao loop original `NitroMain`.
- [ ] Medir jitter/CPU e validar DISPSTAT/VCOUNT com o jogo executando em Windows, depois Linux/Android.

Limite: o teste de engine e o diagnóstico `--run-init-system` comprovam avanço temporal enquanto Idle não possui o token e leitura de DISPSTAT/VCOUNT na sessão ARM9. Os callbacks do diagnóstico são vazios; isso não comprova execução de NitroMain, pixels reais de Platinum, correção completa de IRQs em runtime nem primeiro boot visual.


## Subetapa 1.70 — adaptador de composição para o worker de display (16/12/2026)

- [x] Expor `GameRuntime::with_platinum_guest_memory_mut`, que mantém o lock da sessão ARM9 durante uma closure curta e não expõe o wrapper/backings guest.
- [x] Adicionar `PlatinumIdleFrameCallbacks` no `arkeon-platform-host`: o callback usa o mesmo `GameRuntime`, drena GX, compõe 2D/3D e pode submeter o RGBA pelo `HostRenderHandle`.
- [x] Exigir `PlatinumFrameHostRequest` e `ApplicationSettings` explícitos do chamador; não escolher automaticamente Field/Battle nem inventar estado de gameplay.
- [x] Adicionar teste que falha de forma observável quando não há sessão guest, sem produzir frame fictício.
- [ ] Integrar `PlatinumIdleFrameCallbacks`, `WindowHost::render()` e `HostInputHandle` ao proprietário real da sessão interativa PC.
- [ ] Fazer o executor do loop Nitro atualizar gameplay/scene/request e confirmar os buffers antes de cada renderização; o adaptador atual não executa `NitroMain`.
- [ ] Validar apresentação de frames reais da sessão com compositor WGPU e depois no backend SDL3, além do ciclo de suspensão/resume Android.

Limite: esta etapa fornece a ponte worker → guest guardado → GX/2D compositor → HostRenderHandle. Ela não cria uma cena de abertura, não executa `InitApplication`/overlays, não chama `NitroMain` e não comprova um primeiro boot visual. A validação CI em curso precisa confirmar os novos crates e o teste do callback.


## Subetapa 1.71 — matrizes base NNS G3D e transferência CPU de display list (17/12/2026)

- [x] Adicionar estado SRT base (rotação 3×3, translação e escala) com defaults/reset identidade e snapshot C/Rust.
- [x] Diferenciar FlushP, FlushVP e FlushWVP de acordo com a composição de matrizes DS; validar ordem/parâmetros GX com fixture sintética.
- [x] Implementar primeira rota síncrona CPU de NNS_G3dGeSendDL, com parser de comandos compactados, aridades, rejeição de fluxo truncado antes da emissão e encaminhamento pelo sink existente.
- [x] Definir Busy/Wait/ImmOK coerentes com execução síncrona e sink instalado; garantir que o probe de teste restaure o callback anterior.
- [x] Documentar contrato e limites em `docs/NNS_G3D_MODEL_MATRIX_SENDDL.md`.
- [ ] Confirmar CI Linux/Windows: build C, testes do probe, ABI C/Rust e Clippy na revisão atual.
- [ ] Resolver buffers/endereço guest via `GuestMemorySession` nos callsites originais; testar SendDL com listas provenientes de NSBMD real.
- [ ] Validar valores e convenções das matrizes com cenas/chamadas originais do Platinum; `Easy3D_DrawRenderObj` confirma setters → `NNS_G3dGlbFlush` → `NNS_G3dDraw`.
- [ ] Implementar o ABI de recursos/modelos (`NNS_G3dGetMdlSet`, `NNS_G3dGetMdlByIdx`) e `NNS_G3dRenderObjInit`; implementar travessia `NNS_G3dDraw`/shape/material para encaminhar display lists.
- [ ] Integrar NARC `/demo/title/op_demo.narc` via VFS e validar os membros de modelo 100–101, 103–108, 110–111 e texturas 102, 109, 112 sem copiar assets ao repositório.
- [ ] Fechar lifecycle/teardown do sink e restante da closure do overlay 77; só então registrar e executar `game_opening`.

Limite: o SendDL atual é síncrono por CPU e recebe ponteiro host válido. Não implementa DMA nem buffer NNS adiado, não converte endereços guest por conta própria e não comprova execução de overlay, NitroMain ou primeiro boot visual.


## Subetapa 1.72 — ciclo host do RenderOam original (20/12/2026)

- [x] Implementar `Utility_Clear2DMainOAM` e `Utility_Clear2DSubOAM` sobre a sessão ARM9; preservar o padrão Nitro original `0x02C0` nos 128 registros completos de cada OAM.
- [x] Integrar `RenderOam_Init → RenderOam_Transfer → RenderOam_Free` originais em fixture sintética, com teste de ambos os engines, limites gerenciados e limpeza completa.
- [x] Verificar que o heap de Application volta ao tamanho anterior e que nenhuma escrita OAM é recusada durante o ciclo.
- [ ] Validar a revisão por CI Linux/Windows e cross-compile Android arm64.
- [ ] Prosseguir para a fatia de `sprite.c`: dados de células/animadores NCER/NANR, composição do estado do renderer e desenho OAM, sem marcar animações como prontas até testes end-to-end.

Limite: esta etapa fornece o ciclo de vida OAM e a limpeza, não desenha sprites. `RenderOam_Free` é exercitado, mas não há ainda renderer de células/sprites nem primeiro boot visual.


## Subetapa 1.73 - parser seguro de animacoes NANR (20/12/2026)

- [x] Adicionar NanrFile sobre o conteiner Nitro zero-copy existente: assinatura RNAN e secao KNBA.
- [x] Validar offsets relativos do ABNK, tabelas de sequencias/frames, faixas de frames e alinhamento/tamanho das propriedades.
- [x] Decodificar os tres tipos de propriedade descritos para ABNK: indice de celula, translacao e transformacao afim.
- [x] Preservar enums desconhecidos, o campo reservado por frame e os dois campos desconhecidos do cabecalho; falhar somente quando uma operacao exigir uma interpretacao nao suportada.
- [ ] Confirmar CI Linux/Windows e Clippy para o novo parser.
- [ ] Construir o controlador temporal NANR (duracao, avanco, stop/loop/ping-pong) e depois ligar o estado resultante a NCER.
- [ ] Implementar NCER/CEBK e so entao desenhar celulas sobre os callbacks OAM; multicelulas NMCR permanecem depois dessa etapa.

Limite: o incremento le e valida o formato de animacao; nao executa animacoes, nao atualiza OAM por frame e nao rasteriza sprites.


## Subetapa 1.74 - relogio de reproducao NANR (20/12/2026)

- [x] Implementar linha temporal deterministica para ForwardOnce e ForwardLoop.
- [x] Implementar PingPongOnce e PingPongLoop sem duplicar os frames das pontas no ciclo.
- [x] Preservar o comportamento Nitro documentado: valores de loop desconhecidos seguem como ForwardOnce.
- [x] Tratar frames de duracao zero como estados instantaneos e rejeitar apenas sequencias cuja duracao total seja zero.
- [x] Testar posicoes, sentido reverso, conclusao, repeticao e overflow do relogio.
- [ ] Confirmar CI Linux/Windows e Clippy para parser e relogio.
- [ ] Ligar a propriedade corrente do relogio ao banco NCER/CEBK e ao renderer OAM.

Limite: o relogio produz apenas a posicao/propriedade atual; nao altera Sprite, nao desenha celulas e nao grava OAM automaticamente.


## Subetapa 1.75 - parser NCER/CEBK de celulas e atributos OAM (20/12/2026)

- [x] Validar RECN/KBEC, cabecalho CEBK e tabela de celulas com e sem bounds.
- [x] Indexar os intervalos de atributos por celula sem copiar o payload de objetos.
- [x] Decodificar campos OAM com mascaras little-endian: posicao assinada, affine, modo, mosaic, paleta, flips, tiles, prioridade e indice de paleta.
- [x] Resolver dimensoes por shape/size para formas validas e preservar shape reservado como dimensao desconhecida.
- [x] Preservar bytes desconhecidos por celula e campos nao interpretados do cabecalho CEBK.
- [ ] Confirmar CI Linux/Windows e Clippy para parser NCER e relogio NANR.
- [ ] Ligar NanrPlayer.cell_index ao NcerFile::cell e validar indices de celula em recursos combinados.
- [ ] Preparar emissao de cada NcerObjectAttribute pelos callbacks main/sub de RenderOam.

Limite: o parser decodifica definicoes de celula, nao consulta ainda NCGR/NCLR, nao compoe tiles e nao escreve objetos na OAM.


## Subetapa 1.76 - ligacao NANR para NCER (20/12/2026)

- [x] Resolver a propriedade do frame atual para um indice de celula individual.
- [x] Validar o indice contra o banco NCER e devolver iterador zero-copy dos atributos OAM.
- [x] Preservar a propriedade NANR completa para que o renderer possa aplicar translacao/affine depois.
- [x] Recusar explicitamente sequencias MultiCell quando fornecido NCER, sem tratar NMCR como CEBK.
- [ ] Confirmar CI Linux/Windows e Clippy desta cadeia.
- [ ] Aplicar a propriedade de translacao/affine a matriz de cada celula e emitir objetos via RenderOam callbacks.

Limite: a cadeia ja resolve frame -> celula -> atributos OAM, mas ainda nao calcula matrizes de desenho nem envia estes objetos para a OAM.


## Subetapa 1.77 - rasterizacao de celula NCER pelo OBJ renderer (20/12/2026)

- [x] Construir OAM temporaria a partir dos atributos de uma celula NCER, preservando attr0/attr1/attr2.
- [x] Inicializar entradas nao utilizadas no estado oculto 0x0200 e limitar a celula a 128 objetos.
- [x] Associar indices afins de cinco bits a matrizes PA/PB/PC/PD em attr3 compartilhado.
- [x] Reutilizar ObjLayer para rasterizar tiles 4bpp/8bpp com mapeamento OBJ 1D/2D e mosaic.
- [x] Testar uma celula estatica indexada, matriz afim, matriz ausente, indice invalido e duplicidade.
- [ ] Integrar paletas NCLR/PMCP e compositor de frame para produzir RGBA final.
- [ ] Ligar o resultado ao runtime de cenas e ao loop de apresentacao PC/Android.

Limite: esta etapa rasteriza uma celula NCER isolada a partir de tiles e matrizes fornecidos. Ainda nao carrega NARC/NCGR/NCLR automaticamente, nao executa a cena do jogo e nao substitui o renderer completo de sprites multicelula.

## Subetapa 1.78 - renderizacao de frames NANR por celulas NCER (20/12/2026)

- [x] Integrar o frame atual de `NanrPlayer` ao resolvedor de celulas NCER e ao rasterizador OBJ existente.
- [x] Renderizar propriedades `CellIndex` diretamente e aplicar `Translation` ao buffer de pixels e a mascara OBJ Window, com recorte nos limites do frame.
- [x] Recusar explicitamente propriedades `Affine` ainda sem pilha de matrizes de sprite e sequencias `MultiCell` ainda sem parser NMCR.
- [x] Adicionar fixture sintetica NANR + NCER que confirma celula, pixel indexado, banco de paleta, prioridade e deslocamento.
- [ ] Aplicar transformacoes afins NANR usando o sistema de matrizes de sprite, sem aproximar a semantica 1.19.12 por floats nao validados.
- [ ] Resolver multicelulas NMCR e compor os filhos na ordem Nitro.
- [ ] Integrar NCGR/NCLR/NARC, paletas e composicao final do frame.
- [ ] Conectar o resultado a Sprite/RenderOam e testar recursos reais de abertura/titulo sem embutir assets no repositorio.
- [ ] Confirmar CI Linux/Windows, Clippy e cross-compile Android arm64 para a cadeia integrada.

Limite: esta API renderiza uma celula de uma sequencia NANR ja carregada; o chamador avanca o relogio. Ela ainda nao executa a cena de Platinum, nao consulta recursos do NitroFS automaticamente e nao confirma primeiro boot jogavel.

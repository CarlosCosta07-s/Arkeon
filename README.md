<p align="center">
  <img src="https://raw.githubusercontent.com/CarlosCosta07-s/Arkeon/main/assets/branding/arkeon.svg?v=monte2" alt="Emblema do Arkeon: montanha sob um céu em espirais azul, rosa e dourada, com um reflexo invertido carmesim" width="176">
</p>

<h1 align="center">Arkeon</h1>

<p align="center">
  <strong>Projeto de port nativo de Pokémon Platinum para Windows, Linux e Android (em desenvolvimento).</strong><br>
  Integração Rust/C99 com módulos genéricos MIT do Eidos e serviços próprios para Pokémon Platinum. Ainda não é uma build jogável.
</p>

---

## Visão do projeto

Arkeon busca executar Pokémon Platinum como um aplicativo nativo, sem emular uma CPU ARM. O [Eidos](https://github.com/Project-Holon/eidos) é a referência principal de comportamento e também uma fonte permitida de módulos genéricos cobertos pela licença MIT. O Arkeon reutiliza os motores C99 2D/3D, áudio e frame selecionados, preservando a licença e adaptando-os aos serviços e dados de Pokémon Platinum. Código de gameplay, assets e dados de Black/White, bem como fontes de `aletheia`, não são incorporados.

Isso muda a prioridade do projeto: **não vamos reconstruir todo o comportamento do jogo a partir de uma VM de scripts própria quando a descompilação pode fornecer a lógica original recuperada.** Vamos trabalhar com um núcleo de jogo derivado da descompilação, uma camada de compatibilidade original e serviços nativos de plataforma.

## Direção técnica

- **Modelo principal:** port nativo multilíngue guiado por descompilação, com componentes C99 MIT do Eidos e serviços próprios de integração Platinum.
- **Jogo-alvo:** Pokémon Platinum, usando `pret/pokeplatinum` como fonte autorizada da descompilação, com créditos obrigatórios preservados.
- **Código e integração:** os motores C99 reutilizáveis do Eidos ficam isolados em `third_party/eidos` e `arkeon-eidos-native`; parsers Rust, serviços Platinum, runtime, wrappers e interface continuam no Arkeon.
- **Sem emulação de CPU:** não executaremos instruções ARM9/ARM7 nem incluiremos um núcleo de emulador.
- **Plataformas-alvo:** Windows x64, Linux x64 e Android arm64, compartilhando a camada de jogo e os serviços centrais.

Os módulos reutilizados do Eidos seguem a licença MIT e estão inventariados em [third_party/eidos/THIRD_PARTY_NOTICES.md](third_party/eidos/THIRD_PARTY_NOTICES.md), com a política em [docs/EIDOS_REUSE_POLICY.md](docs/EIDOS_REUSE_POLICY.md). O crate `arkeon-eidos-native` compila o núcleo C99; os componentes SDL3/OpenGL/SDL3 GPU estão vendorizados e passam por adaptação antes de substituir a plataforma Winit/WGPU. A descompilação `pret/pokeplatinum` passa a ser a fonte autorizada do código do jogo: o responsável pelo Arkeon informa ter recebido autorização direta do responsável pelo repositório, condicionada à preservação dos créditos de pret. A fonte será baixada por um script de sincronização para `external/pokeplatinum`, diretório local ignorado pelo Git, e ficará fixada em uma revisão específica. Não reivindicamos autoria sobre o trabalho upstream e preservaremos os avisos e créditos dos arquivos integrados. O upstream não apresenta uma licença geral na raiz, portanto a autorização específica não será descrita como licença geral do projeto. Veja [atribuição e proveniência do upstream](docs/UPSTREAM_ATTRIBUTION.md), [o modelo de port nativo](docs/NATIVE_PORT_MODEL.md) e a [prova local de compilação C](docs/HOST_C_PROBE.md).

## Referências

| Referência | Papel no Arkeon |
| --- | --- |
| [Eidos](https://github.com/Project-Holon/eidos) | **Referência principal de comportamento e capacidade funcional:** consultar continuamente seus fluxos, modos, configurações, desempenho, renderer, áudio, saves, mods e ferramentas; implementar soluções próprias e adaptar tudo a Platinum. |
| [pret/pokeplatinum](https://github.com/pret/pokeplatinum) | Fonte autorizada do código descompilado do jogo-alvo; revisão fixada por script de sincronização, com créditos upstream obrigatórios. |
| [OpenPlatinum](https://github.com/shinzarou-eng/OpenPlatinum) | Referência complementar para formatos Nitro, leitura dos dados de Platinum, mapas, renderização e diagnóstico de sistemas. |

Para a prioridade atual do primeiro boot em PC, consulte [docs/PC_FIRST_BOOT_PLAN.md](docs/PC_FIRST_BOOT_PLAN.md) e a [auditoria de cobertura funcional do Eidos e dos serviços DS](docs/EIDOS_FUNCTION_COVERAGE.md). Antes de contribuir, leia [AGENTS.md](AGENTS.md), [docs/EIDOS_REFERENCE_POLICY.md](docs/EIDOS_REFERENCE_POLICY.md) e [CONTRIBUTING.md](CONTRIBUTING.md). Consulte [docs/REFERENCES.md](docs/REFERENCES.md) para o escopo e os limites de cada referência, [docs/EIDOS_PARITY_PLAN.md](docs/EIDOS_PARITY_PLAN.md) para a matriz completa de paridade funcional com o Eidos, [docs/ONE_SCREEN_BATTLE_REMASTER.md](docs/ONE_SCREEN_BATTLE_REMASTER.md) para o estado do planejamento One Screen e Battle Remaster, [docs/SETTINGS_MODEL.md](docs/SETTINGS_MODEL.md) para o modelo de configurações e persistência, [docs/HOST_FILE_SYSTEM_AUDIT.md](docs/HOST_FILE_SYSTEM_AUDIT.md) para o estado e contrato do serviço de arquivos, [docs/PLATINUM_FS_CALLSITE_INVENTORY.md](docs/PLATINUM_FS_CALLSITE_INVENTORY.md) para os callsites FS usados por Platinum, [docs/NITRO_FS_API.md](docs/NITRO_FS_API.md) para a camada de comportamento Nitro FS, [docs/NITRO_FS_TABLES.md](docs/NITRO_FS_TABLES.md) para a cópia alinhada FAT/FNT necessária ao FS_LoadTable, [docs/NITRO_FS_ARCHIVES.md](docs/NITRO_FS_ARCHIVES.md) para o registry de tokens guest FSArchive, [docs/NDS_OVERLAY_TABLES.md](docs/NDS_OVERLAY_TABLES.md) para as tabelas de overlays ARM9/ARM7, [docs/NINTENDO_BLZ.md](docs/NINTENDO_BLZ.md) para o decodificador BLZ, [docs/FRAME_EXECUTION.md](docs/FRAME_EXECUTION.md) para o contrato de cadência DS e ordem de frame, [docs/ALARM_QUEUE.md](docs/ALARM_QUEUE.md) para o contrato da fila de alarmes, [docs/OS_TICK_CLOCK.md](docs/OS_TICK_CLOCK.md) para o relógio monotônico do DS, [docs/TIMER3_CLOCK.md](docs/TIMER3_CLOCK.md) para o Timer 3 e timestamps do jogo, [docs/IRQ_WAIT_QUEUE.md](docs/IRQ_WAIT_QUEUE.md) para a fila de espera de IRQ, [docs/OS_IRQ_WAIT.md](docs/OS_IRQ_WAIT.md) para a compatibilidade C de flags, VBlank, máscara, IME e tabela de handlers e [docs/HEAP_SERVICE.md](docs/HEAP_SERVICE.md) para a fundação e os limites do serviço de heap.

## Estado atual (21/12/2026)

O Arkeon já possui uma base considerável de formatos, serviços DS, renderização e integração nativa, mas **ainda não inicia uma partida de Pokémon Platinum**. Os itens abaixo distinguem código integrado e testado de funcionalidades que dependem do bootstrap real do jogo.

### Implementado e coberto por testes

- **Formatos e dados:** validação do cabeçalho NDS e layout Platinum; NitroFS (FAT/FNT); NARC; descompressão LZ10/LZ11, Huffman e RLE; leitores NCGR/NCLR; parsers SDAT, SBNK, SWAR e SWAV. Veja os documentos em `docs/`.
- **Serviços DS:** fundações de memória guest, VRAM A–I e WRAM compartilhadas, registradores e FIFO GX, arenas/heaps e serviços de RTC, IRQ, alarmes e parte da compatibilidade NitroSDK. A camada de threads inclui scheduler cooperativo por run-token, `OS_InitThread`/`OS_IsThreadAvailable`, `OS_Sleep`, `OS_YieldThread`, `OS_RescheduleThread`, `OS_DisableScheduler` e `OS_EnableScheduler`. O layout wire guest de 32 bits permanece separado da ABI C host-native: os tipos C nativos e a medição x64 estão implementados, e `OS_InitThread` publica os registros iniciais launcher/idle em `OSi_ThreadInfo`; o reset de máquina limpa esses registros. Ainda faltam registry/lifetime de threads de usuário, atualização de `OSi_ThreadInfo.current` nos handoffs e `OS_CreateThread`, `OS_WakeupThreadDirect`, `OS_ExitThread`, filas/join e destrutores C.
- **Renderização 2D:** primitivas BG/OBJ, affine/extended-affine/bitmap, janelas, mosaico, composição e integração host parcial. Ainda há caminhos que não consomem automaticamente todo o estado do runtime.
- **Geometry Engine 3D:** o `GxGeometryHostSession` encaminha comandos montados a partir da FIFO GX guest ao núcleo `hw3d.c` do Eidos, por meio de `arkeon-eidos-native`. O bridge vincula snapshots de I/O, TextureData e TexturePalette da sessão guest; `SWAP_BUFFERS` publica o framebuffer RGBA para o compositor; GXSTAT, RAM_COUNT, POS/VEC_TEST e resultados de matrizes são publicados de volta no backing guest. Um teste de integração verifica a amostragem de uma textura escrita em VRAM LCDC e o pixel resultante. A ABI Nitro de `G3X_Reset` e `G3_SwapBuffers` também está ligada à sessão: o reset publica o acknowledge da pilha e restaura a cauda de registradores antes do swap; o consumidor Eidos aplica o reset e publica o framebuffer. O teste do fluxo original de Platinum usa uma sessão guest sintética e não prova ainda uma cena real de gameplay. Os buffers de I/O, textura, paleta e o snapshot VRAM são reutilizados entre drenagens para evitar alocações repetidas; os dados ainda são copiados/atualizados para preservar a coerência da memória guest. Detalhes: [integração Eidos](third_party/eidos/ARKEON_INTEGRATION.md), [FIFO GX](docs/GX_COMMAND_FIFO.md) e [host de frame GX](docs/GX_FRAME_HOST.md).
- **Áudio:** leitores de formatos Nitro e player host SSEQ/SDAT com resolução de vozes PCM/PSG, timeline, envelopes e alocação de canais. A saída ainda não está ligada ao driver do jogo nem ao dispositivo de áudio.
- **Save:** leitura/validação de saves existentes, armazenamento `.sav` e interface host CARD. O `GameRuntime` mantém as sessões ARM9/backup e agora também possui o objeto `SaveData` nativo, liberando-o antes do reset dos heaps. O build extrai e executa o corpo original de `SaveData_Init` para um backup apagado: alocação `HEAP_ID_SAVE`, detecção do chip, pré-verificação com `SaveData_LoadCheck` original e execução de `SaveData_Clear`/`SaveTable_Clear` com as 38 initFunc originais. `GameRuntime::initialize_platinum_empty_save` orquestra a etapa depois de `InitSystem` e `InitRTC`, vinculando CARD, NitroFS, identidade Nitro-DWC local, RNG e callback original de PC Boxes. O owner conserva o objeto através da sessão e limita o acesso às páginas com limites validados. Saves classificados como Ok/Corrupt/Error são recusados antes dos stubs de recuperação ainda não implementados; não existe ainda suporte completo a carregamento de saves existentes ou gravação inicial completa. `WiFiList_Init` (ID 29) usa identidade pseudo local, CRC32 e dirty flag — sem autenticação Nintendo/WFC — e `PCBoxes_Init` (ID 37) mantém o corpo original, validando 540 `BoxPokemon`, 18 nomes e wallpapers. Ainda não há boot jogável, título ou gameplay.

### Entrada original de Platinum

- `src/main.c` da revisão autorizada e fixada de `pret/pokeplatinum` agora é compilado como objeto C11 hospedeiro dentro de `arkeon-pokeplatinum`.
- O wrapper exporta o símbolo `NitroMain` e preserva o corpo original. Ele só reproduz a limpeza de BSS que o `crt0` do DS faria para `gIgnoreCartridgeForWake` antes de entrar no corpo upstream.
- O código original `src/overlay_manager.c` de Platinum é compilado no host. Uma fixture verifica `ApplicationManager_New`, `NewData`, `Args`, `Data`, `FreeData`, `Exec` e `Free` com `FS_OVERLAY_ID_NONE`. Separadamente, `game_overlay.c` original e o loader Nitro host (`nitro_fs_overlay.c`) implementam `Overlay_LoadByID`/`Overlay_UnloadByID`, residência e reset de globais; os testes cobrem a tabela y9 e o overlay nativo `game_start` (ID 57). O catálogo contém 122 overlays. O grupo `game_opening` (ID 77) agora tem suas cinco unidades C originais compiladas no arquivo estático host, incluindo `title_screen.c`; o build gera `titledemo.naix` e `title_screen.h` a partir dos metadados upstream fixados, sem copiar assets da ROM para o Git. O módulo ainda **não está registrado**: uma auditoria parcial, com raízes nos templates `gTitleScreenAppTemplate` e `gOpeningCutsceneAppTemplate`, encontrou 363 referências indefinidas após resolver os arquivos estáticos C desta crate. Esse número não é a contagem final de símbolos ausentes no workspace, pois providers de outras crates Rust ainda precisam ser classificados. Portanto, o loader existe, mas o primeiro fluxo de aplicação ainda não pode ser executado.
- `math_util.c` original também é extraído em uma unidade C estreita, compilando `LCRNG_GetSeed/SetSeed/Next`, `ARNG_Next` e `MTRNG_SetSeed/Next` com as constantes, globais e corpos da revisão fixada. O reset de máquina restaura os estados LCRNG/MT19937 e testes validam sequências conhecidas. Essas rotinas permanecem serviços do arquivo estático; ainda não significam que `NitroMain` tenha iniciado o jogo.
- O `ApplicationManager` original passou a ser compilado e testado em host, mas só com template sem overlay (`FS_OVERLAY_ID_NONE`); seu ciclo testado não carrega `game_opening` nem `game_start`.
- O mapa simbólico→FSOverlayID ARM9 dos 122 overlays já é derivado pelo algoritmo real do `makelcf` fixado. A fonte atribui `list->num++` a cada bloco `Overlay` e o template grava esse ID em `SDK_OVERLAY_<nome>_ID`; testes verificam `game_start=57` e `game_opening=77`. Isso resolve IDs, não a compilação/execução dos módulos.
- **Limite:** o objeto `NitroMain` permanece sem chamada pelo aplicativo; não está integrado ao runtime interativo, não foi executado e não produziu tela de título. A auditoria mais recente de relocações alcançáveis de primeiro objeto registra 28 referências externas sem definição no workspace, incluindo `SaveData_Init`, serviços de som/comunicação/brilho, `gOpeningCutsceneAppTemplate` e `sub_02038FFC`. O loader de overlays já existe; faltam compilar os módulos de aplicação necessários e fechar a closure de execução/ABI.

### Bloqueios para uma build jogável

1. Fechar a dependência realmente alcançável a partir de `NitroMain` (não apenas todos os símbolos do objeto) e implementar essa closure com serviços reais do mesmo `GameRuntime`.
2. Completar a ABI C de threads de usuário (`OSThread*` registry/lifetime, `OS_CreateThread`, wakeup direto, saída e filas), atualizar o ponteiro `OSi_ThreadInfo.current` em cada handoff e ligar o `GameRuntime` persistente ao host de janela e ao produtor/dispatcher de VBlank/IRQ, fazendo `OS_WaitIrq` suspender/retomar a thread correta sem criar um segundo loop de gameplay.
3. Completar os caminhos Ok/Corrupt/Error de SaveData_Init (as rotinas de estado/extras ainda estão fail-closed), implementar a gravação inicial completa do novo save e integrar fontes, ApplicationManager e overlays da aplicação inicial.
4. Alimentar a Geometry Engine e os renderizadores com comandos, dados e estados produzidos pela execução real de Platinum; validar cenas, modelos, materiais, transparência, iluminação, câmeras e transições em conteúdo real.
5. Conectar o áudio ao caminho ARM9/ARM7 e ao dispositivo host; concluir as partes SSEQ/SSAR/STRM e o comportamento de prioridade/roubo de canais ainda ausentes.
6. Fechar interface, instalação, configurações, ciclo de vida Android e geração de APK; testar Windows, Linux e Android em execução real.

A integração de Geometry Engine **não significa GX completo nem compatibilidade comprovada com gameplay**. O executor atual não comprova temporização ciclo a ciclo, ainda há estados/operações por validar, e os testes de framebuffer são sintéticos. Também não existe backend GPU ativo nessa integração: o núcleo Eidos produz o framebuffer no host.

### CI mais recente

A execução [GitHub Actions #48977891166](https://github.com/CarlosCosta07-s/Arkeon/actions/runs/48977891166), após a compilação das cinco unidades de `game_opening` e a classificação das três globais constantes adicionais, concluiu com sucesso Linux, Windows, SDL3/OpenGL e Android arm64. A execução posterior [#48978747982](https://github.com/CarlosCosta07-s/Arkeon/actions/runs/48978747982) validou também a auditoria parcial de link no Linux e a compilação SDL3/OpenGL; o primeiro Windows run teve um erro `PermissionDenied` ao gravar defaults no teste `settings_store` e o job está sendo repetido. A falha não ocorreu na compilação C do overlay.

- Linux e Windows: formatação, compilação do diagnóstico, suíte completa do workspace, relatório SaveTable, ABI C/Rust, Clippy e verificação do ícone.
- Linux também executou a auditoria de primeiro objeto de `NitroMain` e o relatório de símbolos alcançáveis.
- SDL3/OpenGL: compilação do host com a SDL3.
- Android arm64: o workflow também cross-compila o runtime, gera `libarkeon.so`, monta um APK de diagnóstico e publica `arkeon-android-arm64-debug`; o job Android desta execução ainda estava em andamento quando o estado acima foi registrado.

O APK confirma apenas o shell NativeActivity e a biblioteca nativa arm64 empacotados. **É diagnóstico, não uma build jogável:** não foi validado em aparelho físico, não carrega uma ROM, não chama `NitroMain` e não apresenta a tela de Pokémon Platinum.

A auditoria atual do objeto alcançável a partir de `NitroMain` percorre 13 funções internas e conta 62 referências externas: 21 resolvidas por outros membros de `arkeon-pokeplatinum`, 13 encontradas em outros arquivos estáticos/rlibs do workspace e 28 ainda sem definição no workspace. É uma análise de relocações diretas/primeiro objeto, não uma closure transitiva completa; ainda não prova link nem execução de `NitroMain`.

O dispatcher cobre 38/38 inicializadores originais de `gSaveTable`. O engine executa o corpo original de `SaveData_Init` para backups apagados, após pré-verificar o resultado com `SaveData_LoadCheck`; o objeto é retido pelo `GameRuntime` e liberado antes do reset dos heaps. A orquestração agora exige InitSystem, InitRTC, NitroFS, ARM9/OS lock pool, CARD, OS tick, DWC local e PCBoxes original. Apenas `LOAD_RESULT_EMPTY` é aceito: os caminhos Ok/Corrupt/Error continuam recusados até ligar `SaveDataState_Load` e `SaveDataExtra_LoadCheck`. Isso ainda não comprova save retail, gravação inicial completa, título ou gameplay.

A CI valida compilação e contratos automatizados nas plataformas indicadas; não comprova o boot do jogo. O estado detalhado e a sequência de trabalho ficam em [docs/ROADMAP.md](docs/ROADMAP.md).
## Estrutura

```text
Arkeon/
├── app/                         # Inicialização e aplicativo
├── assets/branding/             # Ícone vetorial gerado por código
├── external/pokeplatinum/       # Checkout local ignorado do upstream
├── third_party/eidos/           # Módulos genéricos Eidos e avisos de licença
├── scripts/
│   └── sync_pokeplatinum.sh
├── crates/
│   ├── engine/                  # Ciclo de vida, runtime e coordenação de frames
│   ├── ds-sdk-compat/           # Compatibilidade NitroSDK e primitivas MI
│   ├── ds-services/             # Memória guest, VRAM/WRAM, MMIO, arenas e heaps
│   ├── eidos-native/            # Bridge Rust/C para os módulos nativos Eidos
│   ├── ffi-probe/               # Fixtures sintéticas para testar a ABI C/Rust
│   ├── platform-host/           # Adaptadores host 2D/3D e plataforma
│   ├── pokeplatinum/            # Unidades C upstream compiladas para host
│   ├── renderer/                # Renderização 2D/3D, formatos e composição
│   └── nds-format/              # Cabeçalho NDS, NitroFS, NARC e formatos Nitro
├── docs/
│   ├── UPSTREAM_ATTRIBUTION.md
│   ├── SAVE_DATA_INTEGRATION_AUDIT.md
│   ├── ARCHITECTURE.md
│   ├── DATA_POLICY.md
│   ├── ABI_CONTRACT.md
│   ├── COINS_UNIT_AUDIT.md
│   ├── ROM_RESOURCE_AUDIT.md
│   ├── HOST_C_PROBE.md
│   ├── NATIVE_PORT_MODEL.md
│   ├── REFERENCES.md
│   ├── EIDOS_PARITY_PLAN.md
│   ├── ONE_SCREEN_BATTLE_REMASTER.md
│   ├── RTC_SERVICE.md
│   ├── ALARM_QUEUE.md
│   ├── OS_TICK_CLOCK.md
│   ├── TIMER3_CLOCK.md
│   ├── IRQ_WAIT_QUEUE.md
│   ├── ROADMAP.md
│   ├── HUFFMAN_FORMAT.md
│   └── HEAP_SERVICE.md
├── tools/icon-generator/        # Gerador Rust do emblema SVG
├── .github/workflows/           # Verificações automáticas
├── Cargo.toml
└── README.md
```

A árvore será expandida por responsabilidade, sem concentrar tudo em um único crate.

## Primeiros comandos

Com Git e Rust estável instalados, baixe a revisão upstream fixada e depois execute as verificações:

```bash
./scripts/sync_pokeplatinum.sh
cargo fmt --all -- --check
cargo test --workspace
cargo test -p arkeon-ffi-probe --all-targets
bash scripts/check.sh   # sincroniza e repete as verificações principais da CI
cargo run -p arkeon -- caminho/para/Pokemon-Platinum.nds
cargo run -p arkeon -- caminho/para/Pokemon-Platinum.nds --list-files
cargo run -p arkeon -- caminho/para/Pokemon-Platinum.nds --run-init-system
cargo run -p arkeon -- caminho/para/Pokemon-Platinum.nds --inspect-narc /caminho/interno/arquivo.narc
cargo run -p arkeon -- caminho/para/Pokemon-Platinum.nds --inspect-narc-member /caminho/interno/arquivo.narc 0 --decompress-lz
cargo run -p arkeon -- caminho/para/Pokemon-Platinum.nds --inspect-narc-member /caminho/interno/arquivo.narc 0 --decompress-rle
cargo run -p arkeon-icon-generator -- assets/branding/arkeon.svg
cargo run -p arkeon --features window-host --bin arkeon-window-host
```



Para conferir localmente o exemplo identificado na auditoria da ROM USA Rev. 1, execute na raiz do workspace (ajuste o caminho do arquivo se necessário):

```bash
cargo run -p arkeon -- "Pokemon - Platinum Version (USA) (Rev 1).nds" --inspect-narc-member /application/custom_ball/data/cb_data.narc 0 --decompress-lz
```

O resultado esperado para esse membro é assinatura `RNAN`, 111 bytes descomprimidos e três seções (`KNBA`, `LBAL`, `TXEU`). Essa é uma previsão baseada na varredura local independente; marque a verificação do leitor Rust contra a ROM somente depois de executar o comando e comparar a saída.

Para inspecionar os exemplos NCLR da auditoria (recursos já descomprimidos; não acrescente `--decompress-lz`):

```bash
cargo run -p arkeon -- "Pokemon - Platinum Version (USA) (Rev 1).nds" --inspect-narc-member /application/balloon/graphic/balloon_gra.narc 4
cargo run -p arkeon -- "Pokemon - Platinum Version (USA) (Rev 1).nds" --inspect-narc-member /application/balloon/graphic/balloon_gra.narc 27
```

O membro 4 deve mostrar 16 paletas sem PMCP; o membro 27 deve mostrar uma paleta mapeada pelo PMCP e `lengthDataColor` complementar. Esses valores foram medidos pela auditoria local independente; a execução do CLI Rust com a ROM continua sendo uma verificação local pendente.

O comando `--run-init-system` executa o `InitSystem` original e, na mesma sessão host, chama as rotinas originais de VRAM/input, consulta PM_GetBackLight, limpa o estado de swap de cena com sub_0202419C e inicializa o cache RTC de Platinum. As APIs `G3X_Reset` e `G3_SwapBuffers` já estão implementadas e cobertas por um teste separado que consome o fluxo de cena pelo Eidos, mas o diagnóstico CLI termina depois de `InitRTC`: ele ainda não executa `InitApplication`, `SaveData_Init`, fontes, áudio, overlays, `NitroMain` ou o loop de frames. O RTC usa UTC como fallback quando o frontend não fornece um offset local.

A janela de diagnóstico `arkeon-window-host` abre uma janela Winit vazia para verificar a plataforma e os eventos físicos; ela não inicia Platinum, não desenha frames do jogo e não deve ser confundida com o port jogável. A apresentação via wgpu será integrada após esta etapa.\n\nO aplicativo valida cabeçalho e FAT/FNT sem carregar a ROM inteira. O crate `arkeon-ffi-probe` compila uma fixture C original e testa sua chamada pelo Rust; ele valida o mecanismo ABI, não contém nem integra lógica do jogo. O crate arkeon-ds-sdk-compat fornece uma pequena superfície de funções MI do SDK para a futura compilação das unidades C de Platinum. `--list-files` lista caminhos do NitroFS; `--inspect-narc` lista os membros de um NARC; `--inspect-narc-member` inspeciona um membro específico; `--decompress-huffman` ativa explicitamente o decodificador Huffman 4/8 bits. Se ele já for um contêiner Nitro, o cabeçalho e os leitores NCGR/NCLR são aplicados diretamente; se for um fluxo LZ10/LZ11, use `--decompress-lz`; para RLE Nintendo, use `--decompress-rle`. Ambos descomprimem com limite de saída de 32 MiB e só são executados mediante seleção explícita. O decodificador não é acionado só pelo primeiro byte, pois assinaturas isoladas podem coincidir com dados não comprimidos. Essas ferramentas são diagnósticos de dados, não iniciam a partida.

## Política de dados e direitos

Arkeon não distribui ROM, firmware, assets, dados extraídos, saves ou patches de Pokémon Platinum. O usuário seleciona sua própria cópia local. Dados temporários e caches devem permanecer fora do Git, da CI e das releases. Consulte [docs/DATA_POLICY.md](docs/DATA_POLICY.md).

Arkeon é um projeto independente de fãs, sem vínculo ou endosso da Nintendo, The Pokémon Company, Creatures ou GAME FREAK. Pokémon e Pokémon Platinum são marcas e propriedades de seus respectivos titulares.

## Desenvolvimento

O desenvolvimento acontece exclusivamente na branch `main`. Não crie branches alternativas. Leia [CONTRIBUTING.md](CONTRIBUTING.md) e [docs/ROADMAP.md](docs/ROADMAP.md) antes de iniciar um novo subsistema.

---

<p align="center"><sub>Arkeon — desenvolvimento inicial. Objetivos planejados não representam funcionalidades já implementadas.</sub></p>

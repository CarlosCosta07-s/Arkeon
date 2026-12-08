<p align="center">
  <img src="https://raw.githubusercontent.com/CarlosCosta07-s/Arkeon/main/assets/branding/arkeon.svg?v=monte2" alt="Emblema do Arkeon: montanha sob um céu em espirais azul, rosa e dourada, com um reflexo invertido carmesim" width="176">
</p>

<h1 align="center">Arkeon</h1>

<p align="center">
  <strong>Port nativo de Pokémon Platinum para Windows, Linux e Android.</strong><br>
  Paridade funcional com Eidos, combinando módulos C99 MIT reutilizados e integração própria para Pokémon Platinum.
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

Antes de contribuir, leia [AGENTS.md](AGENTS.md), [docs/EIDOS_REFERENCE_POLICY.md](docs/EIDOS_REFERENCE_POLICY.md) e [CONTRIBUTING.md](CONTRIBUTING.md). Consulte [docs/REFERENCES.md](docs/REFERENCES.md) para o escopo e os limites de cada referência, [docs/EIDOS_PARITY_PLAN.md](docs/EIDOS_PARITY_PLAN.md) para a matriz completa de paridade funcional com o Eidos, [docs/ONE_SCREEN_BATTLE_REMASTER.md](docs/ONE_SCREEN_BATTLE_REMASTER.md) para o estado do planejamento One Screen e Battle Remaster, [docs/SETTINGS_MODEL.md](docs/SETTINGS_MODEL.md) para o modelo de configurações e persistência, [docs/HOST_FILE_SYSTEM_AUDIT.md](docs/HOST_FILE_SYSTEM_AUDIT.md) para o estado e contrato do serviço de arquivos, [docs/PLATINUM_FS_CALLSITE_INVENTORY.md](docs/PLATINUM_FS_CALLSITE_INVENTORY.md) para os callsites FS usados por Platinum, [docs/NITRO_FS_API.md](docs/NITRO_FS_API.md) para a camada de comportamento Nitro FS, [docs/NITRO_FS_TABLES.md](docs/NITRO_FS_TABLES.md) para a cópia alinhada FAT/FNT necessária ao FS_LoadTable, [docs/NITRO_FS_ARCHIVES.md](docs/NITRO_FS_ARCHIVES.md) para o registry de tokens guest FSArchive, [docs/NDS_OVERLAY_TABLES.md](docs/NDS_OVERLAY_TABLES.md) para as tabelas de overlays ARM9/ARM7, [docs/NINTENDO_BLZ.md](docs/NINTENDO_BLZ.md) para o decodificador BLZ, [docs/FRAME_EXECUTION.md](docs/FRAME_EXECUTION.md) para o contrato de cadência DS e ordem de frame, [docs/ALARM_QUEUE.md](docs/ALARM_QUEUE.md) para o contrato da fila de alarmes, [docs/OS_TICK_CLOCK.md](docs/OS_TICK_CLOCK.md) para o relógio monotônico do DS, [docs/TIMER3_CLOCK.md](docs/TIMER3_CLOCK.md) para o Timer 3 e timestamps do jogo, [docs/IRQ_WAIT_QUEUE.md](docs/IRQ_WAIT_QUEUE.md) para a fila de espera de IRQ, [docs/OS_IRQ_WAIT.md](docs/OS_IRQ_WAIT.md) para a compatibilidade C de flags, VBlank, máscara, IME e tabela de handlers e [docs/HEAP_SERVICE.md](docs/HEAP_SERVICE.md) para a fundação e os limites do serviço de heap.

## Estado atual

O novo crate `arkeon-ds-services` contém arenas de capacidade fixa, heaps aninhados e um modelo do header de 16 bytes de alocação de Platinum, com handles validados; essa base ainda não expõe ponteiros C nem substitui a ABI NitroSDK/NNS. O leitor `arkeon-nds-format` também oferece `NdsHeader::validate_platinum_image_layout`, integrado ao fluxo de abertura/diagnóstico do aplicativo para verificar os limites FAT/FNT e as tabelas de overlays antes de continuar. A verificação estrutural ainda não está integrada ao instalador nem à classificação de hashes e não prova que um dump modificado é jogável. A fundação agora inclui leitura sob demanda de NitroFS (FAT/FNT), parser NARC sem cópia dos membros, descompressão limitada de LZ10/LZ11, Huffman 4/8 bits e RLE, parser genérico de seções Nitro e leitores NCGR/NCLR com metadados e acesso zero-copy a pixels e cores, expansão de índices 4bpp/8bpp e mapa PMCP. O leitor SDAT em `arkeon-nds-format::sdat` valida o cabeçalho, os blocos SYMB/INFO/FAT/FILE, a tabela FAT e os limites dos recursos embutidos sem copiá-los. A API também indexa as oito listas INFO, os nomes SYMB e os nomes aninhados de SSAR, preservando slots vazios e validando limites/terminadores (veja [docs/SDAT_FORMAT.md](docs/SDAT_FORMAT.md) e [docs/SDAT_METADATA.md](docs/SDAT_METADATA.md)). O parser SBNK em `arkeon-nds-format::sbnk` valida a tabela de instrumentos e interpreta notas únicas, conjuntos por tecla e regiões de teclado, preservando NoteInfo e os prefixos brutos das regiões; `note_for_key()` seleciona a definição por tecla (veja [docs/SBNK_FORMAT.md](docs/SBNK_FORMAT.md)). O parser SWAR em `arkeon-nds-format::swar` valida a seção DATA, a tabela de offsets absolutos e os limites dos registros SWAVINFO, mantendo os bytes codificados por empréstimo (veja [docs/SWAR_FORMAT.md](docs/SWAR_FORMAT.md)). O leitor SWAV standalone em `arkeon-nds-format::swav` valida SWAVINFO e decodifica PCM8, PCM16 e IMA-ADPCM para PCM16; o cursor sem alocação repete loops em blocos e restaura o estado ADPCM, e `SwavPcmVoice` acrescenta pitch por nota, reamostragem linear fracionária e renderização mono incremental com saída invariável entre blocos (veja [docs/SWAV_FORMAT.md](docs/SWAV_FORMAT.md)). O resolvedor SDAT percorre SEQ→BANK→SBNK→WAVEARC→SWAR/SWAV para PCM e identifica instrumentos PSG; SdatSequenceAudioResolver interpreta o banco SBNK uma vez e mantém os SWAR usados em cache sob demanda. A linha do tempo SSEQ conecta notas aos recursos resolvidos; `SdatSequencePlayer` prepara as vozes, agenda note-on/key-off em frames, aplica o ganho de sequência × volume da trilha × expressão × velocity, pan e envelope ADSR. A implementação inclui gate mínimo de 50 ms para PSG, sustentação da última amostra PCM one-shot até o gate/release e um alocador host separado de 16 canais físicos, que escolhe o primeiro slot livre e conta overflows (veja [docs/SSEQ_FORMAT.md](docs/SSEQ_FORMAT.md) e [docs/SDAT_FORMAT.md](docs/SDAT_FORMAT.md)). O pitch bend SSEQ (C4/C5) já retuna vozes ativas e notas Tie, com testes sintéticos. Ainda faltam mapeamento de bancos MIDI não zero, portamento, sweep e modulação SSEQ, SSAR/STRM, política completa de prioridades/roubo do driver e saída por dispositivo integrada às chamadas ARM9/SND/ARM7 do jogo. O crate arkeon-ds-sdk-compat reutiliza, com atribuição MIT, primitivas MI genéricas do Eidos e fornece implementações próprias para as variantes Fast do SDK. A camada também incorpora rotinas próprias de construção de matrizes fixas 2x2, 3x3, 4x3 e 4x4, além da tabela fx16 FX_SinCosTable_, das consultas FX_SinIdx/FX_CosIdx e da multiplicação fx32 FX_MulFunc. O crate `arkeon-renderer` agora também oferece OBJ afim com matrizes OAM 8.8 e double-size (veja [docs/OBJ_AFFINE.md](docs/OBJ_AFFINE.md)), além de BG afim tiled (mapa 8-bit, tiles 8bpp, quatro tamanhos, matriz 8.8, referência assinada 20.8 e wrap) e bitmap affine indexed8/direct-color16 com alpha; o modo large 8bpp do engine A está implementado como extensão baseada no contrato público do DS. Essas camadas são headless (veja [docs/AFFINE_BG.md](docs/AFFINE_BG.md)) e ainda não estão ligadas ao estado VRAM/registradores nem ao compositor integrado. O renderer 3D permanece uma base por software, não um GX completo nem um backend GPU. Também existe uma fixture C sintética para exercitar chamadas C/Rust e comparar layout ABI; ela não contém código do jogo. A CI valida formatação, testes, Clippy e integridade do SVG em Linux e Windows, além de compilar e ligar os testes ABI e de formatos para Android arm64. A unidade original `src/coins.c` é compilada para o host em um crate isolado. O layout de `PlayerSave` é medido no C upstream por `sizeof`, `_Alignof` e `offsetof` e comparado com uma representação Rust; os testes confirmam 44 bytes de tamanho, alinhamento 4 e o campo `coins` no offset 36 em Linux/Windows. `PlayerSaveView` lê e atualiza somente esse campo em uma página já isolada, e `GameRuntime` aceita essa página na fase de carregamento. O serviço arkeon-ds-services::rtc fornece relógio civil, data fixa para testes e codificação BCD/Date_Encode; GameRuntime mantém uma instância RTC opcional configurada pelo offset local recebido da plataforma. arkeon-engine::tv_records conecta esse relógio ao caminho original de TV Records do concurso de tamanho e encaminha callbacks de checksum com contexto C válido durante a chamada síncrona. A ponte possui testes sintéticos e não representa uma sessão real: FieldSystem e SaveData ainda precisam ser inicializados pelo bootstrap nativo. As 38 funções sizeFunc originais de gSaveTable agora são compiladas em unidades C isoladas e chamadas pelo Rust. O mapa real apresenta 127.472 bytes lógicos dentro da capacidade de 131.072 bytes, com tamanhos e offsets idênticos em Linux x64 e Windows x64; os blocos Normal e Boxes somam 14 e 19 setores arredondados, respectivamente. A condição GF_ASSERT de 33 setores é registrada separadamente porque a asserção é desativada por padrão no upstream; o corpo lógico continua cabendo no buffer. O mapa das 38 entradas já é comparado contra SavePageInfo_Init/SaveBlockInfo_Init por harness C (200 campos); Linux x64 e Windows x64 passaram, enquanto a verificação ABI ARM32 do formato DS permanece pendente. O módulo `arkeon_pokeplatinum::save_data_file` lê as regiões primária/backup do arquivo `.sav`, valida footers e contadores, reproduz a seleção de `SaveData_LoadCheck`, reconstrói Normal/Boxes e calcula os CRCs das páginas. `SaveCheckFooter` já é validado/construído; entradas extras comuns e espelhadas de `gExtraSaveTable` possuem leitura das cópias, seleção/recuperação e preparação de gravações em memória, incluindo a ponte de chaves para `MiscSaveBlock`. O `GameRuntime` lê e grava Coins na página Player reconstruída pelo ID `SAVE_TABLE_ENTRY_PLAYER`, atualizando o CRC16 da página. `arkeon_engine::save_data_session::SaveDataFileSession` abre o `.sav` com limite explícito, monta o mapa pelas 38 `sizeFunc` originais e reconstrói Normal/Boxes. Para saves existentes, `persist_block` implementa a gravação incremental de `SaveData_SaveBlock` em um bloco e sua cópia inativa. `persist_full_save_recovery` implementa a reconciliação de um save existente cujo leitor retornou `Ok` ou `Corrupt`: incrementa o contador global e os dois contadores de bloco, grava Normal e Boxes nas cópias inativas e só persiste depois que o leitor confirma novamente `Ok`. Ambos os caminhos comparam o arquivo em disco com o snapshot de abertura e usam substituição atômica. **Limites atuais:** o fluxo inicial de um jogo novo (`Empty`/`fullSaveRequired`) ainda não está implementado, pois precisa executar as 38 `initFunc` originais para construir o corpo inicial; os saves extras ainda não são coordenados na mesma transação com `MiscSaveBlock`; não existe lock entre processos; e a sessão não está ligada ao bootstrap/`FieldSystem` real. Testes usam somente dados sintéticos, não saves reais. Consulte [SAVE_FILE_PERSISTENCE.md](docs/SAVE_FILE_PERSISTENCE.md) e [SAVE_DATA_INTEGRATION_AUDIT.md](docs/SAVE_DATA_INTEGRATION_AUDIT.md). **Não existe ainda uma build nativa jogável, renderer DS completo, pipeline GX 3D integrado, reprodução de áudio ligada ao jogo/dispositivo ou APK.**

## Estrutura

```text
Arkeon/
├── app/                         # Inicialização e aplicativo
├── assets/branding/             # Ícone vetorial gerado por código
├── external/pokeplatinum/     # Checkout local ignorado do upstream
├── scripts/
│   └── sync_pokeplatinum.sh
├── crates/
│   ├── engine/                  # Ciclo de vida e runtime inicial
│   ├── ds-sdk-compat/          # Compatibilidade MI e matrizes fixas do NitroSDK
│   ├── ds-services/             # Arenas e heaps hospedeiros (sem ABI C nesta etapa)
│   ├── ffi-probe/               # Fixture sintética para testar a ABI C/Rust
│   ├── pokeplatinum/            # Unidade C upstream compilada para host
│   ├── renderer/                # Renderer 2D: BG texto/affine/extended-affine/bitmap, OBJ affine/window, janelas, mosaico, composição por engine e compositor RGBA por camadas
│   └── nds-format/              # Cabeçalho NDS, NitroFS/FAT/FNT, NARC, LZ10/LZ11, NCGR, NCLR, SDAT/INFO/SYMB, SBNK, SWAR e SWAV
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

A janela de diagnóstico `arkeon-window-host` abre uma janela Winit vazia para verificar a plataforma e os eventos físicos; ela não inicia Platinum, não desenha frames do jogo e não deve ser confundida com o port jogável. A apresentação via wgpu será integrada após esta etapa.\n\nO aplicativo valida cabeçalho e FAT/FNT sem carregar a ROM inteira. O crate `arkeon-ffi-probe` compila uma fixture C original e testa sua chamada pelo Rust; ele valida o mecanismo ABI, não contém nem integra lógica do jogo. O crate arkeon-ds-sdk-compat fornece uma pequena superfície de funções MI do SDK para a futura compilação das unidades C de Platinum. `--list-files` lista caminhos do NitroFS; `--inspect-narc` lista os membros de um NARC; `--inspect-narc-member` inspeciona um membro específico; `--decompress-huffman` ativa explicitamente o decodificador Huffman 4/8 bits. Se ele já for um contêiner Nitro, o cabeçalho e os leitores NCGR/NCLR são aplicados diretamente; se for um fluxo LZ10/LZ11, use `--decompress-lz`; para RLE Nintendo, use `--decompress-rle`. Ambos descomprimem com limite de saída de 32 MiB e só são executados mediante seleção explícita. O decodificador não é acionado só pelo primeiro byte, pois assinaturas isoladas podem coincidir com dados não comprimidos. Essas ferramentas são diagnósticos de dados, não iniciam a partida.

## Política de dados e direitos

Arkeon não distribui ROM, firmware, assets, dados extraídos, saves ou patches de Pokémon Platinum. O usuário seleciona sua própria cópia local. Dados temporários e caches devem permanecer fora do Git, da CI e das releases. Consulte [docs/DATA_POLICY.md](docs/DATA_POLICY.md).

Arkeon é um projeto independente de fãs, sem vínculo ou endosso da Nintendo, The Pokémon Company, Creatures ou GAME FREAK. Pokémon e Pokémon Platinum são marcas e propriedades de seus respectivos titulares.

## Desenvolvimento

O desenvolvimento acontece exclusivamente na branch `main`. Não crie branches alternativas. Leia [CONTRIBUTING.md](CONTRIBUTING.md) e [docs/ROADMAP.md](docs/ROADMAP.md) antes de iniciar um novo subsistema.

---

<p align="center"><sub>Arkeon — desenvolvimento inicial. Objetivos planejados não representam funcionalidades já implementadas.</sub></p>

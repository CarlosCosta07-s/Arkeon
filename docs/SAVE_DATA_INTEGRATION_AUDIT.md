# Auditoria da cadeia de SaveData para Coins

## Revisão upstream examinada

- Repositório: https://github.com/pret/pokeplatinum
- Revisão: `79f40c44924565dc1e88a498db9728f633dabe01`
- Atribuição e condição de uso: [UPSTREAM_ATTRIBUTION.md](UPSTREAM_ATTRIBUTION.md)

Esta auditoria usa somente a estrutura e as funções da descompilação nessa revisão. Nenhuma ROM, arquivo de save, dump de página ou dado extraído foi adicionado ao Arkeon.

## Caminho do saldo de moedas

O campo de moedas não é um objeto independente no save. Ele pertence à estrutura `PlayerSave`:

- `include/save_player.h` declara `PlayerSave` com `Options`, `TrainerInfo`, `u16 coins`, `PlayTime` e dois bytes de padding final.
- `src/save_player.c` implementa `SaveData_GetCoins`. A função obtém `PlayerSave *` chamando `SaveData_SaveTable(saveData, SAVE_TABLE_ENTRY_PLAYER)` e retorna o endereço de `state->coins`.
- `Player_Init` limpa a estrutura e inicializa opções, treinador, moedas e tempo de jogo; a inicialização de moedas delega a `Coins_Init`.

O ID `SAVE_TABLE_ENTRY_PLAYER` é 1, mas isso não torna a página do jogador fixa no arquivo do cartucho ou no arquivo bruto de save.

## Como o endereço da página é calculado

A resolução segue esta cadeia:

1. `SaveData_GetCoins` solicita a entrada Player.
2. `SaveData_SaveTable` usa `saveData->pageInfo[saveTableID].location` para selecionar bytes dentro de `saveData->body.data`.
3. `SavePageInfo_Init`, em `src/savedata.c`, constrói `pageInfo` em runtime a partir de `gSaveTable`.
4. `gSaveTable`, em `src/savedata/save_table.c`, enumera todas as tabelas, seus blocos, funções de tamanho e inicializadores.
5. `SaveTableEntry_BodySize` chama cada `sizeFunc`, arredonda o tamanho e reserva os quatro bytes adicionais exigidos pela estrutura de página. `SavePageInfo_Init` acumula esses tamanhos e acrescenta um `SaveBlockFooter` nas fronteiras entre blocos.

A posição de Player depende, portanto, dos tamanhos calculados para as entradas anteriores. Um offset fixo derivado apenas de `SAVE_TABLE_ENTRY_PLAYER = 1` não é suficiente. O Arkeon ainda precisa obter e testar o layout completo da tabela com os contratos e alinhamentos da revisão fixada.

## Modelo de blocos e setores

A estrutura upstream informa:

- `SaveDataBody.data` tem `SAVE_SECTOR_SIZE * SAVE_PAGE_MAX` bytes;
- `SAVE_SECTOR_SIZE` é `0x1000` e `SAVE_PAGE_MAX` é 32;
- os blocos Normal e Boxes são agrupados por `SaveBlockInfo`, com tamanho, início e quantidade de setores;
- há cópias primária e backup: `PRIMARY_SECTOR_START = 0` e `BACKUP_SECTOR_START = 64`;
- cada `SaveBlockFooter` contém contadores, tamanho, assinatura, ID do bloco e checksum;
- `SaveData_LoadCheck` e as rotinas de footer verificam as cópias e seus contadores/checksums antes de decidir qual conteúdo restaurar.

Assim, interpretar o arquivo bruto como se fosse diretamente a memória `SaveData`, ou ler `coins` em um offset fixo do início do arquivo, não reproduz o contrato original. A camada de dados precisa reconstruir o corpo e suas tabelas a partir dos blocos válidos.

## Layout PlayerSave medido e visualização da página

Foi adicionado um probe C que inclui diretamente `save_player.h` da revisão upstream e mede `sizeof(PlayerSave)`, `_Alignof(PlayerSave)` e os offsets dos campos relevantes. A representação Rust `#[repr(C)]` é verificada contra esses valores por testes executados em Linux x64 e Windows x64; o mesmo probe compila e liga para Android arm64.

Valores confirmados nos testes host:

| Propriedade | Valor |
| --- | ---: |
| `sizeof(PlayerSave)` | 44 bytes |
| `_Alignof(PlayerSave)` | 4 bytes |
| `options` | 0 |
| `info` (TrainerInfo) | 4 |
| `coins` | 36 (`0x24`) |
| `playTime` | 38 (`0x26`) |
| `padding_2A` | 42 (`0x2A`) |

`PlayerSaveView` aceita somente uma fatia com pelo menos 44 bytes e recusa qualquer divergência entre o layout C medido e o layout Rust. Sua leitura e escrita little-endian alteram exclusivamente os dois bytes de coins, validando o limite de 50.000. `GameRuntime` pode restaurar o estado econômico a partir de uma página já isolada e escrever o saldo de volta nela.

Essa visualização não identifica a página Player no arquivo bruto nem reconstrói setores ou blocos; não deve ser usada diretamente sobre o início de um arquivo .sav. A validação do footer de bloco é um componente separado e só aceita uma fatia que já represente exatamente um bloco lógico reconstruído.

## Tabela de alturas da Pokédex

Na revisão upstream fixada, `Pokedex_Height_Array` carrega o membro 0 do NARC de dados da Pokédex e o interpreta como `int *`. `Pokedex_HeightWeightData_Height` retorna `height[species]`, usando diretamente o ID da espécie como índice. A rotina de concurso transforma esse valor pela multiplicação com o fator de tamanho e divisão inteira por dez.

O módulo `arkeon_pokeplatinum::pokedex_height` agora fornece `PokedexHeightTableView` para os bytes já extraídos desse membro. Ele valida que a tabela não está vazia e que o comprimento é múltiplo de quatro, interpreta cada entrada como inteiro little-endian de 32 bits e verifica o índice de espécie antes de ler. Não fixa uma quantidade de espécies ou um ID máximo artificial: o limite é derivado do comprimento real do membro.

`evaluate_size_contest_from_pokedex_member_zero` compõe essa leitura com os atributos do Pokémon e o recorde lido por `VarsFlagsView`. Portanto, o chamador pode fornecer o membro extraído pelo leitor NARC e a página VarsFlags já isolada pelo leitor de SaveData para executar a comparação do concurso.

**Limite importante:** esta API não abre o NARC, não identifica a entrada de arquivo do NARC dentro da ROM e não extrai automaticamente o membro 0. Personalidade e IVs ainda precisam ser fornecidos por uma implementação de runtime.

O contrato `SizeContestPokemonReader` define a fronteira por slot da Party. O adaptador `PartySizeContestReader` compõe a API tipada `SizeContestPartyApi` com as rotinas de avaliação e atualização. A API não expõe handles nem ponteiros de `Party` ou `Pokemon`: ela recebe apenas o slot e o campo `PokemonDataParam` solicitado. Isso mantém os ponteiros C dentro do adaptador FFI e evita que chamadores Rust retenham ou fabriquem handles nativos.

Antes de ler um slot, `PartySizeContestReader` consulta `Party_GetCurrentCount` e `Party_GetCapacity`. Rejeita contagens negativas, capacidade negativa, contagem maior que capacidade e capacidade acima de `MAX_PARTY_SIZE` (seis). Também rejeita slots não ocupados. A implementação nativa repete a validação dentro da fronteira FFI antes de chamar `Party_GetPokemonBySlotIndex`, de modo que uma chamada direta por slot inválido também retorna erro sem entregar ponteiro C ao chamador.

Na avaliação do concurso, o adaptador consulta primeiro `MON_DATA_SPECIES` e depois personalidade e os seis IVs, na ordem da rotina `SizeContest_CalcResultForPartyMon` da revisão upstream fixada. Na atualização do recorde, consulta apenas personalidade e os seis IVs, sem solicitar espécie, como faz `SizeContest_UpdateRecordFromPartyMon`. Os IVs são mascarados para quatro bits e a personalidade é preservada para a fórmula já portada.

### Ponte ABI e parâmetros PokemonData

O build agora inclui `generated/pokemon_data_params.txt` do checkout sparse da revisão upstream fixada. `crates/pokeplatinum/build.rs` valida e lê a lista, deriva os valores dos oito campos usados pelo concurso e gera `size_contest_pokemon_data_params.rs` no `OUT_DIR`. `SizeContestPokemonField::upstream_data_param_id` usa esses valores gerados; os testes verificam os IDs correspondentes de personalidade, espécie e IVs. A sincronização baixa apenas essa lista textual, sem adicionar código gerado binário, ROM ou conteúdo de jogo.

`native_ffi::NativeSizeContestPartyApi` mantém um guarda de empréstimo exclusivo (`SaveDataRef`) criado a partir de ponteiro opaco de tamanho zero; não constrói uma referência Rust com tamanho fictício. A criação recusa ponteiros nulos ou desalinhados. `build.rs` lê `src/party.c` e `src/savedata.c` da revisão fixada e extrai sem alteração os corpos de `Party_GetCapacity`, `Party_GetCurrentCount`, `Party_GetPokemonBySlotIndex`, `SaveData_GetParty` e `SaveData_SaveTable`. Os três acessores da Party e a cadeia SaveData são isolados em arquivos C mínimos, sem compilar os restantes métodos dos dois módulos e suas dependências de heap, disco e inicialização. A tabela ABI usa esses acessores originais e o getter escalar de `BoxPokemon` compilado a partir do upstream. O FFI recebe um `SaveData *` real do chamador, chama `SaveData_GetParty`, que usa `SaveData_SaveTable` e o `pageInfo[SAVE_TABLE_ENTRY_PARTY].location` original para encontrar a Party em `body.data`. Para os campos do concurso, o wrapper recebe o `Pokemon *` resolvido pelo acessor original, encaminha para `BoxPokemon_GetValue(&pokemon->box, param, NULL)` e mantém o ponteiro dentro da fronteira C. Antes de cada campo, o FFI revalida o slot, resolve o Pokémon, chama esse wrapper com o discriminante gerado e descarta o ponteiro antes de retornar o valor.

Os três acessores `Party_*` são compilados a partir dos corpos originais extraídos de `party.c`; não são reimplementações Rust/C e não trazem as outras funções ou dependências do arquivo. `SaveData_GetParty` e `SaveData_SaveTable` também são compilados a partir dos corpos originais extraídos de `party.c` e `savedata.c`; a cadeia usa o ID upstream `SAVE_TABLE_ENTRY_PARTY` e o `location` presente no `pageInfo`, sem offset absoluto fixado no Arkeon. O getter escalar de `BoxPokemon` também é derivado da revisão fixada: o build extrai o corpo original de `BoxPokemon_GetValue`, as rotinas `Pokemon_EncryptData`/`Pokemon_DecryptData`, `Pokemon_GetDataChecksum`, `EncodeData`/`DecodeData`, o embaralhamento original `BoxPokemon_GetDataBlock` e a macro `DATA_BLOCK_SHUFFLE_CASE`. O getter interno é reduzido aos braços originais de personalidade, espécie e seis IVs usados pelo concurso; a espécie `SPECIES_EGG` vem do enum gerado a partir de `generated/species.txt`. O wrapper C aceita o Pokémon da Party e chama o getter original sobre `pokemon->box`, com `dest = NULL` para esses campos escalares.

O teste `linked_upstream_savedata_party_and_boxpokemon_functions_read_encrypted_fields` aloca um buffer sintético do tamanho e alinhamento medidos de `SaveData`, escreve um `pageInfo.location` não zero para a entrada Party e inicializa a Party exatamente na posição apontada dentro de `body.data`. A mesma fixture reserva uma segunda região alinhada para VarsFlags e preenche `pageInfo[SAVE_TABLE_ENTRY_VARS_FLAGS].location/size`. O acesso Rust chama um wrapper C estreito que verifica se a faixa inteira cabe em `SaveDataBody.data`, resolve a página com `SaveData_SaveTable` original e retorna apenas ponteiro/tamanho; Rust exige o tamanho mínimo derivado do header VarsFlags antes de criar `VarsFlagsView`. O teste lê o recorde inicial através da página resolvida pelo `pageInfo`, avalia o Pokémon da Party nativa usando uma fixture do membro de alturas da Pokédex e chama a rotina nativa de atualização do recorde. Por fim, confirma que o fator calculado a partir da personalidade/IVs foi persistido no campo de `VarsFlags` correto. O mesmo teste verifica contagem/capacidade da Party e lê espécie, personalidade e IVs de um Pokémon sintético criptografado. `upstream_boxpokemon_accessor_preserves_all_32_block_shuffle_orders` percorre as 32 seleções de embaralhamento e verifica os mesmos valores após descriptografia/checksum. Esses testes exercitam os corpos upstream compilados, mas o `SaveData` e o Pokémon são fixtures sintéticas, sem ROM, save ou sessão real. Os testes do módulo `pokedex_height` também montam NARCs sintéticos e verificam a extração exclusiva do membro zero, a leitura por ID de espécie e a rejeição de contêineres inválidos, membros ausentes e tabelas truncadas.


A referência funcional Eidos foi reconsultada em `Project-Holon/eidos/main`, HEAD `0f99c7bb08a60269dc50f7076207021c08abaa59` (commit de 04/12/2026 às 06:05:02 no horário de Belém); a release pública mais recente consultada é `v0.2.7`, enquanto a branch principal já contém notas de desenvolvimento para 0.2.8. Pokémon Black/White não possui o concurso de tamanho de Platinum; portanto, nenhuma mecânica de gameplay foi transportada do Eidos. A consulta serve apenas para manter a direção de port nativo, a integridade do gerenciamento de dados e a separação entre jogo, API hospedeira e runtime. Nenhum código ou asset do Eidos foi copiado neste incremento.

**Ainda pendente:** fornecer à sessão o `SaveData` inicializado pelo jogo real e o NitroFS ligado à ROM selecionada; escolher em runtime entre `POKEDEX_DATA_NARC_PATH` e `POKEDEX_GIRATINA_DATA_NARC_PATH` conforme o estado que o jogo atribui a `Pokedex_Data_NARC_Index()`; ligar a comparação ao efeito original `TVSegment_Save_RecordsPokemonSize` e aos scripts/fluxos reais do concurso. A resolução de Party, leitura de campos escalares criptografados, acesso limitado à página VarsFlags, carregamento reutilizável do membro 0 por NitroFS/NARC e composição de avaliação/atualização do recorde estão implementados; a validação de ponta a ponta ainda usa fixtures sintéticas. O concurso ainda não está ligado a uma sessão jogável.

## Página VarsFlags e recorde do concurso de tamanho

A revisão upstream fixada declara `VarsFlags` como dois arrays consecutivos: `u16 vars[NUM_VARS]` e `u8 flags[NUM_FLAGS / 8]`. O recorde do concurso não pertence a `PlayerSave`: `SizeContest_CalcResultForPartyMon` lê `VAR_SIZE_CONTEST_RECORD` por `SystemVars_GetSizeContestRecord`, enquanto `SizeContest_UpdateRecordFromPartyMon` o grava por `SystemVars_SetSizeContestRecord`. Esses acessores usam `VarsFlags_GetVarAddress`, que calcula o índice como `varID - VARS_START`.

O Arkeon agora sincroniza os headers e os enums gerados relevantes da revisão upstream. Durante o build, `crates/pokeplatinum/build.rs` confere a declaração de `VarsFlags`, lê `NUM_FLAGS`, resolve a faixa `VARS_START..VARS_END` e localiza o identificador real `VAR_SIZE_CONTEST_RECORD`. O layout calculado é escrito em `OUT_DIR/size_contest_save_layout.rs`; nenhum ID ou offset é preenchido manualmente.

O módulo Rust `arkeon_pokeplatinum::vars_flags` expõe `vars_flags_layout` e `VarsFlagsView`. A visualização exige uma fatia de pelo menos o tamanho derivado para a página, lê e escreve variáveis de 16 bits em little-endian e rejeita IDs fora da faixa global. `size_contest_record` e `set_size_contest_record` acessam especificamente o mesmo slot usado pelo código original. Os testes cobrem o cálculo do índice/offset, truncamento, leitura e escrita do recorde e preservação dos bytes de flags e de outras áreas.

`NativeSizeContestPartyApi::vars_flags_mut` agora resolve a entrada `SAVE_TABLE_ENTRY_VARS_FLAGS` diretamente do `pageInfo` de um `SaveData *` nativo. O wrapper C valida o par `location/size` contra `SaveDataBody.data`, chama `SaveData_SaveTable` original e devolve ponteiro/tamanho; Rust valida o tamanho derivado dos headers antes de criar `VarsFlagsView`. A API não analisa um arquivo de save bruto: pressupõe que o chamador já possui um `SaveData *` inicializado e válido.

`PokedexHeightData::from_nitrofs` usa `NitroFs::read_file` e `NarcArchive::parse`, extrai e valida o membro 0 e mantém somente seus bytes em um buffer próprio. `POKEDEX_DATA_NARC_PATH` e `POKEDEX_GIRATINA_DATA_NARC_PATH` correspondem às duas entradas de `src/narc.c`; `from_platinum_nitrofs` e `from_giratina_nitrofs` selecionam esses caminhos sem duplicá-los nos chamadores. `evaluate_native_size_contest_for_party_slot_with_pokedex_data` compõe a leitura nativa da Party/BoxPokemon com VarsFlags e a tabela carregada, retornando a comparação em décimos de polegada, como `SizeContest_CalcResultForPartyMon`. `update_native_size_contest_record_for_party_slot` permanece separada e grava o fator no mesmo slot de VarsFlags, como `SizeContest_UpdateRecordFromPartyMon`.

A integração agora também expõe `FieldSystemRef` e `NativeSizeContestPartyApi::from_field_system`. O build verifica no header upstream fixado a ordem dos quatro primeiros campos do `FieldSystem` até `saveData`; o adapter C usa somente esse prefixo medido, obtém o `SaveData *` do objeto de campo e resolve Party/TVBroadcast com os acessores originais. O writer valida o `pageInfo` da entrada `SAVE_TABLE_ENTRY_TV_BROADCAST`, resolve a página por `SaveData_SaveTable`, lê espécie/gênero/idioma/jogo de origem pelos getters originais de `BoxPokemon`, preenche `TVSegment_PokemonSize` e executa a política original de `TVBroadcast_SaveSegmentData` para `TV_PROGRAM_TYPE_RECORDS`, slot 3 (`unk_C4`). O tamanho medido do segmento é 12 bytes, alinhamento 4, com offsets 0/2/3/4/8.

`evaluate_native_size_contest_and_save_tv_if_larger` combina a avaliação com o efeito Records: somente `SizeContestResult::Larger` chama o writer; igualdade ou resultado menor não altera TVBroadcast. `Ok(false)` preserva um segmento compatível ainda exibido menos de três vezes; a política permite substituí-lo quando `timesPlayed >= 3`. A atualização do recorde VarsFlags continua numa função separada, reproduzindo a divisão entre `SizeContest_CalcResultForPartyMon` e `SizeContest_UpdateRecordFromPartyMon`.

O teste integrado usa `FieldSystem`, `SaveData`, Party, VarsFlags, TVBroadcast, NARC e Pokémon sintéticos, mas chama as funções C originais para a Party, os getters de Pokémon, a resolução de SaveTable e a política de TV. Ele verifica o segmento Records, o timestamp recebido, a preservação/substituição por `timesPlayed` e que uma avaliação menor não dispara o efeito. A CI 1420 passou em Linux e Windows (testes, ABI e Clippy) e compilou o runtime/ABI Android arm64; Android foi cross-compilado, não executado num dispositivo. Isso comprova a ponte e o comportamento sobre layouts medidos, não uma sessão jogável com ROM real.

**Integração ainda pendente no runtime real:** `TvRecordsCallbacks` recebe os serviços de timestamp, validação e atualização de checksum. O timestamp precisa ser o valor de `Date_Encode(&RTCDate)` — ano nos bits 24-31, mês 16-23, dia 8-15 e weekday nos bits baixos; `encode_tv_record_date` implementa somente essa compactação. `FrameClock` não fornece data civil, portanto o runtime ainda precisa conectar um RTC/relógio de host. Os callbacks de checksum devem usar o `SaveData *` recebido, calcular CRC16 sobre `SaveTableEntry_BodySize(entry) - 4` bytes e ler/escrever o u16 no final da página, de forma equivalente a `SaveData_Checksum`/`SaveData_SetChecksum` sem recorrer ao global `SaveData_Ptr()`. O upstream fornece `SaveData_CalculateChecksum`; seu caminho CRC usa a tabela inicializada por `InitCRC16Table` durante `System_Init`. O `arkeon-engine::GameRuntime` atual continua headless: ele não cria nem possui um `FieldSystem` C ativo, e ainda não há um bootstrap de campo/overlay que entregue esse objeto à API nativa. Ainda falta ligar os serviços de RTC/checksum ao runtime hospedeiro, criar a sessão de campo e chamar a composição a partir do fluxo/script original do concurso. Não há boot jogável nem teste com sessão/ROM real.

## Mapa real de gSaveTable medido e construído

O Arkeon agora valida a tabela original e chama as 38 funções sizeFunc de pret/pokeplatinum, em vez de usar tamanhos estimados. A revisão é fixada em 79f40c44924565dc1e88a498db9728f633dabe01. O build.rs lê gSaveTable, verifica 38 IDs sequenciais, os dois blocos e a ordem de cada função; em seguida compila cada função original em uma unidade C isolada e a chama por uma ponte agregadora C/Rust. Os headers transitivos que não fazem parte do layout salvo são atendidos por shims de parsing específicos; os tipos efetivamente embutidos em WiFiList (NITRO-DWC) têm tamanho/alinhamento verificados por static_assert.

As mesmas 38 medições foram obtidas em Linux x64 e Windows x64. A CI #1548 passou em ambas as plataformas: formatação, testes do workspace, relatório dedicado da SaveTable, verificação da fronteira C/Rust, Clippy e geração do ícone.

| ID | Bloco | Função sizeFunc original | Bruto | Página | Offset lógico |
|---:|---|---|---:|---:|---:|
| 0 | Normal | SystemData_SaveSize | 104 | 112 | 0 |
| 1 | Normal | Player_SaveSize | 44 | 52 | 112 |
| 2 | Normal | Party_SaveSize | 1.448 | 1.456 | 164 |
| 3 | Normal | Bag_SaveSize | 1.908 | 1.916 | 1.620 |
| 4 | Normal | VarsFlags_SaveSize | 940 | 948 | 3.536 |
| 5 | Normal | Poketch_SaveSize | 280 | 288 | 4.484 |
| 6 | Normal | FieldOverworldState_Size | 160 | 168 | 4.772 |
| 7 | Normal | Pokedex_SaveSize | 804 | 812 | 4.940 |
| 8 | Normal | Daycare_SaveSize | 488 | 496 | 5.752 |
| 9 | Normal | PalPad_SaveSize | 2.176 | 2.184 | 6.248 |
| 10 | Normal | MiscSaveBlock_SaveSize | 1.932 | 1.940 | 8.432 |
| 11 | Normal | FieldOverworldSave_Size | 5.120 | 5.128 | 10.372 |
| 12 | Normal | Underground_SaveSize | 2.484 | 2.492 | 15.500 |
| 13 | Normal | BattleRegulation_SaveSize | 32 | 40 | 17.992 |
| 14 | Normal | ImageClips_SaveSize | 2.100 | 2.108 | 18.032 |
| 15 | Normal | Mailbox_SaveSize | 1.120 | 1.128 | 20.140 |
| 16 | Normal | PoffinCase_SaveSize | 800 | 808 | 21.268 |
| 17 | Normal | RecordMixedRNG_SaveSize | 264 | 272 | 22.076 |
| 18 | Normal | Journal_SaveSize | 1.120 | 1.128 | 22.348 |
| 19 | Normal | TrainerCaseSaveData_Size | 1.568 | 1.576 | 23.476 |
| 20 | Normal | GameRecords_SaveSize | 444 | 452 | 25.052 |
| 21 | Normal | SealCase_SaveSize | 368 | 376 | 25.504 |
| 22 | Normal | ChatotCry_SaveSize | 1.004 | 1.012 | 25.880 |
| 23 | Normal | BattleFrontierSave_Size | 5.672 | 5.680 | 26.892 |
| 24 | Normal | Ribbons_SaveSize | 14 | 20 | 32.572 |
| 25 | Normal | SpecialEncounter_SaveSize | 340 | 348 | 32.592 |
| 26 | Normal | GlobalTrade_SaveSize | 252 | 260 | 32.940 |
| 27 | Normal | TVBroadcast_SaveSize | 3.016 | 3.024 | 33.200 |
| 28 | Normal | Rankings_SaveSize | 3.744 | 3.752 | 36.224 |
| 29 | Normal | WiFiList_SaveSize | 2.240 | 2.248 | 39.976 |
| 30 | Normal | WiFiHistory_SaveSize | 4.088 | 4.096 | 42.224 |
| 31 | Normal | MysteryGift_SaveSize | 5.048 | 5.056 | 46.320 |
| 32 | Normal | MigratedPokemon_SaveSize | 1.696 | 1.704 | 51.376 |
| 33 | Normal | LinkContestRecords_SaveSize | 40 | 48 | 53.080 |
| 34 | Normal | UnlockedEasyChatWords_SaveSize | 8 | 16 | 53.128 |
| 35 | Normal | Email_SaveSize | 64 | 72 | 53.144 |
| 36 | Normal | WiFiPlazaQuestion_SaveSize | 8 | 16 | 53.216 |
| 37 | Boxes | PCBoxes_SaveSize | 74.192 | 74.200 | 53.252 |

A fórmula aplicada é a original de SaveTableEntry_BodySize:

\[
\text{pageSize} = \text{rawSize} + (4 - (\text{rawSize} \bmod 4)) + 4
\]

O alinhamento adiciona quatro bytes também quando o tamanho bruto já é múltiplo de quatro. O footer de cada bloco mede 20 bytes.

| Região | Soma bruta | Soma das páginas | Footer | Bytes lógicos | Setores arredondados |
|---|---:|---:|---:|---:|---:|
| Normal | 52.938 | 53.232 | 20 | 53.252 | 14 |
| Boxes | 74.192 | 74.200 | 20 | 74.220 | 19 |
| **Total** | **127.130** | **127.432** | **40** | **127.472** | **33** |

O corpo declarado por Platinum é SAVE_SECTOR_SIZE * SAVE_PAGE_MAX = 0x1000 * 32 = 131.072 bytes. Portanto, os 127.472 bytes lógicos cabem com 3.600 bytes de margem.

**Importante — 33 setores não é o tamanho do corpo:** SaveBlockInfo_Init calcula sectorsInUse arredondando cada bloco separadamente e atribui sectorStartPos cumulativamente. Porém, SaveData_SaveOffset calcula o endereço de escrita a partir de blockInfo.offset (bytes lógicos), somado ao início da cópia primária ou backup; não usa sectorStartPos para inserir padding entre os blocos. A busca da revisão fixada não encontrou outros usos de sectorStartPos/sectorsInUse além da inicialização e da asserção de consistência.

A condição original GF_ASSERT(totalSectors <= SAVE_PAGE_MAX) seria acionada pelo total 33 quando PM_KEEP_ASSERTS está habilitado. Em include/global/assert.h, GF_ASSERT é compilado como no-op por padrão e só faz a chamada de falha com PM_KEEP_ASSERTS. O Arkeon preserva esse caso como debug_sector_assertion_exceeded = true, mas não rejeita o corpo lógico que cabe no buffer. Não reduz tamanhos nem altera a capacidade. A configuração de depuração upstream com PM_KEEP_ASSERTS continua apontando uma inconsistência que merece ser registrada e investigada separadamente.

**Escopo da medição:** estes números vêm das funções C originais compiladas e chamadas no ABI host x64, com resultados idênticos em Linux e Windows. Isso não substitui uma verificação de layout ARM32/ABI do hardware DS para cada tipo persistido, nem comprova a leitura de um save de usuário. A CI Android arm64 é uma cross-compilação de compatibilidade; ela não executa o teste em dispositivo nem representa o ABI ARM9 do Nintendo DS.

**Próxima verificação necessária:** comparar diretamente cada entrada e offset do mapa Rust com SavePageInfo_Init/SaveBlockInfo_Init executados em um harness C isolado, e verificar os tamanhos/offsets das estruturas persistidas sob o ABI de destino compatível com o formato DS.

## Validador do footer de bloco já reconstruído

O crate `arkeon-pokeplatinum` expõe `SaveBlockFooter::parse`. Ele recebe uma fatia que começa no primeiro byte do bloco Normal/Boxes e termina no último byte lógico do footer, sem bytes de padding de setor. Antes de interpretar os campos, compara o layout C medido do upstream com o layout Rust.

O parser valida:
- tamanho da fatia contra o campo `size` do footer;
- assinatura `SECTOR_SIGNATURE` extraída dos headers upstream;
- `saveBlockID` contra o ID esperado pelo chamador;
- CRC16 do conteúdo anterior ao footer;
- offsets dos campos dentro do footer medido.

O CRC segue o contrato `MATH_CalcCRC16CCITT` do NitroSDK: polinômio `0x1021`, estado inicial `0xFFFF`, processamento MSB-first, sem reflexão e sem XOR final. O vetor padrão `123456789` resulta em `0x29B1`.

## Leitor da imagem bruta e seleção de cópias

O módulo `arkeon_pokeplatinum::save_data_file` agora implementa `load_save_image` e `load_save_copies`. A API recebe bytes fornecidos pelo chamador e um `SaveDataPageMap` construído com os tamanhos das 38 `sizeFunc` originais; não abre caminhos, não modifica o arquivo recebido e não precisa de ROM ou save real na CI.

A leitura usa os parâmetros medidos em C para `SAVE_SECTOR_SIZE`, `SAVE_PAGE_MAX`, `PRIMARY_SECTOR_START` e `BACKUP_SECTOR_START`. Ela separa as duas regiões de 32 setores, valida os footers dos blocos Normal e Boxes no offset/tamanho do mapa e registra o motivo de cada cópia rejeitada.

A seleção reproduz o comportamento de `SaveCheckInfo_CompareCounters`, `SaveCheckInfo_CompareSectors` e `SaveData_LoadCheck` da revisão upstream fixada:
- considera o wrap de `0xFFFFFFFF` para zero nos contadores;
- compara os contadores global e de bloco para distinguir a cópia atual da obsoleta;
- trata pares inválidos, parciais e válidos separadamente;
- mantém os resultados equivalentes a `LOAD_RESULT_EMPTY`, `OK`, `CORRUPT` e `ERROR`.

Quando existe uma combinação selecionável, os bytes dos blocos escolhidos são copiados para um corpo SaveData de capacidade medida. A API também calcula o CRC16 de cada página da `gSaveTable` e retorna um relatório com a cópia escolhida e os diagnósticos por bloco/cópia. O mapa é validado antes da leitura para impedir IDs, offsets, intervalos sobrepostos ou páginas fora da capacidade.

Os testes usam exclusivamente blocos artificiais e verificam seleção primária em empate, recuperação com Normal obsoleto e Boxes atual, wrap de contador, combinação inválida, save vazio e offsets primário/backup dentro de uma imagem sintética. A CI Linux e Windows passou para esse incremento; a compilação/ligação Android arm64 é acompanhada separadamente no workflow.

O tipo `ReconstructedSaveData` preserva as páginas originais de `gSaveTable` (ID, tamanho, offset, bloco e checksum). Seu método `with_page_mut` oferece uma faixa delimitada pelo ID da tabela e recalcula tanto `page_checksums[index]` quanto `pages[index].checksum` depois do callback, mantendo os metadados sincronizados.

A integração com `arkeon-engine::GameRuntime` agora usa o ID original `SAVE_TABLE_ENTRY_PLAYER = 1`: `load_player_economy_from_save_data` passa a página reconstruída para `PlayerSaveView` e restaura Coins; `write_player_economy_to_save_data` devolve o saldo à mesma página e deixa o CRC16 atualizado. Testes de integração com páginas sintéticas verificam ida e volta do saldo, limite de Coins e recusa de uma entrada Player ausente.

**Limites atuais:** a integração continua headless e usa buffers/sessões sintéticos; ainda não foi confrontada com um arquivo `.sav` retail de usuário nem está ligada ao `FieldSystem` e à primeira cena do jogo. `SaveCheckFooter`, seleção de cópias, leitura/staging dos extras e a camada de reconstrução de imagem possuem implementação. O `SaveData_Init` original agora aceita `LOAD_RESULT_EMPTY` e `LOAD_RESULT_OK`: para EMPTY executa `SaveData_Clear`/`SaveTable_Clear`; para OK executa `SaveDataState_Load` e `SaveDataExtra_LoadCheck`, preservando os resultados Frontier/Video. Os caminhos de recuperação `CORRUPT`/`ERROR` continuam fail-closed no inicializador original, embora o parser de imagem já classifique e diagnostique esses estados. A gravação inicial completa de jogo novo, a sequência de gravação dos blocos Normal/Boxes e a coordenação transacional dos extras/espelhados com o bloco principal e `MiscSaveBlock` continuam pendentes. Nenhum arquivo de save, ROM ou dado extraído foi colocado no repositório.

## Execução original de SaveData_Clear / SaveTable_Clear

A fixture em `crates/engine/src/platinum_pc_boxes_tests.rs` prepara um `SaveData` com tamanho C medido, monta `pageInfo`/`blockInfo` com o mapa derivado das 38 `sizeFunc` originais e chama o corpo original de `SaveData_Clear`, que chama `SaveTable_Clear`. O harness não reimplementa a limpeza nem a iteração: apenas monta uma tabela local de thunks que encaminha cada linha ao wrapper original correspondente.

A execução precisa de heap Platinum, NitroFS sintético para `PCBoxes_Init`, RTC e VBlank determinísticos para `SystemData_Clear`/`Underground_Init`, MT19937 determinístico para `SpecialEncounter_Init`, identidade Nitro-DWC offline para `WiFiList_Init` e o binding de callback original de PC Boxes. O teste valida os campos `isNewGameData`/`fullSaveRequired`, os 38 offsets/tamanhos, o CRC16 das sete páginas que o gravam, o CRC32/ID pseudo DWC, PC Boxes e um canário após `sizeof(SaveData)`.

A CI [#48878467110](https://github.com/CarlosCosta07-s/Arkeon/actions/runs/48878467110) passou Linux, Windows e SDL3/OpenGL. Android arm64 ainda estava em execução quando esta revisão foi escrita. Esta é evidência de `SaveData_Clear`/`SaveTable_Clear` no harness host; não é evidência de `SaveData_Init` nem de boot jogável.

## Execução original de SaveData_Init e ownership no GameRuntime

O build agora extrai o corpo original de `SaveData_Init` da revisão Platinum fixada, mantendo as decisões e a ordem do código upstream. A adaptação host substitui somente a publicação do ponteiro global por um binding TLS restaurável, encaminha o layout de páginas às mesmas `sizeFunc`/metadados medidos e encaminha `SaveData_Clear` ao dispatcher das 38 initFunc originais.

Antes de entrar no corpo definitivo, `Arkeon_SaveData_Init_Preflight` aloca um objeto descartável no heap SAVE, prepara os metadados originais e executa o `SaveData_LoadCheck` original sobre o backup CARD. Os únicos resultados aceitos são `LOAD_RESULT_EMPTY` e `LOAD_RESULT_OK`; `CORRUPT` e `ERROR` continuam bloqueados antes do corpo completo, pois a recuperação ainda não está integrada. O resultado é comparado novamente com o `LoadCheck` executado pelo próprio `SaveData_Init`, evitando que uma mudança entre o preflight e a inicialização seja aceita silenciosamente.

No caminho `EMPTY`, o corpo original chama `SaveData_Clear`/`SaveTable_Clear` e inicializa as 38 páginas. No caminho `OK`, ele executa `SaveDataState_Load` e `SaveDataExtra_LoadCheck` originais. A ponte exige que a leitura dos blocos Normal/Boxes tenha sucesso e que o carregamento dos extras seja executado; os resultados Frontier e Video são preservados no objeto Rust para a camada de jogo. O objeto é descartado se o carregador Normal/Boxes falhar ou se o resultado de `LoadCheck` divergir do preflight.

`arkeon-pokeplatinum::save_data_init::SaveDataInitSession` possui a alocação C, expõe somente páginas com ID/offset/tamanho validados contra `SaveDataBody.data`, vincula `SaveData_Ptr` em uma closure thread-local restaurável e devolve a alocação ao heap Platinum em `Drop`. `SaveDataInitEmptySession` permanece como alias de compatibilidade. O tipo é transferível entre threads sob posse exclusiva, mas não é compartilhável; `GameRuntime` serializa o slot com `Mutex` e libera o SaveData antes do reset dos heaps.

A API `GameRuntime::initialize_platinum_save_data` orquestra a ordem: exige `LoadingGameData`, `InitSystem` e `InitRTC` concluídos, NitroFS, sessão ARM9/OS lock pool, backup CARD e OS tick; prepara a identidade Nitro-DWC pseudo local e o callback original de `PCBoxes_Init` para o caminho de novo jogo, semeia MT19937 e o contador do Underground, executa `SaveData_Init` original sob as bindings da sessão e transfere o objeto ao runtime. `initialize_platinum_empty_save` permanece como nome de compatibilidade. Esse DWC é offline/local: não equivale a autenticação Nintendo nem a serviços WFC.

As fixtures host cobrem os dois caminhos suportados. `original_savedata_init_classifies_an_erased_backup_and_builds_a_new_game` valida `EMPTY`, presença física do chip sem dados persistidos, flags de novo jogo/full-save, as 38 páginas, registro DWC, dados PC Boxes e ownership no runtime; o teardown libera o bloco somente depois de `Stopped`. `original_savedata_state_load_reads_normal_and_boxes_from_a_valid_save` valida footers e CRCs dos setores primário/backup, executa as rotinas originais de leitura e, em seguida, chama o `SaveData_Init` completo com uma imagem sintética válida. O teste confirma o saldo de moedas da página Player, conteúdo do bloco Boxes, resultados Frontier/Video, `dataExists`, flags de save existente, transferência da alocação ao `GameRuntime`, binding thread-local e liberação após `Stopped`. Isso ainda usa uma imagem sintética em layout retail; não é uma validação com arquivo de save retail de usuário. A gravação inicial no CARD, recuperação `CORRUPT/ERROR`, integração com `FieldSystem`, título e gameplay continuam pendentes.

## SaveCheckFooter e gExtraSaveTable

A revisão fixada de Platinum também persiste seis entradas fora da tabela principal, por meio de `gExtraSaveTable`. O build agora extrai a tabela e o enum original, confere a ordem sequencial e resolve os setores relativos à região primária/backup. Os setores medidos a partir de `SAVE_PAGE_MAX = 32` são 32, 35, 36, 38, 40 e 42.

As seis entradas usam três funções de tamanho únicas, compiladas diretamente das fontes da revisão upstream: `HallOfFame_SaveSize`, `BattleHallWinRecords_SaveSize` e `BattleRecording_SaveSize`. O teste consulta essas funções C no host; não mantém tamanhos estimados ou copiados manualmente. O manifesto gerado liga cada ID à função e ao setor correspondentes.

O parser `SaveCheckFooter` valida o layout C/Rust medido do footer de 16 bytes, assinatura, tamanho do payload, ID extra e CRC16 sobre o payload mais os primeiros 14 bytes do footer. O construtor sintético usa a mesma cobertura de checksum. Os testes exercitam round-trip, payload vazio, truncamento e adulterações de campos.

`load_save_extra_copies` e `load_upstream_extra_save_image` inspecionam as cópias primária/backup, reportam a validade de cada uma e escolhem a cópia válida com o contador mais recente, incluindo o wrap de `0xFFFFFFFF` para zero. A API de nível upstream aceita somente o ID e obtém setor/tamanho das funções e metadados medidos no build.

`stage_save_extra_image` e `stage_upstream_extra_save_image` preparam a atualização em uma cópia da imagem fornecida, sem modificar a origem nem gravar em disco. Elas verificam que o payload tem exatamente o tamanho retornado pela `sizeFunc`, avançam o contador com wrap u32, criam um footer válido e colocam os mesmos bytes nas duas cópias. O plano inclui a ordem observada em `SaveDataExtra_Save`: se a cópia ativa é Backup, Primary é gravada antes de Backup; se a ativa é Primary, Backup vem primeiro. A escrita física e a substituição transacional do arquivo ainda não fazem parte desta API.

**Limite explícito:** `SaveDataExtra_SaveMirror` ainda não está implementado. Ele depende das chaves `currKey`, `oldKey` e `keyFlag` mantidas pelo `MiscSaveBlock`, da sequência `ARNG_Next` e de uma política distinta de gravação de uma única cópia. A lógica de `SaveDataExtra_Mirror` também precisa ser reproduzida antes de anunciar suporte completo a Battle Recordings ou a qualquer fluxo que use o espelho. Estas APIs não substituem a gravação dos blocos Normal/Boxes nem conectam ainda o save ao bootstrap jogável.

Todos os novos casos usam somente buffers inventados e tamanhos medidos das funções originais; não foi adicionado ROM, save real, firmware, NARC extraído ou asset ao repositório.

## Próximos passos de implementação

1. Integrar os caminhos `CORRUPT/ERROR` com recuperação original e política fail-safe, sem stubs de sucesso.
2. Implementar a gravação inicial completa para saves novos e a sequência original `SaveData_Save` dos blocos Normal/Boxes, incluindo validação/readback.
3. Coordenar as seis entradas de `gExtraSaveTable` com o bloco principal e as chaves de `MiscSaveBlock`; implementar também `SaveDataExtra_SaveMirror` e sua política de escrita de cópia única.
4. Definir um lock de sessão/caminho para impedir escritores concorrentes entre a verificação do snapshot e a troca atômica do arquivo `.sav`.
5. Conectar o `SaveData` validado ao `FieldSystem` e ao fluxo de overlays antes da primeira cena/tela de título.
6. Validar layouts persistidos sob ABI ARM32 compatível com Nintendo DS; a CI Android arm64 não substitui essa verificação.

ROMs, saves reais e dados extraídos permanecem fora do Git, CI e releases. Testes usam buffers sintéticos que não reproduzem dados proprietários de uma partida.


## CARD save: leitura e gravação originais

A camada host já exercita as rotinas C originais SaveData_CardBackupType, SaveData_CardLoad e SaveData_CardSave a partir de uma sessão GameRuntime que possui o mapa ARM9 e o arquivo .sav. A gravação preserva o callback CB_SaveComplete, o sinal sSaveComplete e a máquina SaveData_CardSave_Main. Como o backend host conclui inline a operação CARD async, o loop de SaveData_CardSave encerra imediatamente após a callback; não há worker DMA/ARM7 nem temporização do hardware real.

O teste usa payloads sintéticos. Ele verifica write/readback, CARD_GetResultCode depois de CARD_UnlockBackup e a devolução do lock ID ARM9. Os caminhos de erro que abrem telas dependentes de VBlank são fail-closed no probe headless. Isso não é execução de SaveData_Init nem do sistema completo de save.

## Atualização de cobertura host-safe (11/12/2026)

A lista `HOST_SAFE_SAVE_TABLE_INIT_FUNCTIONS` do build habilita 37 das 38 `initFunc` da tabela principal. O teste `original_self_contained_initializers_execute_with_page_bounds` em `crates/pokeplatinum/src/lib.rs` cobre os inicializadores sem serviços de sessão, cada um com tamanho derivado da `sizeFunc` original e canários de limite. `PCBoxes_Init` (ID 37) é validado em fixture de integração do engine por callback original vinculado à thread. O único ID não habilitado é:

- **ID 29 — `WiFiList_Init`:** habilitado com o corpo original de Platinum e o helper `sub_02039034`. O adaptador host implementa o subconjunto persistido offline de `DWCUserData`: layout de 64 bytes, ID pseudo local, gamecode `ADAJ`, CRC32 e `DWC_ACC_USERDATA_DIRTY`. Testes verificam o CRC por implementação independente, os campos, os 32 registros e os limites de página. Não fornece identidade Nintendo autenticada nem APIs de rede, login ou matchmaking.

**ID 37 — `PCBoxes_Init`:** executa o corpo original e inicializa `BoxPokemon`, wallpapers e nomes via `MessageLoader_Init/Get/Free`, além de chamar `SaveData_SetFullSaveRequired`. O dispatcher da SaveTable encaminha a entrada para a unidade C original por callback thread-local; `PcBoxesInitThreadBinding` restaura bindings aninhados, e o reset de máquina limpa o callback. A fixture do engine ativa heap Platinum, NitroFS sintético e `SaveDataThreadBinding`, executa a entrada 37 pelo dispatcher e verifica os 540 Pokémon, 18 nomes, wallpapers, `fullSaveRequired`, fechamento do arquivo, liberação do heap e canário de página.

A cobertura atual é 38/38 `initFunc`; a sequência original `SaveData_Init` → `SaveData_Clear` → `SaveTable_Clear` é executada para backup apagado, e o caminho original `SaveData_Init` → `SaveDataState_Load` → `SaveDataExtra_LoadCheck` foi exercitado com uma imagem válida sintética. A fixture Empty usa o mapa real derivado das `sizeFunc` da revisão fixada e os serviços ativos de heap Platinum, CARD, NitroFS sintético, RTC/RNG, identidade Nitro-DWC pseudo local e PC Boxes original. Ela verifica as 38 páginas, CRC16, CRC32 DWC, 32 slots de amigos, 540 BoxPokemon/18 nomes, ownership no `GameRuntime` e retorno do heap à capacidade inicial no teardown. A fixture OK valida os blocos Normal/Boxes, o saldo da página Player, os status dos extras e o ownership/liberação do objeto válido. O suporte DWC é offline/local: não equivale a autenticação Nintendo nem a serviços WFC. Os caminhos de recuperação `CORRUPT/ERROR`, a gravação inicial completa no CARD, a gravação transacional dos extras e a integração com `FieldSystem`/primeira cena seguem pendentes.

A execução [GitHub Actions #48908580381](https://github.com/CarlosCosta07-s/Arkeon/actions/runs/48908580381) passou Linux, Windows, SDL3/OpenGL e Android arm64. Os jobs host passaram por testes, ABI C/Rust, Clippy e auditoria de símbolos isolados de `NitroMain`; Android compilou a biblioteca nativa e montou o APK diagnóstico. O APK não executa `NitroMain`, não carrega a ROM e não foi validado em aparelho físico. A CI cobre os caminhos sintéticos Empty/OK de SaveData; não prova boot jogável, tela de título ou gameplay.

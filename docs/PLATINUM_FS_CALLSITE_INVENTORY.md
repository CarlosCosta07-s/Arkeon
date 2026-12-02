# Inventário de callsites Nitro FS em Pokémon Platinum

## Fonte e revisão

- Repositório: https://github.com/pret/pokeplatinum
- Revisão fixada pelo Arkeon: `79f40c44924565dc1e88a498db9728f633dabe01`
- Código do sistema: [src/system.c](https://github.com/pret/pokeplatinum/blob/79f40c44924565dc1e88a498db9728f633dabe01/src/system.c)
- NARC: [src/narc.c](https://github.com/pret/pokeplatinum/blob/79f40c44924565dc1e88a498db9728f633dabe01/src/narc.c)
- Pokémon: [src/pokemon.c](https://github.com/pret/pokeplatinum/blob/79f40c44924565dc1e88a498db9728f633dabe01/src/pokemon.c)
- Overlay: [src/game_overlay.c](https://github.com/pret/pokeplatinum/blob/79f40c44924565dc1e88a498db9728f633dabe01/src/game_overlay.c)

## Call sites encontrados

| API Nitro FS | Evidência no Platinum | Papel |
| --- | --- | --- |
| `FS_Init(1)` | `src/system.c` | Inicializa o subsistema com DMA padrão. `NitroFsArchiveSession::init` modela esse estado em Rust; o símbolo C e o objeto guest archive `rom` ainda faltam. |
| `FS_GetTableSize()` | `src/system.c` | Calcula a reserva FAT/FNT. API Rust guardada por FS_Init em `NitroFsRuntime::get_table_size`; a fórmula é `align_up(FAT + FNT + 32, 32)`. |
| `FS_LoadTable(ptr, size)` | `src/system.c` | Carrega FAT/FNT na Main Arena. `NitroFsArchiveSession::load_tables_from_main_arena` já reserva o bloco no `PlatinumHeapRuntime` e copia com alinhamento 32; `load_table_view_into` mantém lease e `unload_tables_from_main_arena` devolve a reserva em LIFO. Falta a chamada C e ligar o estado ao wire `FSArchive`. |
| `FS_InitFile(&file)` | `src/system.c`, `src/pokemon.c`, `src/narc.c`, `src/game_overlay.c` e outros | `NitroFsFileRuntime::init_file` reproduz os campos alterados pelo SDK fixado (links, fila, `arc`, `command`, `stat`) e preserva `error`, `prop` e `arg`. Isso atualiza um `FsFileWire` Rust passado por referência; a FFI que lerá/escreverá o objeto guest real ainda falta. |
| `FS_OpenFile(&file, path)` | `src/system.c`, `src/pokemon.c`, `src/narc.c`, aplicações de mapa, etc. | O runtime Rust liga FNT path→File ID→`FS_OpenFileFast`, mantendo o token ROM configurado e preenchendo os offsets absolutos FAT em `prop.file`; não há símbolo C exportado ainda. |
| `FS_ConvertPathToFileID(&id, path)` | Superfície pública NitroSDK, sem callsite direto adicional confirmado na revisão de Platinum pesquisada. | `NitroFsFileRuntime::convert_path_to_file_id` emite o par wire `{arc, file_id}` usando o token ROM configurado; a sessão Rust também possui um ID interno com sessão/geração. O símbolo C ainda falta. |
| `FS_GetLength(&file)` | `src/system.c` | `NitroFsFileRuntime::get_length` aplica `bottom - top` nos campos do `FsFileWire`, como o helper inline do SDK. |
| `FS_ReadFile(&file, dst, len)` | `src/system.c`, `src/pokemon.c`, `src/narc.c`, aplicações de mapa, etc. | `NitroFsFileRuntime::read_file` atualiza args, estados BUSY/SYNC, resultado e cursor absoluto; preserva retorno curto no EOF. Buffer guest ainda precisa ser entregue pela futura FFI. |
| `FS_SeekFile(&file, offset, FS_SEEK_SET)` | `src/pokemon.c`, `src/narc.c` | `NitroFsFileRuntime::seek_file` aplica SET/CUR/END sobre offsets absolutos e clamp `[top, bottom]`, sem inventar um comando de archive. |
| `FS_CloseFile(&file)` | `src/system.c`, `src/pokemon.c`, `src/narc.c`, aplicações de mapa, etc. | `NitroFsFileRuntime::close_file` remove o handle, limpa `arc`, define `command=INVALID` e limpa IS_FILE/IS_DIR. O símbolo C ainda falta. |

O caminho de boot de `src/boot.c` também consulta o endereço da imagem do arquivo para a operação especial `RebootAndLoadROM`; essa rotina não deve ser confundida com o fluxo normal de abrir recursos NitroFS.

## Estado da ponte síncrona FSFile

Em 02/12/2026 foi acrescentado `arkeon_engine::nitro_fs_file_runtime::NitroFsFileRuntime`. A camada recebe `FsFileWire` por referência Rust e associa as operações ao `NitroFsFileRegistry`:

- cobre init, conversão de caminho, open por caminho/FAST, read, seek, length, position e close;
- preserva os campos que o NitroSDK não zera em `FS_InitFile`;
- registra os offsets FAT absolutos em top/bottom/pos;
- termina o open FAST com o comando interno OPENFILEDIRECT, como a implementação fixada;
- reproduz BUSY/SYNC/result e leitura curta no EOF.

A fachada `GuestNitroFsFileBridge` agora lê/grava o objeto FSFile mapeado, lê caminho NUL-terminated, escreve/lê o par FSFileID wire e transfere para o buffer guest após validar seu intervalo. Testes sintéticos cobrem o caminho completo path→ID→open→read→seek→close e garantem que buffer inválido não avance o cursor.

Isso ainda não é a ABI NitroSDK. O novo `NitroFsGuestContext` compõe uma `NitroFsArchiveSession` com o `GuestMemoryMap` e fornece uma única API Rust para FS_Init/archive/tabelas e operações FSFile guest. Todas as operações de arquivo usam o registry e leases da sessão principal; o teste sintético exercita path→ID→open FAST→read→seek→close→unregister e também abertura direta de uma subfaixa ROM com read/close. `FS_OpenFileDirect` agora percorre o runtime, a ponte guest e o contexto, preservando top/bottom/index no wire e validando a faixa pelo registry; a implementação ainda atende somente o archive ROM principal. O contexto ainda não é criado pelo bootstrap sobre a RAM real do jogo, e não exporta símbolos C. A ABI C precisa adaptar ponteiros nativos do processo para objetos/slices Rust sem confundi-los com os tokens guest u32 guardados nos wires. Permanecem pendentes a FFI C exportada, escrita, arquivos de memória através do wire e I/O assíncrono/overlays. Nenhum boot ou jogo jogável foi comprovado por esta etapa.

## Caminho de overlays

`src/game_overlay.c` usa funções de nível superior, além do FSFile:
- `FS_LoadOverlayInfo`;
- `FS_LoadOverlayImage` no caminho síncrono;
- `FS_LoadOverlayImageAsync` seguido por `FS_WaitAsync` no caminho assíncrono;
- `FS_CloseFile` após a espera;
- `FS_StartOverlay` apenas depois da imagem estar carregada.

A análise do NitroSDK fixado em Platinum também identificou o ciclo de encerramento por `FS_EndOverlay` e as funções de descarregamento da imagem/overlay. Esses contratos permanecem separados da leitura comum de arquivos.

## Prioridade de implementação

### Primeira superfície necessária

1. Inicialização/tabelas: sessão Rust já modela `FS_Init`, `FS_GetTableSize`, `FS_LoadTable` e reserva o buffer FAT/FNT na Main Arena do `PlatinumHeapRuntime`; faltam os símbolos C e o objeto guest archive `rom`/ponteiro da tabela no wire `FSArchive`.
2. Objeto: `FS_InitFile`.
3. Caminho/ID: `FS_OpenFile` e conversão caminho→FAT File ID já modelada em Rust por `convert_path_to_file_id` + `open_main_rom_file_id` para o archive ROM principal; os símbolos C ainda faltam.
4. Consultas: `FS_GetLength` e, quando o código inline exigir, `FS_GetPosition`.
5. Dados: `FS_ReadFile` e `FS_SeekFile`.
6. Encerramento: `FS_CloseFile`.

O registry Rust já associa identidades numéricas FSFile a handles de sessão; o `FsArchiveTokenRegistry` é compartilhado pelo runtime e pela sessão e protege o ciclo de vida com leases. `NitroFsGuestContext` compõe o contexto único de sessão + memória guest, e `with_guest_files` garante que a ponte use essa mesma tabela; o lease persistente bloqueia unload/unregister enquanto um arquivo continua aberto. A sessão carrega FAT/FNT na Main Arena por handle de reserva, com unload LIFO validado. O modelo wire host possui asserts C/CI de tamanho e offsets. Ainda faltam ligar o bootstrap à RAM real do jogo, adaptar ponteiros C nativos sem os confundir com tokens guest, exportar as funções NitroFS, atualizar os campos inline/status pela ABI e comparar manualmente o wire model com os headers externos do SDK, conforme `HOST_FILE_SYSTEM_AUDIT.md`.

### Segunda superfície

- `NitroFsFileRegistry` oferece `open_rom_range(start, end)` para uma janela contida em uma entrada FAT e `create_file_from_memory(Vec<u8>)` com propriedade do buffer pelo Arkeon;
- `NitroFsArchiveSession::convert_path_to_file_id` + `open_main_rom_file_id` oferecem IDs Rust vinculados a token guest, sessão e geração; `convert_path_to_wire_file_id` + `open_main_rom_wire_file_id` também cobrem o par `FSFileID { arc: u32, file_id: u32 }` de oito bytes, validado por asserts C/Rust;
- ainda faltam os símbolos C `FS_ConvertPathToFileID`/`FS_OpenFileFast`/`FS_OpenFileDirect`, a integração dos ponteiros nativos ao wire `FSArchive` e abertura por archives arbitrários; o formato wire não carrega geração e só é válido durante a vida do archive de origem;
- `NitroFsArchiveSession::open_main_rom_direct` e `NitroFsGuestContext::open_file_direct` modelam a seleção e a transição wire de `FS_OpenFileDirect` para o archive ROM principal: hint válido autoritativo, busca pela primeira entrada FAT quando o hint está fora da tabela e abertura do arquivo completo quando a faixa coincide com a extensão FAT. A ponte grava os campos `arc`, `arg.openfiledirect` e `prop.file` no FSFile guest. Ainda faltam a resolução de archives arbitrários, o thunk C para receber `FSArchive *` nativo e a exportação do símbolo NitroSDK;
- diretórios e mudança de diretório;
- leitura/escrita assíncrona, cancelamento e estados busy/result;
- carregamento de overlays e integração com o dispatcher Nitro OS.

As buscas nesta revisão não encontraram callsites explícitos para `FS_OpenFileFast`, `FS_WriteFile` ou as funções de diretório. Isso não prova que nunca sejam alcançadas por código inline, bibliotecas ou overlays; elas permanecem necessárias para a paridade mais ampla, mas não devem bloquear a primeira lista se a closure de símbolos mostrar que não são chamadas no boot inicial.

## Estado

O Arkeon tem uma sessão Rust composta que modela FS_Init, tamanho/carregamento FAT/FNT e reserva a Main Arena através do heap Platinum existente; o registry FSFile e o registry guest FSArchive usam handles/leases. Não há ainda símbolos C Nitro FS exportados, objeto guest archive rom ligado ao wire C, campos FSFile atualizados pela borda, dispatcher assíncrono ou boot real de Platinum. O inventário orienta a ordem, não declara compatibilidade concluída.

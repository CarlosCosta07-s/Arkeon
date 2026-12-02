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
| `FS_Init(1)` | `src/system.c` | Inicializa o subsistema com DMA padrão. Modelo de estado/DMA já existe em `NitroFsRuntime::init`; falta o símbolo C e o archive `rom`. |
| `FS_GetTableSize()` | `src/system.c` | Calcula o espaço necessário para tabelas FAT/FNT/arquivos. API Rust guardada por FS_Init em `NitroFsRuntime::get_table_size`. |
| `FS_LoadTable(ptr, size)` | `src/system.c` | Carrega as tabelas para a Main Arena. Cópia FAT/FNT alinhada e limitada já existe em `NitroFsRuntime::load_tables_into`; `load_table_view_into` oferece visão emprestada e `unload_tables` invalida só metadados. Falta ligar o ponteiro da Main Arena via ABI C e ao estado do FSArchive. |
| `FS_InitFile(&file)` | `src/system.c`, `src/pokemon.c`, `src/narc.c`, `src/game_overlay.c` e outros | Inicializa o objeto FSFile antes do uso. |
| `FS_OpenFile(&file, path)` | `src/system.c`, `src/pokemon.c`, `src/narc.c`, aplicações de mapa, etc. | Abre caminhos do NitroFS. |
| `FS_GetLength(&file)` | `src/system.c` | Tamanho do arquivo, usado para alocação. |
| `FS_ReadFile(&file, dst, len)` | `src/system.c`, `src/pokemon.c`, `src/narc.c`, aplicações de mapa, etc. | Leitura parcial ou integral. |
| `FS_SeekFile(&file, offset, FS_SEEK_SET)` | `src/pokemon.c`, `src/narc.c` | Posicionamento para leitura de cabeçalhos e membros NARC. |
| `FS_CloseFile(&file)` | `src/system.c`, `src/pokemon.c`, `src/narc.c`, aplicações de mapa, etc. | Fecha e invalida o arquivo. |

O caminho de boot de `src/boot.c` também consulta o endereço da imagem do arquivo para a operação especial `RebootAndLoadROM`; essa rotina não deve ser confundida com o fluxo normal de abrir recursos NitroFS.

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

1. Inicialização/tabelas: modelo Rust para `FS_Init`, `FS_GetTableSize`, `FS_LoadTable` já existe em `NitroFsRuntime`; faltam os símbolos C, archive `rom` e ligação ao buffer Main Arena de Platinum.
2. Objeto: `FS_InitFile`.
3. Caminho: `FS_OpenFile`.
4. Consultas: `FS_GetLength` e, quando o código inline exigir, `FS_GetPosition`.
5. Dados: `FS_ReadFile` e `FS_SeekFile`.
6. Encerramento: `FS_CloseFile`.

O registry Rust já associa identidades numéricas FSFile a handles de sessão; o novo `FsArchiveTokenRegistry` valida tokens guest e protege o ciclo de vida com leases. O modelo wire host já possui asserts C/CI de tamanho e offsets. Ainda faltam ligar os dois registries ao runtime e à borda C, criar o archive `rom`, atualizar os campos inline/status e comparar manualmente o wire model com os headers externos do SDK, conforme `HOST_FILE_SYSTEM_AUDIT.md`.

### Segunda superfície

- registrar/resolver `FSFileID.arc`/`FSFile.arc` pelo `FsArchiveTokenRegistry`, mantendo lease durante o arquivo aberto;
- abrir por ID completo `FSFileID`/archive e por intervalo `FS_OpenFileDirect`;
- arquivos temporários `FS_CreateFileFromMemory`/operações de escrita;
- diretórios e conversão de caminhos;
- leitura e escrita assíncronas, cancelamento e estado busy/result;
- carregamento de overlays e integração com o dispatcher Nitro OS.

As buscas nesta revisão não encontraram callsites explícitos para `FS_OpenFileFast`, `FS_WriteFile` ou as funções de diretório. Isso não prova que nunca sejam alcançadas por código inline, bibliotecas ou overlays; elas permanecem necessárias para a paridade mais ampla, mas não devem bloquear a primeira lista se a closure de símbolos mostrar que não são chamadas no boot inicial.

## Estado

O Arkeon tem um runtime Rust composto que modela FS_Init, tamanho/carregamento FAT/FNT, registry FSFile por sessão, adaptador síncrono e parser de overlays. Não há ainda símbolos C Nitro FS exportados, archive rom ativo, campos FSFile atualizados pela borda, dispatcher assíncrono ou boot real de Platinum. O inventário orienta a ordem, não declara compatibilidade concluída.

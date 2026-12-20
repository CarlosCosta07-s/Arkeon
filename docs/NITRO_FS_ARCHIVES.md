# Registry de tokens guest para FSArchive

## Motivação e referência

O campo `FSFile.arc` no Nintendo DS representa um endereço guest de `FSArchive`. O wire model C do Arkeon mantém esse campo como u32, porque um ponteiro de 32 bits do DS não pode ser tratado como ponteiro nativo num host x64.

O Eidos continua sendo a referência de comportamento para o ciclo de vida de arquivos e archives; sua implementação não foi copiada. Para Platinum, a superfície pública observada em `include/nitro/fs/file.h` inclui `FSFileID { FSArchive *arc; u32 file_id; }`, e `FS_OpenFileFast`/ `FS_OpenFileDirect` recebem uma referência ao archive. Portanto, resolver somente o File ID u16 do ROM principal não satisfaz o contrato completo.

## Implementação Arkeon

Módulo: `arkeon_engine::nitro_fs_archive_registry`.

### Tipos

- `GuestArchiveToken`: valor u32 não nulo e alinhado a quatro bytes, que pode ser armazenado em `FSFile.arc`.
- `NitroFsSessionKey`: chave u64 não nula fornecida pelo proprietário do runtime; correlaciona o archive com a sessão NitroFS correta.
- `ArchiveRegistrationId`: identidade monotônica de uma geração de registro. Se o mesmo endereço guest for reutilizado depois de unregister, recebe um ID diferente.
- `ArchiveBinding`: associação imutável entre token guest, sessão, tipo `MainRom` e ID de registro.
- `FsArchiveLease`: retém uma referência Arc ao binding enquanto um consumidor usa o archive.

### Operações

`register_main_rom(token, session_key)` registra a associação do cartucho principal. Rejeita token já registrado e uma segunda ROM principal na mesma sessão.

`resolve(token)` faz consulta pontual e devolve os metadados da associação. Como não retém a associação, não deve ser usada para uma operação longa ou concorrente.

`acquire(token)` devolve um lease. A futura ponte C/runtime deve manter esse lease durante a vida de cada arquivo aberto ou operação que dependa do archive.

`unregister_main_rom(token, session_key)` remove o binding lógico apenas quando a chave confere e não existem leases ativos. A chamada não altera memória guest.

Na sessão composta, `register_main_rom_wire(token, memory)` registra o binding e grava em uma região `GuestMemoryMap` um FSArchive zerado com nome `rom` e flag `REGISTER`. Se o intervalo guest for inválido, o binding recém-criado é removido. `configure_main_rom_wire_image(memory)` preenche base zero, offsets/tamanhos de origem FAT/FNT e os backups correspondentes a partir do header validado do cartucho. Esse passo não instala callbacks, não marca `LOADED` nem `TABLE_LOAD`, e recusa um wire já carregado ou com tabelas em memória. `unregister_main_rom_wire(memory)` valida a estrutura, exige ausência de arquivos/leases/tabelas em uso, limpa nome/links/flag e remove o binding; se o registry recusar a remoção, restaura o wire anterior. Nenhuma dessas operações reserva Main Arena ou implementa a lista global interna do NitroSDK.

### Garantias

- Não converte tokens guest em ponteiros nativos.
- Não armazena endereços de host em objetos FSFile/FSArchive do jogo.
- Recusa token zero ou sem alinhamento de palavra.
- Recusa dois registros no mesmo token.
- Recusa dois archives ROM principais na mesma sessão.
- Isola unregister por chave da sessão proprietária.
- Impede unregister enquanto qualquer lease Arc estiver ativo.
- Não reutiliza o ID da geração de registro ao reciclar um endereço guest.
- Esgotamento do contador retorna erro, sem wrap.

## Testes sintéticos

O módulo testa tokens nulos/desalinhados, chaves inválidas, registro/resolução, duplicidades, isolamento de sessão, leases ativos, unregister, endereço reutilizado com nova geração e múltiplos leases simultâneos.

Nenhum ponteiro C é desreferenciado pelos testes e nenhum dado de ROM é incorporado ao repositório.

## FSFileID vinculado ao archive ROM

A sessão exporta `convert_path_to_file_id(path)` e `open_main_rom_file_id(address, id)`. O tipo `NitroFsArchiveFileId` guarda quatro identificadores, sem ponteiros:
- `GuestArchiveToken`: token guest correspondente ao campo `FSFileID.arc` do wire;
- `file_id`: entrada FAT resolvida pelo FNT;
- `NitroFsSessionKey`: sessão que realizou a conversão;
- `ArchiveRegistrationId`: geração monotônica do binding do archive.

A abertura verifica sessão, token e geração antes de criar o handle do FSFile. Assim, um ID não pode atravessar sessões nem voltar a ser aceito depois de remover e registrar novamente o mesmo token guest. A operação usa a lease do archive durante a associação do handle, que permanece protegido até o FSFile fechar.

Este é suporte Rust-side para `FS_ConvertPathToFileID` e `FS_OpenFileFast` no archive ROM principal. A representação wire C/Rust de oito bytes está declarada e medida; ainda faltam os símbolos C que chamam essas operações, archives arbitrários e a assinatura ABI completa de `FS_OpenFileDirect`.

## Wire FSFileID de oito bytes

O modelo C original do Arkeon define `FSFileID { u32 arc; u32 file_id; }` no header `crates/pokeplatinum/shims/nitro/fs/file.h`. O probe C valida tamanho 8, alinhamento 4, `arc` no offset 0 e `file_id` no offset 4.

No lado Rust, `FsFileIdWire` usa `#[repr(C)]` com os mesmos dois campos. A sessão oferece:
- `convert_path_to_wire_file_id(path)`: resolve o caminho pelo FNT e devolve o par wire;
- `open_main_rom_wire_file_id(address, wire)`: valida o token `arc` contra o archive ROM atualmente registrado, valida que o File ID cabe no índice FAT suportado e abre o FSFile sob uma lease.

O endereço guest permanece um token u32. Nunca é convertido para ponteiro nativo nem desreferenciado.

**Limite inerente ao wire Nintendo:** os oito bytes não carregam chave de sessão nem geração do registro. Assim, o adaptador valida o token atualmente registrado, mas não consegue distinguir um wire antigo se o mesmo endereço guest for reutilizado para um novo archive. O identificador Rust interno `NitroFsArchiveFileId` acrescenta sessão e `ArchiveRegistrationId` e rejeita IDs antigos mesmo após reutilização do token. O wire deve ser tratado como válido somente durante a vida do objeto FSArchive que o originou.

Essa fatia fornece a representação e conversão Rust↔wire, não exporta ainda os símbolos C `FS_ConvertPathToFileID` ou `FS_OpenFileFast`.

## O que ainda não está conectado

O registry está associado ao `NitroFsArchiveSession` e a sessão já emite IDs Rust de caminho/FAT vinculados ao token guest, à chave e à geração do registro. A estrutura wire de `FSArchive` está declarada separadamente nos modelos C e Rust do Arkeon. Ela preserva a ordem do perfil NitroSDK fixado, mas mantém ponteiros e callbacks como tokens u32. `register_main_rom_wire` grava a representação inicial `rom`/REGISTER em memória guest; `configure_main_rom_wire_image` grava os offsets/tamanhos FAT/FNT do header e as cópias de backup, sem ativar `LOADED`; `unregister_main_rom_wire` limpa nome/links/flag e remove o binding após a retirada dos consumidores.

### Layout wire de FSArchive no NitroSDK fixado

Fonte: `ntrtwl/NitroSDK`, revisão `eaae40f199c0a8827947afbc33227b6ba2f9d45c`, arquivo `include/nitro/fs/archive.h`. O perfil NitroSDK 4.2 ativa `SDK_THREAD_INFINITY`, portanto cada `OSThreadQueue` tem dois ponteiros de 32 bits. O `FSArchive` dessa revisão contém uma única lista `FSFileLink list`, após as filas de sincronização e status. Isso é importante: documentações públicas de outra variante Nitro/TWL podem mostrar duas listas separadas; o wire de Platinum segue o header exato fixado no projeto.

O layout ARM de 32 bits é tamanho `0x5C`, alinhamento 4, com offsets:

| Campo | Offset |
| --- | ---: |
| `name` | `0x00` |
| `next` / `prev` | `0x04` / `0x08` |
| `sync_q` / `stat_q` | `0x0C` / `0x14` |
| `flag` / `list` | `0x1C` / `0x20` |
| `base` / `fat` / `fat_size` | `0x28` / `0x2C` / `0x30` |
| `fnt` / `fnt_size` / `fat_bak` | `0x34` / `0x38` / `0x3C` |
| `fnt_bak` / `load_mem` / `read_func` | `0x40` / `0x44` / `0x48` |
| `write_func` / `table_func` / `proc` | `0x4C` / `0x50` / `0x54` |
| `proc_flag` | `0x58` |

A representação C própria está em `crates/pokeplatinum/shims/nitro/fs/archive.h`; a representação Rust `FsArchiveWire` e os tipos de token, fila, lista e nome estão em `crates/pokeplatinum/src/lib.rs`. Todos os campos que representam ponteiros/callbacks no host são tokens u32, enquanto os campos FAT/FNT preservam o valor u32 dual do SDK: offset da imagem antes do carregamento das tabelas e endereço guest da cópia enquanto `FS_ARCHIVE_FLAG_TABLE_LOAD` estiver ativo.

`FsArchiveWire::encode` e `FsArchiveWire::decode` serializam os 0x5C bytes little-endian sem casts de ponteiro ou `unsafe`. O adaptador `arkeon_engine::guest_archive` grava e lê essa estrutura via `GuestMemoryMap`, exigindo alinhamento de quatro bytes e uma região única que contenha o objeto inteiro. A decodificação rejeita buffers menores que o tamanho completo. Os bits de estado de archive do perfil NitroSDK também estão definidos em Rust e no shim C, com asserts de igualdade no probe host.

O probe host compilado pela CI verifica tamanho, alinhamento e todos os offsets acima, além dos bits de estado. O probe externo `crates/pokeplatinum/src/nitro_fs_layout_probe.c` agora compara os mesmos campos diretamente com `<nitro/fs.h>` do checkout local fixado; ele permanece manual e ainda não foi executado neste ambiente.

### Ordem de inicialização observada no SDK fixado

A inspeção dos arquivos `libraries/fs/src/fs_archive.c` e `libraries/fs/src/fs_rom.c` na mesma revisão mostra a sequência usada pelo próprio NitroSDK:

1. `FS_InitArchive` zera o objeto inteiro e inicializa as filas de sincronização e status.
2. `FS_RegisterArchiveName` insere a estrutura na lista global, grava o nome packed e marca `FS_ARCHIVE_FLAG_REGISTER`.
3. `FSi_InitRom` usa o objeto estático da ROM, instala o dispatcher ROM e obtém os offsets/tamanhos FAT/FNT do header do cartucho.
4. `FS_LoadArchive` grava base, FAT/FNT e backups, define os callbacks de leitura/escrita/tabelas, zera `load_mem` e marca `FS_ARCHIVE_FLAG_LOADED`.
5. `FS_LoadArchiveTables` copia FAT/FNT para o buffer fornecido, atualiza os campos FAT/FNT para a cópia em memória, preserva os offsets originais em `fat_bak`/`fnt_bak` e marca `FS_ARCHIVE_FLAG_TABLE_LOAD`.

O parser de tabelas preserva os offsets de origem do cabeçalho NDS em `NitroFsTableImage::fat_image_offset()` e `fnt_image_offset()`; `NitroFsRuntime` os expõe com os tamanhos validados. `NitroFsArchiveSession::main_rom_image_layout()` retorna esse snapshot sob lease. `configure_main_rom_wire_image()` grava exatamente esses valores em `fat`/`fnt` e `fat_bak`/`fnt_bak`, com `base = 0`, como a chamada ROM de `FS_LoadArchive`. O método deliberadamente não instala `read_func`, `write_func` ou `table_func`, nem marca `FS_ARCHIVE_FLAG_LOADED`; sem o dispatcher host real, o objeto ainda não pode aceitar operações de arquivo. Esses valores apontam para a imagem de cartucho e não devem ser confundidos com `NitroFsLoadedTables::fat_offset/fnt_offset`, que são posições relativas à cópia alinhada na memória do chamador.

No caminho ROM original, leitura usa o mecanismo assíncrono do cartão e escrita é recusada. O Arkeon já possui a primitiva host síncrona `NitroFs::read_image_range`: ela valida a faixa inteira contra o comprimento físico da imagem antes de mover o cursor ou escrever no destino. O acesso foi exposto em `HostFileSystem`, `SessionHostFileSystem`, `NitroFileApi`, `NitroFsFileRegistry`, `NitroFsRuntime::read_rom_image_range` e `NitroFsArchiveSession::read_main_rom_image_range`. A última operação mantém um lease do archive ROM durante a leitura. Os testes verificam bytes absolutos, rejeição de intervalos fora da ROM sem alterar o destino e que a leitura não interfere no cursor de um FSFile já aberto.

Essa é somente a implementação do backend host síncrono candidato ao callback ROM. Ainda não existe um `read_func` wire registrado, thunk de função C, conversão de token para contexto de callback, retorno `FSResult`, entrega assíncrona/notify nem símbolo C exportado. Escrita da ROM continua sem implementação e o wire permanece sem `LOADED`.

Ainda faltam:

1. Ligar a inicialização wire à alocação/planejamento de memória guest do runtime e completar a etapa equivalente a `FS_LoadArchive`: os campos base/offsets/tamanhos e backups já são escritos por `configure_main_rom_wire_image`; a leitura host síncrona da imagem existe, mas faltam o thunk/registro do callback ROM, `write_func` (falha/unsupported), `table_func`, conversão segura do contexto e a transição para `LOADED` após validar todas as dependências.
2. Ligar `FSFile.arc` e `FSFileID.arc` recebidos na borda C ao registry/lease; o wire `FSFileID` e a validação Rust do par já existem, mas nenhum símbolo C faz essa resolução ainda.
3. Refletir os campos inline/status do wire FSFile sem expor ponteiros host.
4. Exportar `FS_ConvertPathToFileID`/`FS_OpenFileFast` na ABI C usando o wire já definido e implementar `FS_OpenFileDirect` com resolução de archive; o suporte Rust atual é apenas File ID do ROM principal e janela contida numa única entrada FAT.
5. Manter leases durante operações assíncronas, overlays e NARC/VFS, liberando-as apenas após close/cancel/finish.
6. Validar chamadas concorrentes de open/read/close/unload e impedir `FS_UnloadTable`/`FS_End` enquanto consumidores ainda usam o archive.

O helper inline do wire model `FS_GetAttachedArchive` ainda produz um valor de ponteiro a partir do token. Esse resultado só pode ser usado como identificador opaco e passado de volta ao registry; não pode ser dereferenciado até existir uma representação host completa do archive.

A adição desta tabela não significa que `FS_Init`, `FS_OpenFileFast`, `FS_OpenFileDirect`, `FS_UnloadTable`, o archive `rom` ou o boot de Platinum já estejam funcionais.

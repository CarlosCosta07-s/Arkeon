# Auditoria do sistema de arquivos hospedeiro — Platinum

## Referência Eidos consultada

Consulta em 02/12/2026:

- Repositório Eidos: https://github.com/Project-Holon/eidos
- HEAD de `main`: `c78a975782c0a6fa1b9f38d0fcd7d8c17c443e21`
- `sdk/fs.c`: https://github.com/Project-Holon/eidos/blob/c78a975782c0a6fa1b9f38d0fcd7d8c17c443e21/sdk/fs.c
- `docs/boot.md`: https://github.com/Project-Holon/eidos/blob/c78a975782c0a6fa1b9f38d0fcd7d8c17c443e21/docs/boot.md

O Eidos conserva a superfície e os resultados observáveis da API de arquivos do SDK, mas substitui a fonte de bytes do cartucho por arquivos hospedeiros. Seu comentário de projeto identifica o objeto `FSFile` de Black/White como 0x48 bytes, com alinhamento limitado a quatro bytes; a representação hospedeira guarda um índice de slot, não um ponteiro de host dentro da estrutura do jogo. O serviço também distingue arquivo completo, janela de uma entrada FAT, arquivo em memória e NARC com membros mesclados por VFS/mod.

Essa informação é uma referência de comportamento e de desenho de fronteira, não uma definição da ABI de Platinum.

## Evidência do código de Pokémon Platinum

Fonte consultada: `pret/pokeplatinum`, revisão fixada `79f40c44924565dc1e88a498db9728f633dabe01`.

| Local | Comportamento observado |
| --- | --- |
| `src/system.c` | Durante a inicialização do sistema chama `FS_Init(1)`, consulta `FS_GetTableSize()`, reserva o tamanho em Main Arena com alinhamento 4 e chama `FS_LoadTable`. |
| `src/system.c` — `ReadFileToHeap` | Inicializa `FSFile`, abre caminho, lê `FS_GetLength`, aloca no heap do jogo, exige que `FS_ReadFile` retorne o tamanho solicitado e fecha o arquivo. |
| `src/pokemon.c` | Abre `poketool/personal/pms.narc`, faz seek absoluto `FS_SEEK_SET`, lê dois bytes e fecha. |
| `src/narc.c` | Usa várias sequências de seek/leitura no mesmo arquivo para percorrer cabeçalhos, FATB/BTNF e membros NARC. |
| `src/game_overlay.c` | Carrega informações de overlay; o caminho assíncrono executa `FS_LoadOverlayImageAsync`, `FS_WaitAsync`, `FS_CloseFile` e só então `FS_StartOverlay`. |
| `src/overlay005/bdhc.c` | Uma estrutura de tarefa começa com `FSFile` e o próximo campo é nomeado `dummyAC`. O nome, isoladamente, não prova o offset nem o tamanho de `FSFile`; o layout da estrutura inteira deve ser medido com a configuração de compilação correspondente. |

O contrato de arquivos do NitroSDK observado nas referências públicas também importa:

- `FS_InitFile(FSFile *)` inicializa o objeto antes de sua utilização.
- `FS_OpenFile(FSFile *, const char *)` devolve BOOL e usa caminhos absolutos ou relativos; `FS_OpenFileFast` abre por ID.
- `FS_ReadFile(FSFile *, void *, s32)` retorna a quantidade lida ou -1 em erro; uma leitura que ultrapassa o EOF termina no fim e devolve leitura curta.
- `FS_SeekFile(FSFile *, s32, FSSeekMode)` devolve BOOL. No NitroSDK, posições fora do arquivo são ajustadas para o início/fim; a documentação TWL descreve comportamento diferente, por isso não se deve importar automaticamente a regra TWL para Platinum.
- `FS_GetLength` e `FS_GetPosition` expõem tamanho e cursor em u32.
- `FS_CreateFileFromMemory` cria um arquivo temporário com suporte a seek, leitura, escrita e fechamento.
- O caminho assíncrono de leitura/overlay precisa permitir consulta/espera pelo término; não equivale a uma chamada síncrona que retorna bytes.

Referências públicas do contrato:
- https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/fs/file/FS_InitFile.html
- https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/fs/file/FS_OpenFile.html
- https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/fs/file/FS_OpenFileFast.html
- https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/fs/file/FS_ReadFile.html
- https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/fs/file/FS_SeekFile.html
- https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/fs/file/FS_GetLength.html
- https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/fs/file/FS_GetPosition.html
- https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/fs/file/FS_CreateFileFromMemory.html
- https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/fs/file/FS_OpenFileDirect.html

## Estado atual do Arkeon

O módulo próprio `arkeon_engine::host_fs` está em `crates/engine/src/host_fs.rs`. A fachada `arkeon_engine::host_fs_session::SessionHostFileSystem` foi acrescentada separadamente para proteger a identidade dos handles públicos. A API de baixo nível oferece:

- abre caminhos NitroFS já normalizados pelo leitor FNT;
- abre entradas pelo File ID FAT;
- abre uma janela absoluta que precisa caber numa única entrada FAT;
- abre buffers temporários em memória;
- suporta leituras parciais, posição, tamanho, seek e fechamento;
- permite escrita limitada em arquivos temporários em memória, com comprimento fixo;
- recusa escrita em arquivos originados do cartucho;
- usa handles internos de slot/geração/sessão, sem ponteiros de host;
- compara a identidade da sessão em cada operação;
- aposenta um slot quando a geração esgota, em vez de permitir wrap e ressuscitar um handle antigo.

A fachada de sessão acrescenta uma segunda fronteira para futuros consumidores C:
- ID público de handle monotônico e não reutilizado;
- rejeição explícita de handles recebidos de outra instância;
- remoção do ID público na operação de close;
- acesso ao serviço subjacente apenas por meio do handle encapsulado.

O arquivo `crates/engine/Cargo.toml` depende de `arkeon-cartridge`; `lib.rs` exporta `host_fs` e `host_fs_session`.

Essa composição é uma fundação Rust útil. A ABI C, a inicialização NitroSDK e a execução assíncrona ainda não existem.

O módulo novo `arkeon_engine::nitro_fs_api` acrescenta uma camada Rust de comportamento síncrono, sem declarar layouts C:
- leitura com retorno curto no EOF e zero quando chamada após EOF;
- seek com clamp NitroSDK a zero/comprimento nos três modos;
- validação de comprimentos s32 negativos e capacidade de buffers;
- operações correspondentes a open por caminho, File ID, região ROM e arquivo temporário em memória;
- erros tipados para que a futura ponte C os converta a BOOL/-1 conforme a função.
A especificação completa está em `docs/NITRO_FS_API.md`.

O módulo `arkeon_engine::nitro_fs_archive_registry` acrescenta um registry original para tokens guest de FSArchive. Ele valida tokens u32 não nulos/alinhados, associa um token ao ID de uma sessão NitroFS, impede dois archives ROM principais por sessão e fornece leases Arc que bloqueiam unregister enquanto houver consumidores. O registry não cria o archive, não escolhe endereço guest e ainda não é chamado pela borda C. Consulte `docs/NITRO_FS_ARCHIVES.md`.

### Headers oficiais do perfil fixado e probe de layout

O `subprojects/NitroSDK.wrap` de `pret/pokeplatinum` fixa o repositório `ntrtwl/NitroSDK` na revisão `eaae40f199c0a8827947afbc33227b6ba2f9d45c`. O `include/nitro/version.h` dessa revisão declara `SDK_VERSION_MAJOR=4`; `include/nitro/os/common/thread.h` ativa `SDK_THREAD_INFINITY`, fazendo `OSThreadQueue` representar dois ponteiros. Os headers `include/nitro/fs/file.h` e `include/nitro/fs/archive.h`, calculados para o alvo ARM de 32 bits, definem `FSFile` com 0x48 bytes e `FSArchive` com 0x5C bytes, ambos alinhados a 4 bytes. O layout de archive possui uma única `FSFileLink list`, além das filas `sync_q` e `stat_q`; não usamos a variante documental que apresenta duas listas separadas.

Os modelos host originais do Arkeon estão separados dos headers externos em `crates/pokeplatinum/shims/nitro/fs/file.h` e `crates/pokeplatinum/shims/nitro/fs/archive.h`. Campos que representam ponteiros ou callbacks no DS são tokens u32, não ponteiros nativos do host. O probe `crates/pokeplatinum/src/nitro_fs_host_layout_probe.c` mede por `sizeof`, `_Alignof` e `offsetof` os modelos wire próprios: `FSFile` (72 bytes, alinhamento 4) e `FSArchive` (92 bytes, alinhamento 4, offsets de todos os campos até `proc_flag`). Ele também compara os bits de estado de FSArchive. Esse probe é compilado no build de `arkeon-pokeplatinum` para Linux e Windows. O modelo Rust `FsArchiveWire` fornece encode/decode little-endian dos 92 bytes, com rejeição de buffer truncado e sem conversão de tokens em ponteiros. Essa CI valida as declarações próprias do Arkeon; não substitui a comparação com os headers externos.

O runtime Rust também ganhou o estado lógico `init(default_dma_no)`, a consulta `get_table_size()`, o carregamento `load_tables_into()` e a variante `load_table_view_into()`, que mantém emprestado o buffer FAT/FNT. Esses métodos ainda não exportam símbolos C, não registram o archive `rom` nem mantêm um ponteiro para a Main Arena dentro de um FSArchive. O DMA é preservado como configuração, mas o backend host usa I/O normal e não ativa DMA de hardware.

A camada de imagem adicionou `NitroFs::read_image_range(offset, destination)`, que valida a faixa absoluta completa contra o tamanho do cartucho, sem restringir a uma entrada FAT. O acesso atravessa `HostFileSystem`, `SessionHostFileSystem`, `NitroFileApi`, `NitroFsFileRegistry` e `NitroFsRuntime`; `NitroFsArchiveSession::read_main_rom_image_range` mantém um lease do archive durante a chamada. A implementação usa o leitor já serializado de NitroFS e não altera os cursores lógicos dos FSFile abertos. Testes sintéticos verificam leitura, rejeição de intervalos fora da imagem, preservação do destino em erro e independência do cursor de arquivo. Isso fornece um backend síncrono para um futuro callback ROM, mas não registra `read_func`, não exporta thunk C, não implementa o retorno `FSResult` nem entrega assíncrona; o wire continua sem `LOADED`.

A revisão do contrato de arquivo foi aprofundada diretamente na mesma revisão externa: `include/nitro/fs/file.h`, `include/nitro/fs/archive.h`, `libraries/fs/src/fs_file.c`, `fs_command.c` e `fs_command_default.c`. Ela confirma, entre outros detalhes, que `FS_InitFile` preserva `error/prop/arg`, que `FS_OpenFile` encadeia conversão FNT e FAST, que o FAST conclui pela transição interna DIRECT, que READFILE mantém o cursor absoluto e devolve leitura curta no EOF, que SEEK é ajuste direto/clamp de `prop.file.pos` e que CLOSE limpa archive/comando/flags de tipo depois do comando síncrono.

### Ponte Rust síncrona de estado FSFile

O crate `arkeon_engine::nitro_fs_file_runtime` agora acrescenta `NitroFsFileRuntime`, construído sobre `NitroFsFileRegistry` e o wire `FsFileWire`. A superfície atual:

- `init_file` reproduz as escritas de `FS_InitFile` e preserva os campos que o SDK deixa intocados;
- `convert_path_to_file_id` e `open_file` executam FNT path→ID e abrem pelo registry;
- `open_file_fast` carrega o handle do registry, preenche `own_id/top/bottom/pos` com offsets FAT absolutos e termina no comando `OPENFILEDIRECT` interno, como a implementação SDK;
- `read_file` sincroniza argumentos, estados BUSY/SYNC, resultado e cursor, preservando leituras curtas no EOF;
- `seek_file` aplica SET/CUR/END e clamp diretamente ao intervalo absoluto, sem gerar comando;
- `get_length/get_position` lêem os helpers inline a partir do wire;
- `close_file` fecha o handle, limpa `arc`, volta o comando a INVALID e limpa flags IS_FILE/IS_DIR.

A camada de estado recebe `&mut FsFileWire` e é limitada ao archive ROM configurado na instância. O módulo `arkeon_engine::guest_nitro_fs_file::GuestNitroFsFileBridge` agora acrescenta a fronteira de memória guest: lê/grava o objeto de 0x48 bytes através de `GuestMemoryMap`, lê caminhos NUL-terminated, converte/consome FSFileID wire de oito bytes e transfere leitura para um buffer guest validado. As chamadas usam endereços guest como chaves/tokens opacos; nenhum token é convertido em ponteiro host. A leitura valida o intervalo efetivo antes de chamar o runtime, portanto buffer curto/não mapeado não avança o cursor. Testes sintéticos exercitam path→ID→open→read→seek→close e a recusa de destino curto.
O teste de integração da sessão também comprova o lease persistente até `FS_CloseFile`; a revisão de código `153e0a6d68b3ad8e035314a6aa221328a630326bc1d61e335cfa99f0224cb808` passou em Linux, Windows e Android arm64 na CI `46971636844`.

O módulo `NitroFsGuestContext` agora compõe uma única `NitroFsArchiveSession` com o `GuestMemoryMap` que contém FSArchive, FSFile, FSFileID, caminhos e buffers. Ele centraliza FS_Init, registro/configuração do archive ROM, load/unload das tabelas na Main Arena e as operações síncronas guest de FSFile. Cada chamada de arquivo passa por `with_guest_files`, portanto usa o registry original da sessão, o lease temporário da operação e o lease persistente enquanto existir FSFile aberto; não existe uma segunda tabela de handles. Um teste sintético executa registro do archive, path→ID→open FAST→read→seek→close→unregister, usando um leitor com empréstimo local. A revisão de código `c493f361ea2c4f107239ae6c006484d1159ca3ff379f618211ee3a5926b417aa` passou na matriz CI `46974151732` (Linux, Windows e Android arm64).

O novo contexto ainda é uma API Rust, não a FFI NitroSDK. O chamador continua responsável por fornecer regiões host emprestadas ao mapa; o bootstrap ainda não conecta a memória real do jogo a esse mapa. Além disso, os callsites C nativos recebem ponteiros do processo host (`FSFile *`, caminhos e buffers), enquanto os campos pointer-like no wire continuam tokens guest u32. A futura borda C precisa adaptar esses ponteiros nativos com contratos de vida útil e validação explícitos; não pode usar `GuestAddress` como cast de ponteiro nem dereferenciar tokens de archive. O token archive segue limitado ao ROM principal, sem archives arbitrários. A convenção final da string de caminho ainda deverá ser comparada com os bytes efetivos de Platinum. `FS_OpenFileDirect` agora percorre runtime, bridge e contexto Rust guest, incluindo atualização dos campos de FSFile e uso dos leases compartilhados; o que permanece pendente é exportar o símbolo C e resolver o `FSArchive *` nativo. Write, memory-file wire, cancelamento, filas/threads e I/O assíncrono Nitro OS continuam pendentes. A revisão de código `f79d076c3e4549e22551236a361a4357d22014a6efff30c23f87e668a2ba8e48` passou na CI `46976751356` (Linux, Windows e Android arm64). Os testes são sintéticos e não comprovam boot real de Platinum.

A revisão direta do SDK fixado também confirmou a ordem de bootstrap: `FS_InitArchive` zera o objeto/filas, `FS_RegisterArchiveName` registra o nome, `FSi_InitRom` escolhe os dados FAT/FNT do cartucho e `FS_LoadArchive` instala as funções e marca o archive como carregado; `FS_LoadArchiveTables` depois transfere FAT/FNT para a memória fornecida e altera os campos para as cópias carregadas. No Arkeon, `register_main_rom_wire` já grava o objeto inicial `rom`/REGISTER, e `configure_main_rom_wire_image` preenche base zero, offsets/tamanhos FAT/FNT originais e seus backups. A etapa ainda não marca LOADED, não instala callbacks de leitura/escrita/tabelas e não conecta essa estrutura à alocação Main Arena.

O Arkeon **não copia nem distribui** esses headers. A API do GitHub informa `license: null` para o repositório NitroSDK e não foi encontrado arquivo LICENSE na raiz da revisão consultada. Portanto, o probe externo só inclui uma instalação local já existente, fixada ao SHA exato; o Arkeon não faz download automático, não adiciona o SDK ao Git e não o incorpora à CI.

Foram adicionados:
- `crates/pokeplatinum/shims/nitro/fs/file.h` e `archive.h`: wire models originais host-side, com tokens u32 em campos que no DS são ponteiros/callbacks;
- `crates/pokeplatinum/src/nitro_fs_host_layout_probe.c`: probe C original que valida os layouts wire de FSFile e FSArchive e é compilado pela CI;
- `crates/pokeplatinum/src/nitro_fs_layout_probe.c` e `scripts/probe_nitrosdk_fs_layout.sh`: probe opcional separado que compara FSFile e FSArchive com o SDK fixado em checkout local e compila para `arm-none-eabi`.

Execução manual do probe externo: `NITROSDK_ROOT=/caminho/para/NitroSDK bash scripts/probe_nitrosdk_fs_layout.sh`. Ele foi ampliado, mas **ainda não foi executado neste ambiente**, pois não há um checkout local verificado do SDK. A CI host valida os modelos wire próprios do Arkeon (FSFile 0x48 e FSArchive 0x5C, alinhamento 4 e offsets). A comparação direta com os headers externos para ambos permanece pendente até executar o probe manual.

## Lacunas e riscos que devem ser resolvidos antes da ABI C

1. **Comparação ABI externa ainda não executada.** O probe host do Arkeon já valida o modelo wire próprio (0x48 bytes, alinhamento 4, offsets até `arg`) pela CI Linux/Windows. Ainda falta executar o probe opcional com o checkout NitroSDK externo fixado para comparar a declaração do SDK. O nome `dummyAC` em `bdhc.c` não é usado como prova de tamanho.
2. **A borda C ainda não alimenta a tabela hospedeira.** `NitroFsGuestContext` agora reúne sessão, registry/leases e mapa guest para chamadas Rust. Ainda falta o bootstrap fornecer a memória real e a borda C adaptar os ponteiros nativos de `FSFile *`, path e buffer para operações seguras, atualizando o wire retornado. O `GuestAddress` de 32 bits não é um ponteiro host e os tokens internos nunca podem ser dereferenciados.
3. **A ABI ainda não representa o contrato C do NitroSDK.** O runtime Rust modela agora open por caminho/ID e faixa direta ROM, read/seek/close e as consultas de length/position, atualizando estados/argumentos/resultados no wire. Ainda não exporta `FS_InitFile`, `FS_OpenFile`, `FS_OpenFileFast`, `FS_OpenFileDirect`, `FS_ReadFile`, `FS_SeekFile`, `FS_CloseFile` ou os helpers de length/position; a futura borda deverá mapear resultados para BOOL/contagem e erro de leitura para -1, sem expor `Result` Rust à ABI.
4. **Wire models sem implementação ABI.** Os cabeçalhos C originais do Arkeon declaram `FSFile` e `FSArchive` em tokens guest u32 e o probe host valida seus layouts. O codec Rust, `GuestMemoryMap`, `GuestNitroFsFileBridge` e `NitroFsGuestContext` oferecem acesso wire validado por memória guest e compartilham a sessão principal. Ainda faltam o mapa das regiões reais do jogo, a adaptação dos ponteiros C nativos, thunks C, callbacks FSArchive e a comparação ABI externa pelo probe manual em checkout local NitroSDK.
5. **Registry de tokens ainda não conectado ao runtime.** `FsArchiveTokenRegistry` já associa tokens guest alinhados a uma `NitroFsSessionKey`, protege duplicidade e mantém leases contra unregister concorrente. A chave de sessão ainda é fornecida pelo chamador e o registry não cria nem inicializa uma estrutura `FSArchive`.
6. **Archive rom/ABI parcialmente modelados.** `NitroFsArchiveSession::register_main_rom_wire` grava o wire inicial `rom`/REGISTER em uma região `GuestMemoryMap` existente e associa seu token ao `FsArchiveTokenRegistry`; `configure_main_rom_wire_image` preenche `base = 0`, offsets/tamanhos FAT/FNT originais e backups `fat_bak`/`fnt_bak`, mantendo LOADED e TABLE_LOAD desligados; `unregister_main_rom_wire` limpa nome/links/flag e remove a associação quando não há arquivos, leases ou tabelas ativos. `main_rom_image_layout()` fornece, sob lease, offsets e tamanhos FAT/FNT validados diretamente do header do cartucho. O backend `read_main_rom_image_range` agora lê faixas absolutas válidas da imagem sob lease e sem alterar cursores FSFile; isso ainda não é um callback C: faltam thunk/dispatch de `read_func`, `write_func`/unsupported, `table_func`, tradução do contexto/token e semântica assíncrona. A alocação da região guest ainda pertence ao chamador; essa etapa não reserva Main Arena, não registra o objeto em uma lista global NitroSDK nem marca LOADED. Também não exporta `FS_Init`/`FS_GetTableSize`/`FS_LoadTable` em C. O helper wire `FS_GetAttachedArchive` ainda produz um valor de ponteiro a partir do token; esse valor só pode ser transportado como identidade opaca e resolvido por `FsArchiveTokenRegistry`, nunca dereferenciado como ponteiro host.
7. **Assíncrono/overlay ausentes.** O carregamento de overlay de Platinum usa `FS_LoadOverlayImageAsync` e `FS_WaitAsync`. O HostFileSystem atual é síncrono; não implementa fila assíncrona, estado busy/result, cancelamento, nem ligação com o dispatcher/threads do Nitro OS.
8. **Concorrência granular.** O estado inteiro do serviço está sob um mutex único, de modo que as operações de leitura de diferentes handles são serializadas. Isso é aceitável para a primeira fundação, mas o comportamento de threads/overlays deverá ser medido no código de Platinum e testado antes de liberar a mesma superfície a tarefas concorrentes.
9. **Integração do VFS/mods ausente.** O Eidos serve arquivos e NARC mesclados por sua VFS. O Arkeon ainda não tem sistema de mods nem raiz de dados privada aplicada a esse serviço.

A auditoria não reescreve `host_fs.rs`: os commits que acrescentaram identidade de sessão e aposentadoria de slots foram preservados. A fachada adicional está em `host_fs_session.rs`; a tabela de identidade FSFile está em `nitro_fs_file_registry.rs`. Os testes das fachadas/tabela e o probe do modelo wire foram incorporados aos checks do workspace; a comparação opcional com os headers externos continua manual.

## Próxima sequência técnica

1. Confirmar pela CI os testes Rust, o probe do wire model e o novo `FsArchiveTokenRegistry`.
2. Executar o probe de FSFile/FSArchive com o checkout local NitroSDK na revisão fixada e, em separado, medir a estrutura completa `BDHCLoaderTaskContext` com headers e flags efetivos antes de inferir offsets de seus campos.
3. Fazer o runtime emitir uma chave de sessão estável e registrar o token guest do archive principal depois do `FS_Init` lógico.
4. Ligar a alocação guest do wire `FSArchive` ao planejador de Main Arena; os offsets/tamanhos e backups FAT/FNT já são gravados por `configure_main_rom_wire_image`, e a leitura absoluta ROM está disponível sob lease, mas ainda faltam thunks/dispatch dos callbacks C, `table_func`, write unsupported, a transição controlada para LOADED e leases por arquivo/overlay aberto.
5. Conectar `NitroFsGuestContext` ao mapa de RAM realmente usado pelo jogo e especificar como o binding recebe os ponteiros C nativos sem confundi-los com endereços guest.
6. Criar thunks C estreitos para copiar/validar FSFile, path e buffers, chamar a sessão compartilhada e devolver os campos/resultados do wire; resolver `FSFile.arc`/`FSFileID.arc` pelo registry sem dereferenciar tokens.
7. Exportar o thunk C de `FS_OpenFileDirect` sobre `NitroFsGuestContext`, resolvendo o `FSArchive *` nativo para a sessão ROM; depois integrar escrita/arquivos temporários e somente então ligar fila assíncrona/cancelamento/overlays.
7. Ligar os arquivos de overlay às entradas corretas da tabela de overlays, com carregamento assíncrono e espera no caminho real do Nitro OS.
8. Testar leitura curta/EOF, seek fora dos limites, handles entre sessões, leases/unregister, concorrência, NARC com vários seeks, inicialização das tabelas e boot headless.
7. Não iniciar NitroMain até que as funções de FS necessárias por sua closure tenham implementação ou erro explícito, sem sucesso simulado.

A regra permanente continua: consultar Eidos para o comportamento, mapear os contratos de Platinum e escrever o adaptador Arkeon de forma independente. Nenhum código, asset ou implementação interna do Eidos foi incorporado nesta auditoria.

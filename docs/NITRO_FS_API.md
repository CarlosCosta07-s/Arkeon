# Adaptador síncrono da API Nitro FS — Arkeon

## Referências consultadas

Consulta em 02/12/2026:

- Eidos main: https://github.com/Project-Holon/eidos
- SHA observado em 02/12/2026: `585494cde25dad4a663d2e46ea58448e542034a3`
- Contrato de arquivos/VFS/overlays: https://github.com/Project-Holon/eidos/blob/585494cde25dad4a663d2e46ea58448e542034a3/docs/files.md
- Limite de consulta ao Eidos: somente README, documentação pública, changelog, releases e comportamento observável; o código-fonte interno não é consultado nem reutilizado.
- Boot Eidos: https://github.com/Project-Holon/eidos/blob/585494cde25dad4a663d2e46ea58448e542034a3/docs/boot.md
- Contrato NitroSDK de FS_ReadFile: https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/fs/file/FS_ReadFile.html
- Contrato NitroSDK de FS_SeekFile: https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/fs/file/FS_SeekFile.html
- Contratos NitroSDK de FS_Init e tabelas: https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/fs/file/FS_Init.html e https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/fs/file/FS_GetTableSize.html

A regra de comportamento derivada da referência:
- FS_ReadFile devolve a quantidade efetivamente lida; no fim do arquivo, a leitura pode ser menor que a solicitada, e uma chamada no EOF devolve zero.
- FS_SeekFile calcula a posição com base no início, cursor atual ou fim; no NitroSDK, o resultado é limitado ao intervalo do arquivo. O comportamento TWL não deve ser confundido com o do NitroSDK.
- FS_GetLength e FS_GetPosition expõem comprimento e cursor em u32.
- FS_OpenFile usa caminho, FS_OpenFileFast usa File ID e FS_OpenFileDirect abre uma região; FS_CreateFileFromMemory abre um arquivo temporário.
- A assinatura C de FS_ReadFile usa comprimento s32 e devolve -1 em erro. O adaptador mantém Result tipado em Rust; a conversão para -1 pertence exclusivamente à futura borda C.

## VFS de arquivos completos e camadas locais

A consulta contínua ao Eidos em 02/12/2026 (main `585494cde25dad4a663d2e46ea58448e542034a3`, documento `docs/files.md`) confirmou um contrato importante: o arquivo lido pelo jogo pode vir de uma camada local em vez dos bytes originais. A ordem observável é mod de maior prioridade, desempate pelo carregamento mais recente, raiz de dados extraídos e, no Arkeon, por último, os bytes originais do cartucho.

O Arkeon agora possui uma implementação própria em `arkeon_engine::data_vfs`:

- `DataVfs::new(data_root)` monta uma raiz opcional de dados extraídos;
- `add_mod_root(path)` monta uma raiz de mod e ordena por prioridade;
- `arkeon.mod` é o manifesto próprio do Arkeon, opcional, com `name = "Nome"` e `priority = inteiro`; sem manifesto, usa nome do diretório e prioridade zero;
- prioridade maior vence; em empate, a raiz adicionada por último vence;
- caminhos usam a normalização NitroFS compartilhada: `rom:`, barras, `.` e `..` sem sair da raiz e comparação ASCII sem distinção de caixa;
- diretórios não são servidos como arquivos; links simbólicos que resolvam fora da raiz são recusados tanto em arquivos de dados quanto no manifesto `arkeon.mod`; arquivos locais são abertos como streams, não carregados integralmente em RAM.

O serviço hospedeiro tenta VFS antes do FAT/FNT para caminhos e File IDs nomeados. Ao abrir a entrada inteira por `FS_OpenFileDirect`, o override também é utilizado; uma subfaixa ROM estrita continua lendo os bytes físicos do cartucho, preservando seus offsets. Arquivos locais e do cartucho permanecem somente leitura; arquivos temporários em memória mantêm sua escrita limitada.

O VFS pode ser injetado em `SessionHostFileSystem`, `NitroFileApi`, `NitroFsFileRegistry`, `NitroFsRuntime` e `NitroFsArchiveSession`. As raízes iniciais são configuradas no bootstrap, e a sessão permite montar, desmontar e limpar mods durante a execução, além de substituir a raiz de dados. Ainda não existe UI de gerenciamento de mods nem ABI C exportada.

## Overrides de membros NARC

A revisão atual do Eidos (`585494cde25dad4a663d2e46ea58448e542034a3`, `docs/files.md`) confirma dois níveis de substituição: arquivo completo e membro individual de NARC. O Arkeon implementa agora o segundo nível com estruturas próprias:

- O diretório do mod usa o mesmo caminho NitroFS do arquivo NARC, por exemplo `a/0/1/6/`.
- Arquivos chamados `12` ou `0012.nclr` substituem o membro de índice 12; nomes não numéricos e extensões com mais de um ponto são ignorados.
- O índice deve caber na tabela BTAF (0 a 65534). Dois arquivos no mesmo mod que apontem ao mesmo índice, inclusive com zeros à esquerda, causam erro explícito.
- A camada de maior precedência vence por índice. Um arquivo NARC completo colocado em uma camada posterior substitui a base anterior e limpa os overrides de camadas mais antigas; os diretórios de membros das camadas seguintes podem então aplicar novos overrides.
- Membros que não existiam podem ser acrescentados. Lacunas são representadas como membros vazios, e o tamanho total não pode ultrapassar o limite u16 da tabela BTAF.

`NarcArchive::pack_members` recompõe o contêiner em código original do Arkeon: BTAF refeito, BTNF original preservado quando presente, GMIF refeito e membros alinhados a quatro bytes com padding `0xFF`. O serviço NitroFS entrega a imagem mesclada em aberturas por caminho, FAT File ID e extensão FAT completa. Uma subfaixa ROM estrita continua lendo os bytes físicos originais, preservando a semântica de `FS_OpenFileDirect`.

A imagem mesclada fica em cache fraco por caminho enquanto existir pelo menos um handle aberto; os handles mantêm a referência forte. `add_mod_root`, `remove_mod_root`, `clear_mod_roots` e `set_data_root` invalidam esse cache para novas aberturas. Um handle que já estava aberto conserva o stream ou a imagem NARC da versão anterior até ser fechado. A UI de mods, instalação/atualização de pacotes, hooks de código, API de eventos e ABI C continuam pendentes.

## Evidência de uso em Platinum

Na revisão de pret/pokeplatinum fixada em 79f40c44924565dc1e88a498db9728f633dabe01:
- src/pokemon.c abre poketool/personal/pms.narc, faz seek absoluto, lê 2 bytes e fecha.
- src/narc.c faz sequências de seek/leitura ao percorrer estruturas NARC.
- src/system.c usa FS_GetLength, lê o arquivo completo e verifica se a quantidade lida corresponde ao tamanho pedido.
- src/game_overlay.c usa carregamento assíncrono de overlay e espera pelo término antes de iniciar o overlay.

Esses callsites justificam fechar primeiro uma superfície síncrona correta e deixar explicitamente separada a futura camada assíncrona de overlays.

## Implementação Arkeon

O módulo novo arkeon_engine::nitro_fs_api é uma camada própria de comportamento, construída sobre:
- arkeon_engine::host_fs: leitura NitroFS, entrada FAT, regiões ROM e arquivos temporários em memória;
- arkeon_engine::host_fs_session: identidade da sessão, validação de handle e IDs públicos não reutilizados.

Operações disponíveis no adaptador:
- open_file(path), limitado nesta etapa ao espaço de caminhos do ROM principal;
- `file_id_by_path(path)`, consulta sem abrir handle na FNT já validada;
- `open_rom_file_id(file_id)`, somente para a FAT do ROM principal; a abertura de um `NitroFsArchiveFileId` sessão-bound é feita pela sessão de archive.
- `open_rom_range(start, end)`, janela estrita de uma única entrada FAT;
- `open_rom_direct(start, end, file_id_hint)`, modelo Rust da seleção de arquivo de `FS_OpenFileDirect` para o archive ROM principal;
- create_file_from_memory(bytes);
- read_file(handle, destination, requested_length);
- write_file(handle, source, requested_length), somente para arquivo temporário;
- seek_file(handle, signed_offset, origin), com clamp NitroSDK;
- get_length, get_position, close_file e contagem de arquivos abertos.

Os comprimentos assinados são validados antes de criar slices Rust. Um comprimento negativo ou maior que a capacidade do slice é um erro explícito, sem leitura/escrita fora dos limites. A leitura preserva a semântica de EOF curto. O seek calcula a posição em i128 e limita o resultado entre zero e o comprimento, evitando overflow aritmético.

O adaptador ainda não afirma paridade C completa com `FS_OpenFileFast`/`FS_OpenFileDirect`: a sessão Rust emite `NitroFsArchiveFileId` com token guest, File ID, chave de sessão e geração do registro do archive, mas ainda só para o archive ROM principal. Não existe ainda estrutura C guest `FSFileID`, `FSArchive` arbitrário, nem resolução de tokens pela borda C. A resolução de caminhos relativos e a mudança do diretório atual também precisam de contrato explícito antes de serem expostas como `FS_OpenFile` geral.

Os testes sintéticos cobrem:
1. leitura maior que o arquivo, leitura curta no EOF e retorno zero depois do EOF;
2. seek antes do início e depois do fim, em SET/CUR/END;
3. comprimento negativo e slice menor que o comprimento solicitado;
4. escrita limitada em memória e recusa de escrita no cartucho;
5. fechamento e rejeição de handles fechados.

## Associação com objetos FSFile do jogo

O módulo `arkeon_engine::nitro_fs_file_registry` agora mantém a tabela de associação entre:
- a identidade numérica do objeto FSFile fornecida pela futura borda C;
- o token `SessionFileHandle` da sessão hospedeira.

A API `NitroFsFileRegistry` oferece:
- `init_file(address)`: cria o estado lógico equivalente a FS_InitFile e rejeita a reutilização de objeto que ainda tem arquivo aberto;
- `open_file(address, path)` e `open_rom_file_id(address, file_id)`;
- `open_rom_range(address, start, end)`, uma janela absoluta contida em uma única entrada FAT;
- `open_rom_direct(address, start, end, file_id_hint)`, com hint autoritativo ou busca FAT quando o hint está fora da tabela;
- `create_file_from_memory(address, bytes)`, arquivo temporário cujo `Vec<u8>` passa a ser propriedade do Arkeon;
- `read_file`, `write_file`, `seek_file`, `get_length`, `get_position` e `close_file`;
- controle de duplicidade, estado inicializado/aberto e contagem de handles.

O endereço do FSFile é convertido para um número e usado somente como chave no HashMap. A camada não o desreferencia, não guarda ponteiro de host dentro da estrutura C e não altera flags/status/posições inline do objeto. A futura borda C terá que refletir os campos observáveis da ABI medida e converter os erros tipados para BOOL/`s32` de acordo com cada função.

Oito testes sintéticos do registry cobrem endereço nulo/não inicializado, associação/seek/read/close, abertura duplicada/reabertura, múltiplos FSFile independentes, normalização path→File ID, janela ROM, arquivo temporário com escrita limitada e rejeição de faixa inválida. Testes da sessão cobrem conversão de caminho em File ID, abertura usando o ID, rejeição de IDs de outra sessão e invalidação de IDs antigos após unregister/re-register do mesmo token. A revisão `4d2c1f4` passou Windows, Linux e Android arm64, incluindo testes, ABI C/Rust, Clippy e verificação do ícone.

## FSFileID vinculado à sessão

`NitroFsArchiveSession::convert_path_to_file_id(path)` consulta a FNT já validada e produz `NitroFsArchiveFileId`, contendo:
- token guest do archive ROM;
- File ID u16 da FAT;
- chave da sessão NitroFS;
- geração monotônica do registro do archive.

`open_main_rom_file_id(address, id)` exige que a chave, o token e a geração ainda correspondam ao archive ROM ativo antes de abrir o arquivo no FSFile lógico. Isso rejeita tanto IDs de outra sessão quanto IDs antigos após unregister/re-register, mesmo quando o mesmo endereço/token guest é reutilizado.

Este é um modelo Rust de `FS_ConvertPathToFileID` + `FS_OpenFileFast` para o archive ROM principal. Ele não cria nem desreferencia um ponteiro de `FSArchive`, e ainda não fornece a ABI C arbitrária do NitroSDK.

## Limites das operações ROM range e memory file

`open_rom_range(start, end)` valida e abre uma janela absoluta contida em uma única entrada FAT; não implementa a assinatura completa de `FS_OpenFileDirect(file, archive, top, bottom, file_id)`, que ainda precisa resolver archive e File ID no token guest.

`create_file_from_memory(bytes)` transfere a propriedade do buffer para o Arkeon. A futura função C `FS_CreateFileFromMemory` recebe um ponteiro do chamador; a ponte deverá copiar os bytes para um arquivo temporário de propriedade do host, ou definir e validar uma política de vida útil equivalente. O endereço C não pode ser guardado como ponteiro em campos wire de `FSFile`.



A camada de ciclo de vida exportada em `arkeon_engine::nitro_fs_archive_session::NitroFsArchiveSession` compartilha o mesmo `Arc<FsArchiveTokenRegistry>` usado pelo `NitroFsRuntime`. O archive principal é registrado por um token guest opaco e associado à chave de sessão; `FsArchiveLease` impede unregister enquanto uma operação, visão FAT/FNT ou arquivo aberto ainda depender do archive.

O fluxo Rust de tabelas agora é:
1. `init(default_dma_no)` modela o estado inicial de `FS_Init`;
2. `get_table_size()` calcula a reserva da FAT/FNT;
3. `load_tables_from_main_arena(&mut PlatinumHeapRuntime)` reserva na ponta low de `OsArenaId::Main`, com alinhamento de 32 bytes, e copia FAT/FNT para o backing do heap real de Platinum;
4. `load_table_view_into` oferece FAT/FNT por uma visão emprestada que mantém um lease do archive;
5. `unload_tables_from_main_arena` só libera a reserva quando não há arquivos ou leases ativos e respeita a ordem LIFO do allocator;
6. `unregister_main_rom` só remove o token após close dos arquivos e unload das tabelas.

A sessão guarda apenas o handle `OsArenaAllocation`, nunca o endereço/pointer host da Main Arena. O backing continua pertencendo a `PlatinumHeapRuntime`; não existe um alocador paralelo para NitroFS. Testes cobrem conteúdo FAT/FNT no backing, alinhamento, unload, falha LIFO sem perder estado e retenção do lease por uma visão ativa.

Esta integração é **Rust-side**. Ela ainda não cria uma estrutura C guest `FSArchive`, não grava seu ponteiro de tabela nem liga os campos `FSFile.arc` à resolução de tokens. Os símbolos C `FS_Init`, `FS_GetTableSize`, `FS_LoadTable` e `FS_UnloadTable` continuam pendentes.

## Modelo Rust de FS_OpenFileDirect para o ROM principal

A revisão atual do Eidos (`585494cde25dad4a663d2e46ea58448e542034a3`, consultada em 02/12/2026) define a seleção da faixa desta forma. O Arkeon agora reproduz esse comportamento em Rust, por código próprio, limitado ao archive ROM principal:

- Se `end < start`, a operação falha.
- Se `file_id_hint` aponta para uma entrada FAT existente, essa entrada é obrigatória: a faixa precisa estar inteiramente dentro dela. Um hint válido incompatível falha sem procurar outra entrada.
- Se o hint está fora do número de entradas FAT (incluindo `u32::MAX`), a sessão percorre a FAT e escolhe a primeira entrada não vazia que contém a faixa.
- Se a faixa coincide exatamente com a extensão inteira da entrada, o arquivo FAT completo é aberto. Isso evita fixar a extensão ao tamanho original do cartucho e permite que uma futura camada de substituição sirva um arquivo maior ou menor.
- Uma subfaixa preserva o offset interno e o comprimento solicitado, inclusive faixa vazia quando válida dentro de uma entrada indicada.

A operação de baixo nível segue encadeada por `HostFileSystem::open_rom_direct`, `SessionHostFileSystem::open_rom_direct`, `NitroFileApi::open_rom_direct` e `NitroFsFileRegistry::open_rom_direct`. A superfície guest agora chega ao wire completo: `NitroFsFileRuntime::open_file_direct` valida o token do ROM, grava os argumentos `top/bottom/index`, envia o comando `FS_COMMAND_OPENFILEDIRECT` e, quando o registry aceita a faixa, atualiza `prop.file.own_id/top/bottom/pos` e o status IS_FILE. `GuestNitroFsFileBridge::open_file_direct` lê e persiste o FSFile mapeado; `NitroFsGuestContext::open_file_direct` executa a chamada usando o registry e o lease da sessão principal. A sessão mantém a proteção persistente enquanto o FSFile continuar aberto.

Os testes sintéticos cobrem janela parcial, leitura dos bytes da subfaixa, hint válido incompatível sem fallback, hint fora da FAT com busca pela primeira entrada, token de archive estrangeiro e fechamento/liberação do lease. A matriz CI `46976751356` passou em Linux, Windows e Android arm64.

Limites mantidos explicitamente: o adaptador atende somente o archive ROM principal; não há resolução de archives guest arbitrários nem símbolo C NitroSDK exportado. O parâmetro `FSArchive *` da ABI C ainda precisa ser traduzido pelo contexto/bootstrap sem dereferenciar tokens wire como ponteiros host. A substituição VFS e o merge de membros NARC existem no serviço Rust para o archive principal. Portanto, esta é a operação FS_OpenFileDirect completa na camada Rust guest, não a ABI C NitroSDK completa.

## Wire FSFileID

`FsFileIdWire` é a representação Rust `#[repr(C)]` do par Nintendo DS `{ arc: u32, file_id: u32 }`. A sessão converte caminho FNT para esse par e aceita a abertura pelo archive ROM após validar o token guest e o limite do File ID.

O formato wire não tem campo para chave de sessão ou geração; por isso o adapter C só pode validar o archive que está registrado no momento. O ID Rust interno, que carrega sessão + geração, continua sendo usado em operações que precisam detectar um ID antigo após unregister/re-register.

O probe C confirma `sizeof(FSFileID) == 8`, alinhamento 4, `arc` no offset 0 e `file_id` no offset 4. Isso valida o layout, não a existência dos símbolos `FS_ConvertPathToFileID`/`FS_OpenFileFast`.

## Wire FSFile e memória guest

A revisão atual consultada do Eidos continua tratando FSFile como uma superfície observável completa: inicialização, estado, comprimento/posição, leitura parcial, seek, cancelamento e fechamento são parte do contrato do jogo. No Arkeon, a implementação desta etapa fecha a representação de memória, sem declarar que os símbolos NitroSDK já estão ligados.

O crate `arkeon-pokeplatinum` agora define `FsFileWire`, `FsFileLinkWire`, `FsFileThreadQueueWire`, `FsFilePropertiesWire` e `FsFileArgumentsWire`. O codec little-endian cobre exatamente 0x48 bytes e mantém todo endereço/callback como palavra u32. As propriedades da união são preservadas como quatro palavras; os helpers de comprimento e posição só devem ser usados quando o status indicar arquivo, não diretório.

O probe C da declaração wire mede tamanho, alinhamento e offsets principais de FSFile. O teste Rust compara esses valores com `size_of`, `align_of` e `offset_of`. Isso prova concordância entre o modelo Rust e o header wire próprio do Arkeon, não uma validação contra o checkout externo do NitroSDK.

O novo módulo `arkeon_engine::guest_file` fornece `read_fs_file` e `write_fs_file` sobre `GuestMemoryMap`. Ambos exigem alinhamento de quatro bytes e a região inteira de 0x48 bytes; gravação não altera parte de um objeto quando a extensão não cabe. Nenhum token em `arc`, links, filas ou argumentos é desreferenciado ou convertido em ponteiro host.

O módulo de acesso ao wire não abre nem fecha arquivos sozinho. A sincronização funcional com os handles foi acrescentada em `arkeon_engine::nitro_fs_file_runtime::NitroFsFileRuntime`, descrita a seguir.

## Runtime Rust de FSFile: operações síncronas

Referências de contrato verificadas para esta etapa:

- NitroSDK fixado pelo Platinum: `ntrtwl/NitroSDK@eaae40f199c0a8827947afbc33227b6ba2f9d45c`.
- Headers: `include/nitro/fs/file.h` e `include/nitro/fs/archive.h`.
- Implementação oficial consultada: `libraries/fs/src/fs_file.c`, `fs_command.c` e `fs_command_default.c`.
- Referência de comportamento contínua: Eidos `main@585494cde25dad4a663d2e46ea58448e542034a3`, `docs/files.md`, `docs/boot.md` e a superfície pública de arquivo.

O adaptador próprio `NitroFsFileRuntime` conecta `FsFileWire` a `NitroFsFileRegistry` para o archive ROM principal. A API central opera sobre uma instância Rust `&mut FsFileWire`; a fachada `GuestNitroFsFileBridge` agora faz a leitura/gravação real desse wire por `GuestMemoryMap`, mantendo os tokens como endereços guest opacos.

Transições já modeladas:

- `init_file`: reproduz `FS_InitFile` do SDK fixado. Limpa links, archive, status, comando e fila; preserva intencionalmente `error`, `prop` e `arg`, campos que a função oficial não zera.
- `convert_path_to_file_id`: resolve caminho FNT e devolve o par wire `{ arc, file_id }` para o token ROM configurado.
- `open_file`: fluxo `FS_OpenFile` = resolução do caminho seguida de abertura rápida.
- `open_file_fast`: abre pelo File ID FAT, registra o handle no registry e popula `prop.file.own_id/top/bottom/pos` com offsets absolutos da imagem. A etapa oficial `OPENFILEFAST` chama internamente `OPENFILEDIRECT`; o comando final que permanece no objeto é portanto `FS_COMMAND_OPENFILEDIRECT`, e os três argumentos refletem top, bottom e índice.
- `open_file_direct`: aceita o token guest do ROM principal e a faixa `top/bottom/index`, preserva esses argumentos no wire, envia `FS_COMMAND_OPENFILEDIRECT` ao mesmo registry da sessão e atualiza as propriedades absolutas/status do FSFile. O registry mantém a semântica de hint FAT autoritativo ou busca da primeira entrada quando o hint está fora da tabela.
- `read_file`: reflete `FSReadFileInfo` (token de destino, comprimento original e comprimento limitado), marca operação síncrona, preserva leitura curta no EOF e avança o cursor absoluto.
- `seek_file`: ajusta diretamente `prop.file.pos`, com base em top, posição atual ou bottom e clamp ao intervalo do arquivo. Como no NitroSDK, não envia um comando nem altera command/stat/error.
- `get_length/get_position`: consultam os helpers inline sobre os campos absolutos wire.
- `close_file`: fecha o handle e limpa archive, comando e flags IS_FILE/IS_DIR, preservando a extensão no union prop.

Os resultados e bits de estado são os valores do SDK fixado: SUCCESS, FAILURE e BUSY; BUSY, SYNC, ASYNC, CANCEL, OPERATING, IS_FILE e IS_DIR. Os testes usam apenas ROM sintética e verificam preservação de campos de `FS_InitFile`, path→ID, offsets FAT absolutos, encadeamento FAST→DIRECT, leitura curta/EOF, seek/clamp, fechamento e recusas de estado/archive não suportados.

### Objeto FSFile e buffers na memória guest

O módulo `arkeon_engine::guest_nitro_fs_file::GuestNitroFsFileBridge` compõe o runtime e os helpers `guest_file`/`guest_memory`:

- lê o objeto FSFile completo (0x48 bytes) do endereço guest validado e grava o wire atualizado depois da operação;
- usa o endereço guest FSFile como chave numérica do registry; não converte o token em ponteiro host;
- lê caminhos NUL-terminated da memória guest, com limite defensivo de 4096 bytes e validação UTF-8;
- implementa o fluxo Rust path→FSFileID, grava os dois u32 `{arc, file_id}` no destino guest e lê o mesmo wire de oito bytes para abrir por FAST;
- para FS_ReadFile, calcula o comprimento máximo dentro de `bottom - pos`, valida a extensão do buffer guest antes de iniciar a leitura e só então grava os bytes e o novo FSFile; buffer nulo, não mapeado ou menor não avança o cursor;
- para FS_OpenFileDirect, recebe o token archive e os valores escalares da faixa, executa a abertura pelo registry da sessão e grava o wire atualizado; tokens guest continuam opacos e nenhum ponteiro host é derivado deles;
- consulta comprimento/posição diretamente do FSFile persistido em memória.

Os testes cobrem path guest→FSFileID guest→open FAST→read→seek→close e a rejeição de buffer guest curto sem mover o cursor, sempre com ROM e memória sintéticas.

**Integração com a sessão principal:** `NitroFsFileRuntime` agora é uma fachada genérica sobre um registry próprio ou emprestado. `NitroFsArchiveSession::with_guest_files` empresta o `NitroFsFileRegistry` que pertence ao `NitroFsRuntime` da sessão, usando o token do archive ROM já registrado; portanto open/read/seek/close usam os mesmos handles da sessão, sem criar uma segunda tabela. A operação fica dentro de `with_files`: cada chamada retém um lease temporário e, enquanto houver FSFile aberto, a sessão mantém um lease persistente que bloqueia unregister/unload até o último close. Um teste de integração cobre esse ciclo completo por memória guest. A fachada ainda está limitada ao archive ROM principal. A string guest é decodificada como UTF-8; a FFI final deverá confirmar e aplicar a convenção de bytes dos callsites reais de Platinum.
## Contexto de execução guest

O módulo `arkeon_engine::nitro_fs_guest_context::NitroFsGuestContext` compõe uma única `NitroFsArchiveSession` com o `GuestMemoryMap` que contém os objetos guest. O contexto centraliza:

- inicialização NitroFS e registro/configuração do wire archive `rom`;
- carga e descarga das tabelas FAT/FNT na Main Arena;
- `FS_InitFile`, conversão path→FSFileID, abertura por caminho/ID ou faixa direta ROM (`FS_OpenFileDirect`), leitura, seek, consulta de comprimento/posição e close;
- retenção do registry e dos leases da sessão principal em todas as operações de arquivo.

O mapa guarda backings host emprestados, e seu lifetime impede que sejam movidos/liberados enquanto o contexto existir. O contexto não converte um token guest em ponteiro host nem assume a propriedade da RAM do jogo. O teste sintético exercita o ciclo de archive e FSFile através dessa única instância, usando um leitor de cartucho com empréstimo local.

**Limite importante para a FFI:** esse contexto é uma API Rust tipada, não um objeto C exportado. As funções C de Platinum recebem ponteiros nativos do processo (`FSFile *`, `const char *`, buffers), enquanto os campos pointer-like dentro dos objetos wire permanecem tokens guest u32. A futura borda C precisa adaptar esses ponteiros nativos para os valores/slices Rust com uma fronteira estreita e auditada; não pode converter `FSFile.arc`, `FSFileID.arc` ou outros tokens u32 em ponteiros host. O bootstrap ainda não constrói esse contexto com a RAM real do jogo, e nenhum símbolo C NitroFS foi exportado.

A revisão de código `c493f361ea2c4f107239ae6c006484d1159ca3ff379f618211ee3a5926b417aa` passou integralmente na CI `46974151732`: testes, formatação e Clippy em Linux/Windows, além da compilação runtime/ABI Android arm64.

**Escopo que ainda não está concluído:** não há símbolos C NitroSDK exportados (`FS_InitFile`, `FS_OpenFile`, `FS_OpenFileFast`, `FS_OpenFileDirect`, `FS_ReadFile`, `FS_SeekFile`, `FS_CloseFile` etc.); a superfície Rust guest usa somente o ROM principal, não archives arbitrários; escrita, arquivos temporários através do wire, cancelamento, filas/threads e I/O assíncrono ainda não foram ligados. A adaptação dos ponteiros C nativos e a conversão final de resultados para BOOL/`s32` pertencem à próxima fronteira FFI. Isso não inicializa NitroFS por si só nem comprova um boot de Platinum.

## Limite de ABI

O registry Rust não desreferencia ponteiros FSFile. `GuestNitroFsFileBridge` lê e grava o wire `FsFileWire` pela `GuestMemoryMap` e pode operar através de `NitroFsGuestContext`, que compõe o mapa com a sessão/registry/leases compartilhados. Também valida buffers e strings guest antes de utilizá-los. O bootstrap da aplicação ainda não constrói o contexto sobre a memória real do jogo; a adaptação de ponteiros nativos C para objetos/slices Rust, a exportação dos símbolos C e a resolução de archives fora do ROM principal continuam pendentes. O wire `FSFileID` de oito bytes tem representação Rust `#[repr(C)]` e declaração C com asserts de tamanho/alinhamento/offsets. O `FsFileWire` de 0x48 bytes tem codec Rust e verificação cruzada de layout contra a declaração wire C própria do Arkeon. Ainda não há símbolos C NitroSDK exportados. O probe C mede o modelo próprio do Arkeon, não substitui a execução do probe externo contra o checkout NitroSDK fixado.

A revisão NitroSDK fixada pelo build de Platinum declara `FSFile` no header `include/nitro/fs/file.h`; o probe externo `scripts/probe_nitrosdk_fs_layout.sh` existe, mas ainda não foi executado neste ambiente porque não há checkout local validado do SDK. O tamanho 0x48 citado pelo Eidos para Black/White é uma referência auxiliar, não a prova do layout de Platinum. O campo `dummyAC` em `src/overlay005/bdhc.c` também não é usado como prova de tamanho.

O helper wire `FS_GetAttachedArchive` atualmente converte o token u32 em ponteiro C por cast; esse ponteiro **não** pode ser dereferenciado enquanto não existir um registry que resolva tokens de archive para objetos hospedeiros válidos. A implementação C também precisa atualizar os campos/flags do wire FSFile ao abrir, ler, fazer seek e fechar.

## Pendências

- executar o probe opcional contra o checkout NitroSDK local na revisão fixada e comparar o modelo wire do Arkeon;
- ligar a FFI nativa a `NitroFsGuestContext`, traduzindo ponteiros C nativos para objetos/slices validados e resolvendo `FSFile.arc`/FSFileID pelo registry sem casts de token para ponteiros reais;
- exportar os símbolos C NitroSDK FS_InitFile, FS_OpenFile, FS_OpenFileFast, FS_OpenFileDirect, FS_ReadFile, FS_WriteFile, FS_SeekFile, FS_GetLength, FS_GetPosition e FS_CloseFile; as transições Rust guest de open/read/seek/close já estão implementadas para o ROM principal;
- criar o objeto guest `FSArchive` do archive `rom`, ligar seus campos FAT/FNT/tabela ao handle Main Arena e resolver os tokens `FSFile.arc`/ `FSFileID.arc`;
- implementar o caminho assíncrono usado pelos overlays e sua espera conforme Nitro OS;
- conectar o serviço ao VFS privado/mods quando essa camada existir;
- sincronizar o `FsFileWire` mapeado em memória guest com o `NitroFsFileRegistry` (status, comando, resultado, extensão e cursor) em transições de open/read/seek/close;
- criar o contexto C de FS Nitro ligado a uma única `NitroFsArchiveSession`, de modo que os símbolos exportados usem `with_guest_files` e a memória guest viva do runtime;
- exportar a borda C original para `FS_InitFile`, `FS_OpenFile`, `FS_OpenFileFast`, `FS_ReadFile`, `FS_SeekFile`, `FS_GetLength`, `FS_GetPosition` e `FS_CloseFile`, mapeando `Result` para BOOL/`s32` conforme cada assinatura e preservando tokens guest opacos;
- implementar escrita/arquivo em memória, estado ocupado/cancelamento, archives arbitrários, filas de comando e I/O assíncrono usado por overlays;
- manter a validação Windows/Linux/Android arm64 verde a cada etapa.

A implementação nesta etapa é código novo do Arkeon. Eidos é a referência de comportamento, não fonte de código, assets ou subsistemas.

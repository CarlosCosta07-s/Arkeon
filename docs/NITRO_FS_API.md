# Adaptador síncrono da API Nitro FS — Arkeon

## Referências consultadas

Consulta em 02/12/2026:

- Eidos main: https://github.com/Project-Holon/eidos
- SHA observado em 02/12/2026: `3a1427397ca6de66e07466d2a6e7d52797e23e65`
- Contrato de arquivos/VFS/overlays: https://github.com/Project-Holon/eidos/blob/3a1427397ca6de66e07466d2a6e7d52797e23e65/docs/files.md
- Implementação de referência de FS: https://github.com/Project-Holon/eidos/blob/3a1427397ca6de66e07466d2a6e7d52797e23e65/sdk/fs.c
- Boot Eidos: https://github.com/Project-Holon/eidos/blob/3a1427397ca6de66e07466d2a6e7d52797e23e65/docs/boot.md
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

A consulta contínua ao Eidos em 02/12/2026 (main `3a1427397ca6de66e07466d2a6e7d52797e23e65`, documento `docs/files.md`) confirmou um contrato importante: o arquivo lido pelo jogo pode vir de uma camada local em vez dos bytes originais. A ordem observável é mod de maior prioridade, desempate pelo carregamento mais recente, raiz de dados extraídos e, no Arkeon, por último, os bytes originais do cartucho.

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

A revisão atual do Eidos (`3a1427397ca6de66e07466d2a6e7d52797e23e65`, `docs/files.md`) confirma dois níveis de substituição: arquivo completo e membro individual de NARC. O Arkeon implementa agora o segundo nível com estruturas próprias:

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

A revisão atual do Eidos (`3a1427397ca6de66e07466d2a6e7d52797e23e65`, consultada em 02/12/2026) define a seleção da faixa desta forma. O Arkeon agora reproduz esse comportamento em Rust, por código próprio, limitado ao archive ROM principal:

- Se `end < start`, a operação falha.
- Se `file_id_hint` aponta para uma entrada FAT existente, essa entrada é obrigatória: a faixa precisa estar inteiramente dentro dela. Um hint válido incompatível falha sem procurar outra entrada.
- Se o hint está fora do número de entradas FAT (incluindo `u32::MAX`), a sessão percorre a FAT e escolhe a primeira entrada não vazia que contém a faixa.
- Se a faixa coincide exatamente com a extensão inteira da entrada, o arquivo FAT completo é aberto. Isso evita fixar a extensão ao tamanho original do cartucho e permite que uma futura camada de substituição sirva um arquivo maior ou menor.
- Uma subfaixa preserva o offset interno e o comprimento solicitado, inclusive faixa vazia quando válida dentro de uma entrada indicada.

A operação está encadeada por `HostFileSystem::open_rom_direct`, `SessionHostFileSystem::open_rom_direct`, `NitroFileApi::open_rom_direct`, `NitroFsFileRegistry::open_rom_direct` e `NitroFsArchiveSession::open_main_rom_direct`. A sessão mantém o lease do archive ROM enquanto o objeto FSFile lógico permanece aberto.

Limites mantidos explicitamente: ainda não há resolução de archives guest arbitrários, símbolo C exportado ou escrita dos campos/status inline do FSFile. A substituição VFS e o merge de membros NARC existem no serviço Rust para o archive principal. Portanto, isto é paridade comportamental Rust-side desta operação, não a ABI NitroSDK completa.

## Wire FSFileID

`FsFileIdWire` é a representação Rust `#[repr(C)]` do par Nintendo DS `{ arc: u32, file_id: u32 }`. A sessão converte caminho FNT para esse par e aceita a abertura pelo archive ROM após validar o token guest e o limite do File ID.

O formato wire não tem campo para chave de sessão ou geração; por isso o adapter C só pode validar o archive que está registrado no momento. O ID Rust interno, que carrega sessão + geração, continua sendo usado em operações que precisam detectar um ID antigo após unregister/re-register.

O probe C confirma `sizeof(FSFileID) == 8`, alinhamento 4, `arc` no offset 0 e `file_id` no offset 4. Isso valida o layout, não a existência dos símbolos `FS_ConvertPathToFileID`/`FS_OpenFileFast`.

## Wire FSFile e memória guest

A revisão atual consultada do Eidos continua tratando FSFile como uma superfície observável completa: inicialização, estado, comprimento/posição, leitura parcial, seek, cancelamento e fechamento são parte do contrato do jogo. No Arkeon, a implementação desta etapa fecha a representação de memória, sem declarar que os símbolos NitroSDK já estão ligados.

O crate `arkeon-pokeplatinum` agora define `FsFileWire`, `FsFileLinkWire`, `FsFileThreadQueueWire`, `FsFilePropertiesWire` e `FsFileArgumentsWire`. O codec little-endian cobre exatamente 0x48 bytes e mantém todo endereço/callback como palavra u32. As propriedades da união são preservadas como quatro palavras; os helpers de comprimento e posição só devem ser usados quando o status indicar arquivo, não diretório.

O probe C da declaração wire mede tamanho, alinhamento e offsets principais de FSFile. O teste Rust compara esses valores com `size_of`, `align_of` e `offset_of`. Isso prova concordância entre o modelo Rust e o header wire próprio do Arkeon, não uma validação contra o checkout externo do NitroSDK.

O novo módulo `arkeon_engine::guest_file` fornece `read_fs_file` e `write_fs_file` sobre `GuestMemoryMap`. Ambos exigem alinhamento de quatro bytes e a região inteira de 0x48 bytes; gravação não altera parte de um objeto quando a extensão não cabe. Nenhum token em `arc`, links, filas ou argumentos é desreferenciado ou convertido em ponteiro host.

Continuam pendentes a sincronização desse wire com `NitroFsFileRegistry`, os flags/command/result de cada operação e a ABI C dos símbolos NitroSDK. Este módulo prepara a passagem segura de estado, mas não abre/fecha arquivos por si só.

## Limite de ABI

O registry Rust não desreferencia ponteiros FSFile. A leitura/gravação de seus bytes ocorre somente por `guest_file` e `GuestMemoryMap`, com intervalo e alinhamento validados. O wire `FSFileID` de oito bytes tem representação Rust `#[repr(C)]` e declaração C com asserts de tamanho/alinhamento/offsets. O `FsFileWire` de 0x48 bytes agora tem codec Rust e verificação cruzada de layout contra a declaração wire C do Arkeon. Ainda não há símbolos C NitroSDK que encaminhem conversão de caminho ou abertura por ID. O probe mede apenas o modelo de compatibilidade do Arkeon, não a equivalência binária com os headers externos do SDK.

A revisão NitroSDK fixada pelo build de Platinum declara `FSFile` no header `include/nitro/fs/file.h`; o probe externo `scripts/probe_nitrosdk_fs_layout.sh` existe, mas ainda não foi executado neste ambiente porque não há checkout local validado do SDK. O tamanho 0x48 citado pelo Eidos para Black/White é uma referência auxiliar, não a prova do layout de Platinum. O campo `dummyAC` em `src/overlay005/bdhc.c` também não é usado como prova de tamanho.

O helper wire `FS_GetAttachedArchive` atualmente converte o token u32 em ponteiro C por cast; esse ponteiro **não** pode ser dereferenciado enquanto não existir um registry que resolva tokens de archive para objetos hospedeiros válidos. A implementação C também precisa atualizar os campos/flags do wire FSFile ao abrir, ler, fazer seek e fechar.

## Pendências

- executar o probe opcional contra o checkout NitroSDK local na revisão fixada e comparar o modelo wire do Arkeon;
- adicionar uma tabela de tokens FSArchive e resolver `FSFile.arc`/FSFileID sem casts de token para ponteiros reais;
- exportar e implementar FS_InitFile, FS_OpenFile, FS_OpenFileFast, FS_OpenFileDirect, FS_ReadFile, FS_WriteFile, FS_SeekFile, FS_GetLength, FS_GetPosition e FS_CloseFile;
- criar o objeto guest `FSArchive` do archive `rom`, ligar seus campos FAT/FNT/tabela ao handle Main Arena e resolver os tokens `FSFile.arc`/ `FSFileID.arc`;
- implementar o caminho assíncrono usado pelos overlays e sua espera conforme Nitro OS;
- conectar o serviço ao VFS privado/mods quando essa camada existir;
- sincronizar o `FsFileWire` mapeado em memória guest com o `NitroFsFileRegistry` (status, comando, resultado, extensão e cursor) em transições de open/read/seek/close;
- ligar a sessão Rust aos símbolos C NitroSDK e exportar os adaptadores de arquivo; manter a validação Windows/Linux/Android arm64 verde a cada etapa.

A implementação nesta etapa é código novo do Arkeon. Eidos é a referência de comportamento, não fonte de código, assets ou subsistemas.

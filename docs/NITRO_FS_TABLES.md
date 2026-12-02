# Tabelas NitroFS do cartucho — preparação para FS_LoadTable

## Referências e comparação contínua

Consulta em 02/12/2026:

- Eidos `main` observado: `c78a975782c0a6fa1b9f38d0fcd7d8c17c443e21`
- Implementação Eidos de arquivos: https://github.com/Project-Holon/eidos/blob/c78a975782c0a6fa1b9f38d0fcd7d8c17c443e21/sdk/fs.c
- Contrato de runtime: https://github.com/Project-Holon/eidos/blob/c78a975782c0a6fa1b9f38d0fcd7d8c17c443e21/docs/runtime.md
- Fonte NitroSDK fixada pelo build de Platinum: `ntrtwl/NitroSDK`, revisão `eaae40f199c0a8827947afbc33227b6ba2f9d45c`
- Contrato declarado pelo SDK: https://github.com/ntrtwl/NitroSDK/blob/eaae40f199c0a8827947afbc33227b6ba2f9d45c/include/nitro/fs/file.h
- Implementação NitroSDK consultada para o comportamento de tabela: https://github.com/ntrtwl/NitroSDK/blob/eaae40f199c0a8827947afbc33227b6ba2f9d45c/libraries/fs/src/fs_archive.c

O Eidos continua sendo a referência de comportamento e qualidade do sistema hospedeiro de arquivos, handles e launcher. A revisão atual também trata a compatibilidade com dumps modificados separadamente da validação de integridade e mantém as operações de arquivo isoladas em handles do host. Isso não torna o seu código fonte do Arkeon.

Para Platinum, a inicialização real chama `FS_Init(1)`, mede o espaço por `FS_GetTableSize()` e chama `FS_LoadTable(ptr, size)` sobre uma alocação da Main Arena. No NitroSDK fixado, `FS_GetTableSize` delega a `FS_TryLoadTable(NULL, 0)`, e `FS_LoadTable` reporta sucesso quando a capacidade recebida cobre o tamanho exigido.

A rotina do SDK organiza os dados em memória na ordem FAT e depois FNT. O primeiro byte da FAT é alinhado a 32 bytes; o tamanho requerido inclui 32 bytes de margem para esse alinhamento e o total é arredondado para o próximo limite de 32 bytes:

\[
\operatorname{required} =
\operatorname{align}_{32}(\operatorname{fat\_size}+\operatorname{fnt\_size}+32)
\]

A implementação do Arkeon abaixo reproduz esse contrato de buffer, mas usa validação estrita de intervalos, limites de alocação e erro explícito. Ela não copia a implementação NitroSDK nem simula a existência de um archive registrado.

## Implementação Arkeon

Módulo: `arkeon_engine::nitro_fs_tables`

### `NitroFsTableImage::read_from(reader)`

- Lê e valida o cabeçalho NDS e o tamanho declarado da imagem.
- Confere os intervalos da FNT, FAT e tabelas de overlays ARM9/ARM7.
- Rejeita sobreposição entre as regiões validadas.
- Limita FAT e FNT antes de reservar memória.
- Exige que o tamanho FAT seja não nulo e múltiplo de oito bytes.
- Lê os bytes brutos da FAT e da FNT para cópias controladas pelo host.
- Calcula uma única vez o tamanho que será necessário para carregar as tabelas no heap do jogo.

Os bytes brutos mantêm as posições e referências FAT/FNT originais do cartucho. O parser `NitroFs` continua sendo a fonte de metadados seguros para abrir arquivos por caminho e ID; este módulo resolve a necessidade adicional da cópia bruta usada pela inicialização do Nitro FS.

### `required_size()`

Retorna o tamanho de buffer exigido, usando a fórmula do NitroSDK com aritmética verificada. Overflow retorna erro durante a construção da imagem, não um tamanho truncado.

### `load_into(memory)`

- Recusa um buffer menor do que `required_size()` sem modificar um único byte.
- Calcula o endereço efetivo do slice e encontra o primeiro endereço alinhado a 32 bytes.
- Copia a FAT a partir desse endereço.
- Copia a FNT imediatamente após a FAT.
- Retorna offsets e comprimentos relativos ao slice original, para que a futura ponte C possa manter os tokens/posições de guest sem guardar ponteiros do host dentro do FSFile.

O espaço de margem no tamanho requerido cobre qualquer deslocamento inicial entre zero e 31 bytes. Um teste percorre todos os 32 resíduos de alinhamento, confirma a posição alinhada da FAT, a sequência FAT/FNT e a ausência de escrita além do slice.

A API adicional `NitroFsTableImage::load_view_into(memory)` devolve `NitroFsTableView`, uma visão somente leitura que empresta o buffer original. Os métodos `fat()`, `fnt()`, `layout()` e `buffer()` expõem os slices/offsets sem copiar os dados. Enquanto a visão existir, o borrow checker impede que o chamador reutilize ou modifique o buffer por outra referência mutável. Isso protege o tempo de vida do buffer dentro do Rust; não converte o slice num endereço guest nem registra a tabela num `FSArchive` C.

## Testes sintéticos

O módulo contém testes para:

1. fórmula de tamanho e overflow;
2. ordem FAT-antes-de-FNT e endereço FAT alinhado a 32 bytes;
3. todos os 32 alinhamentos possíveis do buffer, sem ultrapassar os limites;
4. buffer insuficiente sem mutação;
5. rejeição de FNT/FAT sobrepostas;
6. rejeição de regiões fora da imagem;
7. validação do CRC do cabeçalho antes de carregar tabelas.

Os testes usam uma imagem sintética criada em memória; nenhum cartucho, ROM, dado extraído ou arquivo de jogo é incorporado ao repositório.

## Sessão composta com o registry de arquivos

O módulo `arkeon_engine::nitro_fs_runtime::NitroFsRuntime` reúne as duas representações do mesmo cartucho:

1. `NitroFsTableImage` lê as tabelas FAT/FNT brutas e prepara a cópia alinhada destinada ao buffer de heap fornecido pelo chamador.
2. `NitroFs` valida o sistema de arquivos e cria o índice usado para resolução de caminhos e leitura sob demanda.
3. `NitroFsFileRegistry` associa os objetos FSFile do jogo a handles de sessão e usa esse mesmo leitor do cartucho.

A sessão empresta um único leitor `Read + Seek + Send` ao seu tempo de vida; não duplica a abertura de caminho nem mantém duas imagens de ROM. O chamador continua dono do leitor e da memória que representa a Main Arena. A sessão exige uma chamada explícita a `init(default_dma_no)`, preserva o valor DMA e rejeita inicialização repetida. Depois disso `get_table_size()` devolve o tamanho exigido. `load_tables_into()` copia FAT/FNT para o slice e registra offsets/tamanhos; `load_table_view_into()` faz a mesma operação e devolve `NitroFsTableView`, mantendo o buffer emprestado somente para leitura. `loaded_tables()` guarda somente offsets/tamanhos, nunca um ponteiro de host; `unload_tables()` invalida esses metadados lógicos e os devolve ao proprietário sem tocar no buffer; `files()` fornece o registry sincronizado.

Testes sintéticos da sessão cobrem a criação, cópia alinhada, visão emprestada FAT/FNT, buffer insuficiente sem mutação, unload lógico que preserva a memória do chamador, exigência de init, inicialização única e abertura/leitura/fechamento de arquivo na mesma sessão. A sessão modela o estado lógico FS_Init/FS_GetTableSize/FS_LoadTable no lado Rust, mas não registra ainda o archive `rom` no NitroSDK nem exporta os símbolos C. O valor DMA é preservado para a futura ABI, mas o backend hospedeiro lê o cartucho por I/O normal e não usa DMA de hardware. A visão emprestada mantém o slice vivo dentro do Rust, porém ainda não liga esse buffer ao estado de `FSArchive` nem aos campos inline do wire FSFile.

## Reserva FAT/FNT pela Main Arena de Platinum

A sessão de alto nível está em `arkeon_engine::nitro_fs_archive_session::NitroFsArchiveSession`. Ela compartilha o mesmo `FsArchiveTokenRegistry` com `NitroFsRuntime` e liga o carregamento das tabelas ao heap já existente de Platinum:

- `load_tables_from_main_arena(&mut PlatinumHeapRuntime)` consulta `FS_GetTableSize`, reserva o tamanho calculado na ponta low de `OsArenaId::Main`, com alinhamento de 32 bytes, e preenche a região por uma closure escopada do próprio `PlatinumHeapRuntime`;
- a sessão guarda somente `OsArenaAllocation`, um handle opaco; nunca mantém um ponteiro host para a Main Arena;
- `load_table_view_into` devolve `NitroFsArchiveTableView`, que mantém um lease do archive ROM enquanto FAT/FNT forem emprestadas;
- `unload_tables_from_main_arena` exige zero arquivos abertos e zero leases externos, depois libera a reserva pelo allocator de Platinum e só então limpa o estado lógico;
- a liberação respeita LIFO. Se outra alocação low vier depois da FAT/FNT, o unload falha sem apagar os metadados nem perder o handle; o chamador pode remover a alocação posterior e repetir;
- `unload_tables()` comum recusa uma tabela que ainda pertença à reserva Main Arena, evitando liberar a referência sem devolver a alocação.

A memória é a mesma gerenciada por `OsArenaManager` e `PlatinumHeapRuntime`; não existe um segundo alocador ou buffer paralelo para NitroFS. O proprietário do heap continua responsável pelo tempo de vida da Main Arena.

Testes de integração agora cobrem escrita/leitura FAT/FNT no backing compartilhado, alinhamento e tamanho da reserva, bloqueio de unload enquanto a reserva está ativa, rollback LIFO sem perder estado, lease de visão emprestada e unregister somente depois do unload. Os workflows Windows, Linux e Android arm64 passaram na revisão validada.

## Limites ainda abertos

Esta etapa **não** implementa ainda o ciclo de vida inteiro do Nitro FS. Permanecem pendentes:

- criar e registrar o objeto guest archive `rom` equivalente a `FSi_InitRom`, preenchendo os campos de archive com um token guest resolvido pelo registry;
- ligar o token a `FSFile.arc`/ `FSFileID.arc` e refletir os campos/status observáveis no wire FSFile C;
- exportar os símbolos C `FS_Init`, `FS_GetTableSize`, `FS_LoadTable` e `FS_UnloadTable`, encaminhando-os para a sessão Rust;
- validar chamadas repetidas a `FS_LoadTable`, integrar `FS_OpenFileFast`/`FS_OpenFileDirect` e o serviço de escrita/arquivo temporário;
- integrar operações assíncronas e o ciclo de vida de overlays ao dispatcher/threads Nitro OS.

A sessão Rust reserva FAT/FNT na Main Arena do `PlatinumHeapRuntime`, mantém apenas o handle da alocação e libera-a com guardas de arquivo/lease e ordem LIFO. Os testes e os checks Windows/Linux/Android arm64 desta integração passaram. Isso ainda não significa que os símbolos C `FS_Init`/`FS_LoadTable`, NitroMain ou o boot de Platinum já funcionem de ponta a ponta.

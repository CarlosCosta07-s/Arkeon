# Serviço hospedeiro de arquivos NitroFS

## Referência funcional consultada

Em 02/12/2026, a referência Project-Holon/eidos/main foi consultada no SHA `cdcc39691aa5cbb82cc329162f247b4841106a0f`, em especial:

- [Eidos — Files, overlays and the first-run extractor](https://github.com/Project-Holon/eidos/blob/f3c8433d06c32487f9453d8eac46cad5b27ba314/docs/files.md)
- [Eidos — boot and file system shim](https://github.com/Project-Holon/eidos/blob/f3c8433d06c32487f9453d8eac46cad5b27ba314/docs/boot.md)
- [Eidos — FS source surface](https://github.com/Project-Holon/eidos/blob/f3c8433d06c32487f9453d8eac46cad5b27ba314/sdk/fs.h)

A referência mostra que o jogo não consome apenas arquivos inteiros por caminho. O contrato de comportamento abrange resolução NitroFS, IDs FAT/FNT, leitura parcial, seek, posição, comprimento, fechamento, abertura por faixa da imagem e arquivos temporários em memória. A camada do Eidos também introduz resolução por camadas e substituição de membros NARC. Esse comportamento é a meta de compatibilidade; o código, os tipos, as estruturas e o formato de mods do Arkeon são próprios.

## Contrato real de Platinum

A revisão fixada de `pret/pokeplatinum` é `79f40c44924565dc1e88a498db9728f633dabe01`.

A chamada de inicialização pode ser conferida em [src/system.c](https://github.com/pret/pokeplatinum/blob/79f40c44924565dc1e88a498db9728f633dabe01/src/system.c):

1. `InitSystem` configura OS/GX, heaps, tarefas e interrupções.
2. Chama `FS_Init(1)`.
3. Obtém o tamanho da tabela por `FS_GetTableSize()`.
4. Reserva espaço no heap principal.
5. Chama `FS_LoadTable(fsTable, fsTableSize)`.

Os leitores de NARC em [src/narc.c](https://github.com/pret/pokeplatinum/blob/79f40c44924565dc1e88a498db9728f633dabe01/src/narc.c) guardam um `FSFile` dentro da estrutura `NARC` e usam operações de seek/read para obter as regiões FATB/FIMG e os membros. Outros chamadores também abrem arquivos por caminho e leem partes específicas, como [src/pokemon.c](https://github.com/pret/pokeplatinum/blob/79f40c44924565dc1e88a498db9728f633dabe01/src/pokemon.c).

A documentação de Eidos descreve um `FSFile` de 0x48 bytes para o SDK/port de Black/White. **Esse tamanho não foi assumido para Platinum.** O header NitroSDK/NTR efetivamente usado pelo build upstream não está versionado em `pret/pokeplatinum`; o layout, alinhamento, offsets, convenções de chamada e assinaturas precisam ser confirmados antes de exportar qualquer símbolo C ou declarar equivalência ABI.

## Implementação original do Arkeon

### `arkeon-cartridge::NitroFs`

O leitor Rust de NitroFS mantém os metadados FAT/FNT e agora fornece:

- caminho normalizado para ID FAT, com prefixo `rom:`, barra inicial, segmentos `.`/`..` sem escape da raiz e comparação ASCII sem distinção de caixa;
- extensão FAT absoluta de um ID;
- comprimento de uma entrada FAT;
- leitura de uma faixa de bytes sem materializar o arquivo completo;
- acesso a entradas FAT sem nome FNT quando o ID existe.

O mapa interno usa chaves normalizadas, mas o caminho original do arquivo permanece disponível nos metadados. Os testes adicionados usam ROMs sintéticas e cobrem caminhos, extensões, leitura curta, EOF e IDs inválidos.

### `arkeon_engine::host_fs::HostFileSystem`

O serviço base mantém uma tabela de handles opacos. Cada handle contém identidade de sessão, índice e geração, nunca ponteiro cru. Quando um slot é fechado e reutilizado, a geração muda; se a geração se esgotar, o slot é aposentado e nunca reutilizado. Handles criados por outra instância são rejeitados.

A fachada `arkeon_engine::host_fs_session::SessionHostFileSystem`, adicionada depois, é a fronteira recomendada para chamadores do runtime e para a futura ponte C. Ela acrescenta um ID único por sessão e IDs públicos monotônicos que nunca são reutilizados, mantendo internamente a associação com os handles base. Um handle de outra sessão resulta em `ForeignSession`; um handle fechado resulta em `InvalidHandle`.

A API atual oferece:

| Operação | Comportamento |
| --- | --- |
| `open_path` | Abre caminho nomeado no FNT |
| `open_file_id` | Abre entrada FAT pelo ID |
| `open_rom_range` | Abre janela absoluta que precisa caber em uma única entrada FAT |
| `open_memory_file` | Cria arquivo temporário de memória com capacidade fixa |
| `read` | Lê parcialmente e permite leitura curta no EOF |
| `write` | Escreve somente em arquivo temporário, sem aumentar sua capacidade |
| `seek` | Move cursor a partir do início, posição atual ou fim, rejeitando posições fora dos limites |
| `file_length` / `file_position` | Consulta tamanho e cursor |
| `close` | Fecha handle e invalida a geração |
| `open_handle_count` | Informa quantos handles permanecem abertos |

Arquivos originados no cartucho são somente leitura. Arquivos em memória são buffers próprios, mantidos vivos enquanto o handle existe, com comprimento fixo e escrita limitada. A tabela e o leitor são protegidos por mutex; a camada é headless e não depende de janela ou GPU.

Arquivos:
- `crates/nds-format/src/nitrofs.rs`
- `crates/engine/src/host_fs.rs`
- `crates/engine/src/host_fs_session.rs`
- `crates/engine/src/lib.rs`

## VFS de arquivos completos e raízes locais

A revisão do Eidos `cdcc39691aa5cbb82cc329162f247b4841106a0f`, em `docs/files.md`, documenta a precedência de mods, raiz de dados extraídos e fallback NitroFS, além da substituição de arquivos inteiros e membros NARC. O Arkeon implementa as duas granularidades com código próprio, nos módulos `crates/engine/src/data_vfs.rs`, `crates/nds-format/src/narc.rs` e `crates/engine/src/host_fs.rs`.

O formato de manifesto do Arkeon é `arkeon.mod`, com `name` opcional e `priority` inteira opcional. Mods são ordenados por prioridade crescente e, em empate, pela ordem de montagem; a resolução percorre o resultado de trás para frente. A raiz de dados extraídos é fallback depois dos mods e os bytes do cartucho permanecem como fallback final. A normalização de caminhos é compartilhada com o parser FNT. Links simbólicos que saiam da raiz são recusados e streams de arquivo são mantidos abertos por handle.

O serviço integrado atende abertura por caminho, File ID e extensão FAT completa. NARC com overrides de membros é reconstruído e servido por esses mesmos caminhos; faixas estritas por offset continuam usando os bytes físicos da ROM. A raiz de dados e os mods iniciais chegam pelo bootstrap, e `NitroFsFileRegistry` expõe operações para montar, desmontar e limpar mods e substituir a raiz de dados durante a sessão.

Os testes sintéticos cobrem precedência por prioridade e ordem de montagem, substituição de arquivo base, substituição e adição de membros NARC, membro duplicado, índice fora do limite BTAF, rejeição de caminhos que escapam da raiz, recusa de manifesto por link simbólico externo em Unix e leitura mesclada por caminho/File ID/faixa FAT completa com preservação de subfaixas físicas da ROM.

**Ainda não implementado:** ferramenta/UI de mods, instalação/atualização de pacotes, formatos legíveis/conversores, archive guest arbitrário, integração completa com as tabelas de archives e ABI C. A montagem/desmontagem dinâmica invalida o cache para novas aberturas; handles antigos mantêm as imagens e streams já abertos.

## O que ainda não está implementado

Esta etapa **não** equivale ao módulo FS do NitroSDK e não é suficiente para iniciar o jogo. Permanecem pendentes:

1. `FS_Init`, `FS_IsAvailable`, `FS_GetTableSize` e `FS_LoadTable`, incluindo a fórmula, o alinhamento e o conteúdo exato da tabela que Platinum espera.
2. Auditoria do header NTR que define `FSFile`, `FSArchive`, `FSDir`, enums de seek, tipos BOOL/S32/U32, assinaturas e símbolos importados pelos chamadores.
3. Ponte C com as grafias reais dos símbolos usados em Platinum; cada objeto `FSFile` precisará mapear para um `SessionFileHandle`, não para um ponteiro interno do host.
4. Comportamento completo dos arquivos temporários NTR, diretórios, operações assíncronas e callbacks, caso a closure de boot/sessão exija essas APIs.
5. Resolução de dados locais por perfil/cache privado, com recuperação de erro e caminhos seguros.
6. Integração completa com as tabelas de archives do jogo, archive guest arbitrário e ABI C. A camada de arquivos completos, overrides de membros NARC, montagem/desmontagem de roots e invalidação do cache para novas aberturas estão implementados com tipos, manifesto e empacotador próprios; nada do VFS do Eidos foi copiado.
7. Integração com a sequência real de `InitSystem` e execução de chamadores C de Platinum.

## Verificação e estado

Foram adicionados testes sintéticos para leitura parcial, normalização de caminhos, abertura por FAT ID, janelas ROM, arquivo em memória, escrita limitada, recusa de escrita em arquivos de cartucho, seek, EOF, invalidação após fechamento/reutilização de slot e rejeição de handles entre sessões. A cobertura NARC também confere preservação de BTNF, padding de GMIF, substituição de membros, lacunas, expansão do número de membros, limites BTAF, montagem/desmontagem dinâmica e preservação de handles antigos durante mudanças de mod.

A CI mais recente da etapa VFS de arquivos completos aprovou Linux, Windows e Android arm64 (run `46942425855`). A implementação nova de NARC foi enviada depois dessa execução; sua validação específica ainda depende da próxima execução de CI. Não se declara compatibilidade concluída apenas pela existência do código e dos testes.

O serviço é uma fundação original host-side. **Não existe ainda boot nativo de Pokémon Platinum, ABI FS NTR completa ou execução jogável.**

# Auditoria do sistema de arquivos hospedeiro — Platinum

## Referência Eidos consultada

Consulta em 02/12/2026:

- Repositório Eidos: https://github.com/Project-Holon/eidos
- HEAD de `main`: `f3c8433d06c32487f9453d8eac46cad5b27ba314`
- `sdk/fs.c`: https://github.com/Project-Holon/eidos/blob/f3c8433d06c32487f9453d8eac46cad5b27ba314/sdk/fs.c
- `docs/boot.md`: https://github.com/Project-Holon/eidos/blob/f3c8433d06c32487f9453d8eac46cad5b27ba314/docs/boot.md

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
| `src/overlay005/bdhc.c` | Uma estrutura de tarefa começa com `FSFile` e o próximo campo é nomeado `dummyAC`. O nome sugere offset 0xAC, mas precisa de confirmação por `sizeof`/`offsetof` usando o compilador e os headers efetivos do build de Platinum. |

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
- usa handles internos de slot/geração em vez de expor ponteiros de host.

A fachada de sessão acrescenta:
- ID de sessão único no processo;
- ID público de handle monotônico e não reutilizado;
- rejeição explícita de handles recebidos de outra sessão;
- remoção do ID público na operação de close.

O arquivo `crates/engine/Cargo.toml` depende de `arkeon-cartridge`; `lib.rs` exporta `host_fs` e `host_fs_session`.

Essa composição é uma fundação Rust útil. A ABI C, a inicialização NitroSDK e a execução assíncrona ainda não existem.

## Lacunas e riscos que devem ser resolvidos antes da ABI C

1. **ABI `FSFile` de Platinum ainda não medida.** O Eidos documenta 0x48 bytes para seu build de Black/White. O campo `dummyAC` imediatamente posterior ao `FSFile` em `src/overlay005/bdhc.c` é um indício de diferença no layout usado por Platinum. Não declarar `repr(C)`, tamanho 0x48 ou copiar a representação Eidos até executar uma medição `sizeof`, `_Alignof` e `offsetof` com os headers/flags efetivos de Platinum.
2. **O handle de baixo nível não identifica a sessão.** `HostFileHandle` ainda contém somente slot e geração; duas instâncias do tipo bruto podem coincidir. A nova fachada `SessionHostFileSystem` evita que esse handle interno seja entregue aos chamadores: o handle público inclui ID de sessão e um ID monotônico não reutilizado. A futura ABI/runtime deve usar a fachada, nunca guardar ou expor diretamente o handle interno.
3. **Geração do handle interno pode dar a volta.** `close` em `HostFileSystem` incrementa com `wrapping_add`; após reutilizações suficientes, um handle interno antigo poderia voltar a coincidir. A fachada protege seus chamadores porque nunca reutiliza o ID público, mas o tipo bruto continua restrito a uso interno. A médio prazo, tornar o tipo bruto privado ou trocar a geração por política sem wrap.
4. **Seek ainda não representa o contrato NitroSDK.** A API Rust atual rejeita posições além dos limites. O adaptador C do NitroSDK precisa aplicar a semântica de clamp do NitroSDK e devolver BOOL; não deve expor diretamente o erro estrito Rust como se fosse o retorno de `FS_SeekFile`.
5. **ABI C ainda ausente.** Não há `FSFile` opaco, `FS_InitFile`, `FS_OpenFile`, `FS_OpenFileFast`, `FS_OpenFileDirect`, `FS_ReadFile`, `FS_SeekFile`, `FS_GetLength`, `FS_GetPosition` e `FS_CloseFile` exportados pelo Arkeon.
6. **Inicialização/tabelas ausentes.** `FS_Init(1)`, `FS_GetTableSize` e `FS_LoadTable` ainda não são conectados ao `GameRuntime` nem ao planejamento de heap Main do jogo.
7. **Assíncrono/overlay ausentes.** O carregamento de overlay de Platinum usa `FS_LoadOverlayImageAsync` e `FS_WaitAsync`. O HostFileSystem atual é síncrono; não implementa fila assíncrona, estado busy/result, cancelamento, nem ligação com o dispatcher/threads do Nitro OS.
8. **Concorrência granular.** O estado inteiro do serviço está sob um mutex único, de modo que as operações de leitura de diferentes handles são serializadas. Isso é aceitável para a primeira fundação, mas o comportamento de threads/overlays deverá ser medido no código de Platinum e testado antes de liberar a mesma superfície a tarefas concorrentes.
9. **Integração do VFS/mods ausente.** O Eidos serve arquivos e NARC mesclados por sua VFS. O Arkeon ainda não tem sistema de mods nem raiz de dados privada aplicada a esse serviço.

A auditoria não altera `host_fs.rs`: o módulo foi introduzido em commits recentes de outro fluxo de trabalho e suas alterações foram preservadas. A fachada de sessão é uma adição separada em `host_fs_session.rs`. Os testes sintéticos para isolamento entre sessões e não reutilização de IDs públicos foram adicionados, mas a validação CI desse incremento ainda está pendente.

## Próxima sequência técnica

1. Validar por CI a fachada de sessão e usá-la como única entrada para futuros consumidores do serviço.
2. Medir o layout de `FSFile`/estruturas auxiliares com a configuração C usada pelo build host de Platinum; comparar o offset observado `dummyAC` com o layout do compilador.
3. Implementar a superfície síncrona realmente necessária nos chamadores auditados: init, open por caminho, length, read, seek, close.
4. Implementar `FS_Init`/cache de FAT-FNT/tabela com o contrato observado em `src/system.c`.
5. Ligar os arquivos de overlay às entradas corretas da tabela de overlays, com carregamento assíncrono e espera no caminho real do Nitro OS.
6. Testar leitura curta/EOF, seek fora dos limites, handles entre sessões, concorrência, NARC com vários seeks, inicialização das tabelas e boot headless.
7. Não iniciar NitroMain até que as funções de FS necessárias por sua closure tenham implementação ou erro explícito, sem sucesso simulado.

A regra permanente continua: consultar Eidos para o comportamento, mapear os contratos de Platinum e escrever o adaptador Arkeon de forma independente. Nenhum código, asset ou implementação interna do Eidos foi incorporado nesta auditoria.

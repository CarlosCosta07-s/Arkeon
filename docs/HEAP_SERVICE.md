# Fundação do serviço hospedeiro de memória

## Objetivo

O crate `arkeon-ds-services` inicia a camada de serviços hospedeiros separada do renderer, dos formatos de cartucho e da lógica do jogo. O serviço reúne `memory`, `os_arena`, `platinum_heap`, `platinum_heap_init` e `exp_heap`: modelos hospedeiros de arenas, heaps aninhados, cabeçalhos Platinum e alocações expansíveis com intervalos explícitos.

Esta entrega é uma **fundação de gerenciamento de memória**, não uma implementação completa do NitroSDK/NitroSystem e não deve ser ligada diretamente a unidades C de Platinum como se já substituísse `OS_AllocFromHeap`, `Heap_Alloc` ou `NNS_FndAllocFromExpHeapEx`.

## Contratos observados no código de Platinum

A revisão upstream fixada pelo Arkeon contém os seguintes usos e responsabilidades:

- `src/heap.c` define `Heap_InitSystem`, criação/destruição de heaps, alocação normal/at-end, liberação, contagem de blocos e consulta de espaço livre.
- `Heap_Create` e `Heap_CreateAtEnd` reservam uma região no heap-pai e inicializam um heap expansível filho através de funções NNS Fnd. O chamador encaminha `+4` para a criação normal e `-4` para `AtEnd`; `Heap_Alloc`/`Heap_AllocAtEnd` seguem a mesma distinção.
- `Heap_Alloc` e `Heap_AllocAtEnd` acrescentam um cabeçalho interno de 16 bytes à solicitação, armazenam o ID do heap no cabeçalho e encaminham a alocação para o heap expansível com alinhamento de 4 bytes.
- `Heap_Free` recupera o ID armazenado no cabeçalho e devolve a região ao heap correspondente. `Heap_FreeExplicit` também confere o heap informado. `Heap_Realloc` adiciona o header de 16 bytes à nova solicitação, consulta o tamanho atual do bloco e só chama resize quando o bloco já comporta o novo tamanho; o chamador Platinum observado não solicita crescimento.
- `src/system.c` inicializa vários heaps-raiz a partir das arenas do sistema, e depois inicializa tarefas, FS e outros serviços.
- `src/overlay061/ov61_0222B008.c` mostra um caminho separado que inicializa uma arena com `OS_InitAlloc`, cria um heap com `OS_CreateHeap` e define o heap atual.
- `lib/crypto/src/util.c` usa `OS_AllocFromHeap` e `OS_FreeToHeap` como alocador padrão quando não há callbacks próprios.

Referências da revisão upstream fixada:
- [include/heap.h](https://github.com/pret/pokeplatinum/blob/79f40c44924565dc1e88a498db9728f633dabe01/include/heap.h)
- [src/heap.c](https://github.com/pret/pokeplatinum/blob/79f40c44924565dc1e88a498db9728f633dabe01/src/heap.c)
- [src/system.c](https://github.com/pret/pokeplatinum/blob/79f40c44924565dc1e88a498db9728f633dabe01/src/system.c)
- [src/overlay061/ov61_0222B008.c](https://github.com/pret/pokeplatinum/blob/79f40c44924565dc1e88a498db9728f633dabe01/src/overlay061/ov61_0222B008.c)
- [lib/crypto/src/util.c](https://github.com/pret/pokeplatinum/blob/79f40c44924565dc1e88a498db9728f633dabe01/lib/crypto/src/util.c)

A análise desses chamadores e da implementação própria de Platinum orienta a divisão dos serviços. Ela não fornece, por si só, a implementação nem a ABI de todas as funções NitroSDK/NitroSystem chamadas por esses arquivos. O planejador também registra uma pré-condição observada no loop de inicialização: a tabela lógica de índices precisa ter pelo menos `usableHeaps + 1` posições, pois o código escreve o sentinela no índice `usableHeaps`. Configurações menores são rejeitadas para evitar uma escrita fora dos limites.

## O que existe no Arkeon

O crate `arkeon-ds-services` fornece:

- arenas identificadas e com backing storage de capacidade fixa, alocado com alinhamento físico explícito e endereço estável;
- modelo `OsArenaManager` para arenas independentes `Main`/`MainEx`, cursores low/high, reservas alinhadas e liberação LIFO por handles;
- alinhamento físico padrão de 64 bytes, com opção de configurar uma garantia maior por arena;
- rejeição de reservas/alocações cujo alinhamento solicitado exceda a garantia física da arena;
- heaps-raiz que reservam regiões nas arenas;
- arenas de heaps também podem usar uma reserva ativa do OsArenaManager como backing físico, com validação de propriedade e leitura/escrita por operações escopadas; PlatinumHeapSystem permite criar um heap-raiz sobre essa mesma reserva OS;
- heaps-filhos que reservam regiões no heap-pai;
- alocação de baixa e alta extremidade;
- alinhamento explícito por potência de dois;
- controle de intervalos livres e coalescência na liberação;
- handles opacos com ID monotônico, heap proprietário, arena, offset e tamanho;
- leitura/escrita por fatias Rust, limpeza e métricas de capacidade/espaço livre;
- bloqueio da destruição de heaps com alocações ou heaps-filhos ativos;
- um wrapper `PlatinumHeapSystem` com header privado de 16 bytes, heap ID de 8 bits em offset 12, alinhamento de 4 bytes, alocação normal/at-end, `free` e `free_explicit` que validam propriedade;
- um modelo hospedeiro `ExpHeapManager`, separado de `OsArenaManager` e `PlatinumHeapSystem`, com reservas low/high, liberação em ordem arbitrária, coalescência de intervalos livres, métricas de espaço total/maior bloco e destruição condicionada a heap vazio;
- um adaptador `allocate_with_nns_alignment` que traduz o sinal do alinhamento usado pelos chamadores Platinum (`+` low, `-` high), sem expor ponteiros C;
- IDs de grupo por heap para novas alocações, liberação conjunta por grupo com atualização atômica dos metadados de intervalos e visitantes ordenados (somente visualização ou acesso mutável ao payload);
- `shrink` para reduzir uma alocação ativa sem mover seu início, devolver a cauda livre e invalidar o handle anterior; crescimento permanece explicitamente não suportado;
- um planejador `PlatinumHeapInitLayout` que calcula a ordem, os offsets e os tamanhos das cinco tabelas de `Heap_InitSystem` para ponteiros de 32/64 bits, incluindo reserva de 24 slots dinâmicos, índice sentinela e alinhamento do `preSize`;
- um `PlatinumHeapTableState` que materializa as cinco estruturas como vetores Rust tipados, instala os handles-raiz, mapeia IDs lógicos, registra/remove slots dinâmicos com tokens opacos e controla contadores de alocação por heap;
- um `PlatinumHeapRuntime` que coordena a tabela com `PlatinumHeapSystem`: separa o ID lógico gravado no header do handle físico do backend, atualiza contadores em alocação/liberação, preflight de destruição e rollback quando o registro de heap filho falha;
- uma fixture C independente no crate `arkeon-ffi-probe` que mede, com `sizeof(void *)` e `size_t` do compilador atual, os offsets/tamanhos das cinco tabelas de `Heap_InitSystem` e compara o resultado com `PlatinumHeapInitLayout`;
- um `PlatinumHeapInitBlock` que reserva um único bloco físico estável e alinhado com a largura de ponteiro do processo hospedeiro, pede ao C para inicializar os arrays contíguos e sincroniza os índices/contadores lógicos mesmo quando a tabela lógica foi planejada em 32 bits;
- um `PlatinumHeapRuntime` que possui esse bloco físico e o atualiza após cada criação/destruição de heap dinâmico e alocação/liberação, com verificação C do estado sincronizado;
- inicialização de heaps-raiz por `PlatinumHeapRuntime::initialize_from_templates`: reserva `preSize`, bloco de metadados e cada template em ordem, usando `Main` low e `MainEx` high; cria os heaps-raiz sobre os mesmos bytes reservados e mantém handles/offsets opacos para diagnóstico;
- reserva `preSize` alinhada a quatro bytes no cursor low da arena `Main`, através de `OsArenaManager`, com handle opaco e rollback se a criação posterior do bloco de metadados falhar;
- `PlatinumHeapInitBlock` pode ser inicializado diretamente numa segunda reserva low da mesma arena Main; o bloco C/Rust ocupa bytes reais desse backing compartilhado, enquanto uma visão limitada impede que a reserva seja liberada/reutilizada até o bloco ser descartado;
- acesso ao payload sem expor os metadados privados;
- testes sintéticos para alinhamento, duas direções de alocação, alocação aninhada, coalescência, OOM, dupla liberação, handles incorretos, propriedade do header e destruição segura.

O gerenciador exige acesso exclusivo por `&mut self`. A política de sincronização entre threads/IRQs será definida junto ao scheduler hospedeiro, não escondida dentro do alocador nesta fase.

## Limites deliberados

Esta etapa ainda não fornece:

- ponteiros C ou símbolos ABI como `OS_AllocFromHeap`, `OS_FreeToHeap`, `OS_CreateHeap` ou `NNS_FndAllocFromExpHeapEx`; o backing possui alinhamento físico configurável (64 bytes por padrão), mas isso ainda não define o contrato ABI de cada chamador;
- equivalência integral com o `MemoryBlock` do upstream: o wrapper modela o comprimento de 16 bytes e o byte do heap ID no offset 12, mas ainda não espelha o bitfield C completo nem expõe o header como ponteiro;
- equivalência binária/comportamental com o NNS FndExpHeap original: o modelo `ExpHeapManager` oferece alocação alinhada low/high, tradução da convenção de sinal observada nos chamadores Platinum, liberação arbitrária, coalescência, redução de alocações, IDs de grupo para novas alocações, liberação conjunta por grupo e callbacks hospedeiros ordenados para inspecionar/alterar payloads. Essas são capacidades do modelo Rust, não uma reprodução dos nomes ou do contrato ABI NNS. Ainda não reproduz cabeçalhos/listas internos, política exata de seleção, crescimento/redimensionamento NNS completo, callbacks com assinatura NNS, estatísticas completas ou ABI;
- ABI/semântica completa de `OS_InitAlloc`, `OS_AllocFromMainArenaLo/Hi`, `OS_AllocFromMainExArenaLo/Hi` e funções de retorno; o modelo de cursores atual é uma fundação hospedeira segura, não substituto da implementação OS original;
- handles NNS reais nos arrays de `Heap_InitSystem`: a inicialização por templates já reserva e cria os heaps-raiz no backing compartilhado, mas os slots de ponteiro continuam nulos porque os handles atuais são IDs opacos do backend hospedeiro, não `NNSFndHeapHandle`;
- heap atual por arena/thread, desativação de interrupções, IRQ ou scheduler;
- preenchimento dos arrays de ponteiros com handles NNS reais: o bloco físico já pode residir na arena Main e o runtime sincroniza seus índices/contadores, mas todos os ponteiros permanecem nulos até haver handles NNS reais e ABI confirmada.

A API pública continua usando offsets e handles em vez de ponteiros crus para manter a propriedade verificável. O backing já possui alinhamento físico explícito e endereço estável; a futura ponte C poderá consumi-lo somente dentro de uma fronteira privada, com duração de ponteiros controlada, metadados de propriedade compatíveis com o jogo, contrato exato de cada símbolo e testes de ABI. A existência do backing alinhado não significa que a ABI do NitroSDK/NitroSystem já esteja implementada.

## Próximos passos

1. Completar a superfície de arenas OS, incluindo contratos de `OS_InitAlloc`/`OS_CreateHeap`, cursores e rotinas de retorno.
2. Obter/validar uma especificação verificável do NNS FndExpHeap (listas de MBlocks, política de seleção, metadados, group IDs, callbacks e resize), confrontá-la com `ExpHeapManager` e só então implementar a semântica/ABI exata exigida pelos chamadores de Platinum.
3. Conectar os templates de `Heap_InitSystem` ao novo caminho de heap-raiz em reservas OS, com a sequência Main low/MainEx high e rollback; depois substituir slots nulos por handles/ponteiros válidos somente quando existir backend NNS com ABI confirmada; manter a verificação C como teste de contrato.
4. Completar a representação do `MemoryBlock` e o comportamento de criação/destruição de heaps, incluindo contadores e semântica de falha.
5. Conectar somente os primeiros símbolos usados pelo caminho de boot, mantendo símbolo ausente como erro explícito.
6. Testar chamadas C reais de Platinum em host antes de integrar outras unidades.

## Política de dados

Todos os testes deste crate usam regiões sintéticas em memória. Nenhuma ROM, save, firmware, arquivo extraído ou asset de Pokémon Platinum é necessário ou incluído.

## Perfil canônico de inicialização de Pokémon Platinum

`platinum_heap_profile` registra a lista de `sHeapInitParams` de `src/system.c` da revisão fixada de `pret/pokeplatinum` (`79f40c44924565dc1e88a498db9728f633dabe01`): quatro heaps na arena `Main`, na ordem lógica System (0), Save (1), Debug (2) e Application (3). Os tamanhos são respectivamente `0xD200`, `0x20E00`, `0x10` e `0x10D800`; a capacidade de tabela solicitada por `HEAP_ID_MAX` é 128.

`initialize_original_platinum_runtime` aplica esse perfil ao `OsArenaManager` fornecido e recebe o `preSize` já obtido pela camada hospedeira. `calculate_original_platinum_pre_size` reproduz somente a parte determinística observada em `InitHeapSystem`: soma os 16 bytes do digest MD5, calcula módulo 256 e arredonda para o próximo múltiplo de quatro. A coleta de baixa entropia e a implementação de MD5 permanecem serviços separados, ainda não declarados como compatíveis com a ABI do NitroSDK.

O runtime mantém os IDs lógicos 0–3 e associa handles opacos do host. Isso não preenche os ponteiros NNS das tabelas C e não demonstra compatibilidade ABI de `NNS_FndCreateExpHeap`; esses itens continuam pendentes.


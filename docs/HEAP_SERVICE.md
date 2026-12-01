# Fundação do serviço hospedeiro de memória

## Objetivo

O crate `arkeon-ds-services` inicia a camada de serviços hospedeiros separada do renderer, dos formatos de cartucho e da lógica do jogo. A primeira unidade é `memory`: um gerenciador de arenas, heaps aninhados e alocações com intervalos explícitos.

Esta entrega é uma **fundação de gerenciamento de memória**, não uma implementação completa do NitroSDK/NitroSystem e não deve ser ligada diretamente a unidades C de Platinum como se já substituísse `OS_AllocFromHeap`, `Heap_Alloc` ou `NNS_FndAllocFromExpHeapEx`.

## Contratos observados no código de Platinum

A revisão upstream fixada pelo Arkeon contém os seguintes usos e responsabilidades:

- `src/heap.c` define `Heap_InitSystem`, criação/destruição de heaps, alocação normal/at-end, liberação, contagem de blocos e consulta de espaço livre.
- `Heap_Create` e `Heap_CreateAtEnd` reservam uma região no heap-pai e inicializam um heap expansível filho através de funções NNS Fnd.
- `Heap_Alloc` e `Heap_AllocAtEnd` acrescentam um cabeçalho interno de 16 bytes à solicitação, armazenam o ID do heap no cabeçalho e encaminham a alocação para o heap expansível com alinhamento de 4 bytes.
- `Heap_Free` recupera o ID armazenado no cabeçalho e devolve a região ao heap correspondente. `Heap_FreeExplicit` também confere o heap informado.
- `src/system.c` inicializa vários heaps-raiz a partir das arenas do sistema, e depois inicializa tarefas, FS e outros serviços.
- `src/overlay061/ov61_0222B008.c` mostra um caminho separado que inicializa uma arena com `OS_InitAlloc`, cria um heap com `OS_CreateHeap` e define o heap atual.
- `lib/crypto/src/util.c` usa `OS_AllocFromHeap` e `OS_FreeToHeap` como alocador padrão quando não há callbacks próprios.

Referências da revisão upstream fixada:
- [include/heap.h](https://github.com/pret/pokeplatinum/blob/79f40c44924565dc1e88a498db9728f633dabe01/include/heap.h)
- [src/heap.c](https://github.com/pret/pokeplatinum/blob/79f40c44924565dc1e88a498db9728f633dabe01/src/heap.c)
- [src/system.c](https://github.com/pret/pokeplatinum/blob/79f40c44924565dc1e88a498db9728f633dabe01/src/system.c)
- [src/overlay061/ov61_0222B008.c](https://github.com/pret/pokeplatinum/blob/79f40c44924565dc1e88a498db9728f633dabe01/src/overlay061/ov61_0222B008.c)
- [lib/crypto/src/util.c](https://github.com/pret/pokeplatinum/blob/79f40c44924565dc1e88a498db9728f633dabe01/lib/crypto/src/util.c)

A análise desses chamadores e da implementação própria de Platinum orienta a divisão dos serviços. Ela não fornece, por si só, a implementação nem a ABI de todas as funções NitroSDK/NitroSystem chamadas por esses arquivos.

## O que existe no Arkeon

O crate `arkeon-ds-services` fornece:

- arenas identificadas e com backing storage de capacidade fixa;
- heaps-raiz que reservam regiões nas arenas;
- heaps-filhos que reservam regiões no heap-pai;
- alocação de baixa e alta extremidade;
- alinhamento explícito por potência de dois;
- controle de intervalos livres e coalescência na liberação;
- handles opacos com ID monotônico, heap proprietário, arena, offset e tamanho;
- leitura/escrita por fatias Rust, limpeza e métricas de capacidade/espaço livre;
- bloqueio da destruição de heaps com alocações ou heaps-filhos ativos;
- um wrapper `PlatinumHeapSystem` com header privado de 16 bytes, heap ID de 8 bits em offset 12, alinhamento de 4 bytes, alocação normal/at-end, `free` e `free_explicit` que validam propriedade;
- acesso ao payload sem expor os metadados privados;
- testes sintéticos para alinhamento, duas direções de alocação, alocação aninhada, coalescência, OOM, dupla liberação, handles incorretos, propriedade do header e destruição segura.

O gerenciador exige acesso exclusivo por `&mut self`. A política de sincronização entre threads/IRQs será definida junto ao scheduler hospedeiro, não escondida dentro do alocador nesta fase.

## Limites deliberados

Esta etapa ainda não fornece:

- ponteiros C ou símbolos ABI como `OS_AllocFromHeap`, `OS_FreeToHeap`, `OS_CreateHeap` ou `NNS_FndAllocFromExpHeapEx`;
- armazenamento com alinhamento físico explícito para todas as necessidades da ABI;
- equivalência integral com o `MemoryBlock` do upstream: o wrapper modela o comprimento de 16 bytes e o byte do heap ID no offset 12, mas ainda não espelha o bitfield C completo nem expõe o header como ponteiro;
- equivalência com políticas, coalescência, resizing, allocator callbacks ou estatísticas do NNS ExpHeap;
- arenas Main/MainEx e cursores OS de alocação baixa/alta;
- heap atual por arena/thread, desativação de interrupções, IRQ ou scheduler;
- criação completa da tabela de heaps de Platinum a partir dos parâmetros originais.

A API usa offsets e handles em vez de ponteiros para manter a propriedade verificável e não afirmar alinhamento físico inexistente. A futura ponte C deverá introduzir backing storage explicitamente alinhado, manter o metadado de propriedade compatível com o jogo, validar os contratos de cada símbolo e limitar `unsafe` a uma fronteira privada com testes de ABI.

## Próximos passos

1. Implementar uma região de backing storage com alinhamento físico controlado e duração estável para ponteiros host.
2. Definir os contratos de arenas OS (incluindo Main/MainEx) e seus cursores de alocação.
3. Implementar e testar a superfície NNS ExpHeap necessária: criação, alocação nas duas extremidades, liberação, consulta de espaço livre e destruição.
4. Completar a representação do `MemoryBlock` e a tabela de heaps de `Heap_InitSystem`, incluindo contadores e semântica de falha.
5. Conectar somente os primeiros símbolos usados pelo caminho de boot, mantendo símbolo ausente como erro explícito.
6. Testar chamadas C reais de Platinum em host antes de integrar outras unidades.

## Política de dados

Todos os testes deste crate usam regiões sintéticas em memória. Nenhuma ROM, save, firmware, arquivo extraído ou asset de Pokémon Platinum é necessário ou incluído.

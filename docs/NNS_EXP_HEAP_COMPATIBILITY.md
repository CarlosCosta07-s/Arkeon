# Gate de compatibilidade NNS ExpHeap — Arkeon

> **Estado em 05/12/2026:** camada NNS ExpHeap e allocator parcial implementada e validada na CI; integração com `Heap_InitSystem` e `InitSystem` do jogo ainda pendente.

## Revisão e CI

- Branch de trabalho: `main`.
- Commit auditado para a camada NNS ExpHeap/allocator: `35b37b07d4019c573aa9881b806c6ddec659f7d26d2a23c489eebaf5f16fb1ba`.
- GitHub Actions: [run 47555652200](https://github.com/CarlosCosta07-s/Arkeon/actions/runs/47555652200).
- Windows x64: formatação, testes, SaveTable, ABI C/Rust, Clippy e ícone aprovados.
- Linux x64: formatação, testes, SaveTable, ABI C/Rust, Clippy e ícone aprovados.
- Android arm64: compilação cruzada do runtime e da camada de compatibilidade C/Rust aprovada.

Esses resultados validam os alvos executados pela CI nessa revisão. Não comprovam o boot completo do jogo nem a execução da rotina original `Heap_InitSystem`.

## Contrato observado em Platinum

Fonte fixada: [pret/pokeplatinum — src/heap.c](https://github.com/pret/pokeplatinum/blob/79f40c44924565dc1e88a498db9728f633dabe01/src/heap.c), função `Heap_InitSystem`.

A rotina original:

1. Recebe quatro templates de heaps raiz e a quantidade total de heaps lógicos.
2. Calcula `usableHeaps = nTemplates + 24`; eleva `totalNumHeaps` se necessário.
3. Reserva `preSize` alinhado a quatro bytes na Main Arena.
4. Reserva um bloco contíguo para cinco tabelas: handles, handles dos pais, ponteiros dos backings de subheaps, contadores de blocos e índices lógicos.
5. Para cada template, reserva seu backing na arena indicada e chama `NNS_FndCreateExpHeap`.
6. Inicializa os slots livres com o handle inválido e o índice sentinela; zera os contadores de alocação.

O `preSize` real vem de `OS_GetLowEntropyData` e `MATH_CalcMD5` em `src/system.c`; a fixture atual usa 256 bytes como limite superior para exercitar o orçamento, não como valor real de cada execução.

## Contrato público do NitroSystem fixado

O wrap usado pela revisão de Platinum fixa NitroSystem em `21c8fd078fdda34f3c2622ef0751d00adaacf890`:

- [NitroSystem.wrap no pret/pokeplatinum](https://github.com/pret/pokeplatinum/blob/79f40c44924565dc1e88a498db9728f633dabe01/subprojects/NitroSystem.wrap)
- [expheap.h](https://github.com/ntrtwl/NitroSystem/blob/21c8fd078fdda34f3c2622ef0751d00adaacf890/include/nnsys/fnd/expheap.h)
- [heapcommon.h](https://github.com/ntrtwl/NitroSystem/blob/21c8fd078fdda34f3c2622ef0751d00adaacf890/include/nnsys/fnd/heapcommon.h)
- [expheap.c](https://github.com/ntrtwl/NitroSystem/blob/21c8fd078fdda34f3c2622ef0751d00adaacf890/libraries/fnd/src/expheap.c)

A API pública inclui criação/destruição, alocação com alinhamento assinado (frente ou trás), liberação, redimensionamento de bloco, consulta de espaço livre e inspeção de metadados de bloco. O handle é um ponteiro para o início da região de heap; portanto não pode ser substituído por um ID numérico arbitrário. O cabeçalho comum e o cabeçalho de ExpHeap ocupam memória dentro da própria região, e os blocos alocados têm cabeçalhos próprios.

## Estado real no Arkeon

- `platinum_heap_init.rs` calcula a disposição das cinco tabelas de `Heap_InitSystem`.
- `platinum_heap_init_block.rs` inicializa e verifica a representação física das tabelas.
- `platinum_heap_profile.rs` contém os quatro templates originais de Platinum.
- `platinum_heap_runtime.rs` continua sendo o modelo Rust de heaps lógicos; não é usado como substituto de handle NNS.
- `nns_exp_heap.rs` contém uma implementação própria da superfície NNS exercitada por esta etapa, com handles C apontando para o próprio backing, cabeçalhos `repr(C)`, listas de blocos livres/usados, alocação frente/trás, resize, free/coalescência, grupos, modos, consultas e verificações.
- A mesma camada implementa o adapter público `NNSFndAllocator` do sabor ExpHeap: `NNS_FndInitAllocatorForExpHeap`, `NNS_FndAllocFromAllocator` e `NNS_FndFreeToAllocator`.
- `arkeon_nns_exp_heap_abi_probe.c` compara 31 valores de tamanho, alinhamento e offsets das estruturas C/Rust, incluindo `NNSFndAllocator`.
- A fixture em `os_arena_abi_probe.c` reserva preSize e metadados, cria os heaps System, Save e Application com handles NNS, e confirma que o backing Debug de 16 bytes não produz handle. Ela exercita ambos os sentidos de alocação, consulta de bloco, resize, grupo, free/coalescência, heap filho, adapter allocator, invalidação de handle após teardown e, em seguida, cria/executa os quatro SysTaskManagers.

A matriz da revisão acima passou em Windows x64, Linux x64 e Android arm64. O alinhamento de blocos é elevado ao mínimo nativo do host quando necessário; portanto a CI valida a ABI hospedeira, não identidade byte-a-byte de todo o comportamento ARM32.

**Limites de integração que permanecem:** a fixture ainda prepara manualmente as cinco tabelas e os root backings; não executa `Heap_InitSystem` do código upstream nem os callsites originais de `InitSystem`. O loader ainda não fornece o valor real de `SDK_MAIN_ARENA_LO`; `0x02100000` é somente uma base sintética da fixture. O módulo NNS implementa a superfície usada nesta etapa, não toda a biblioteca NitroSystem; ainda faltam sabores de allocator Frame/Unit/SDK e outras APIs NNS não chamadas por esses testes.

## Próxima implementação exigida

1. Expor uma API de heap de Platinum que conecte as tabelas lógicas/contadores/backings aos handles NNS reais e execute as mesmas operações de `Heap_InitSystem`.
2. Substituir a reserva manual da fixture por uma chamada C/Rust à API de inicialização do heap de Platinum, mantendo os quatro root templates e as regras de sentinela.
3. Adicionar os wrappers usados pelo jogo (`Heap_Alloc`, `Heap_Free`, `Heap_Create`, `Heap_Destroy`, `Heap_Realloc`, `HeapExp_FndInitAllocator`) com metadados de alocação e contadores consistentes.
4. Integrar essa camada à sequência original de `InitSystem` somente depois que a Main Arena vier do mapa/linker real.
5. Continuar separando as funções NNS/Platinum validadas das que ainda não têm teste de comportamento.

O caminho de inicialização deve falhar explicitamente quando um heap obrigatório não puder ser criado. A fixture não deve converter falhas em handles fictícios nem tratar o heap Debug de 16 bytes como heap funcional.

## Referência de comportamento

O Eidos continua sendo a referência de comportamento e de critérios de validação. Sua documentação de boot descreve a execução do código real do jogo, com serviços hospedeiros para as dependências de plataforma; seu status separa claramente o que está executando do que ainda depende de integração. O Arkeon deve aplicar esse rigor ao código e às estruturas de Platinum, com implementação própria:

- [Eidos — boot](https://github.com/Project-Holon/eidos/blob/ecd7e11debd815eecf207845022f1656efe172ec/docs/boot.md)
- [Eidos — status](https://github.com/Project-Holon/eidos/blob/ecd7e11debd815eecf207845022f1656efe172ec/docs/status.md)

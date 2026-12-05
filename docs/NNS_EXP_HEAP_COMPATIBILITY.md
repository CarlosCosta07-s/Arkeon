# Gate de compatibilidade NNS ExpHeap — Arkeon

> **Estado em 05/12/2026:** auditoria concluída; implementação NNS ExpHeap ainda pendente. Este documento não declara `Heap_InitSystem` integrado.

## Revisão e CI

- Branch de trabalho: `main`.
- Commit auditado: `c253380deb6fe4d0b22402dc13639a52880d70048414a4c05ffe0bd653a6999d` (`Corrige lint de alinhamento ARM9`).
- GitHub Actions: [run 47551432005](https://github.com/CarlosCosta07-s/Arkeon/actions/runs/47551432005).
- Windows x64: testes, ABI C/Rust e Clippy aprovados.
- Linux x64: testes, ABI C/Rust e Clippy aprovados.
- Android arm64: compilação cruzada do runtime e da camada de compatibilidade C/Rust aprovada.

Esses resultados validam os alvos executados pela CI. Não comprovam o boot completo do jogo nem a execução de `Heap_InitSystem`.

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

- `platinum_heap_init.rs` calcula o layout das cinco tabelas.
- `platinum_heap_init_block.rs` inicializa a representação de metadados.
- `platinum_heap_profile.rs` registra os quatro templates Platinum.
- `platinum_heap_runtime.rs` coordena o modelo Rust de heaps lógicos.
- `exp_heap.rs` oferece um modelo hospedeiro de alocação expansível, mas declara expressamente que não é equivalente ao NNS FndExpHeap.
- A fixture em `os_arena_abi_probe.c` reserva os quatro backings e inicializa os quatro SysTaskManagers, mas não cria handles NNS ExpHeap.

Consequentemente, os handles continuam não inicializados na fronteira real C/Rust. A fixture não chama a implementação completa de `Heap_InitSystem`.

## Próxima implementação exigida

Implementar uma camada própria de compatibilidade NNS ExpHeap, sem transplantar código do Eidos ou ampliar a exceção de reutilização de SDK já documentada pelo Arkeon. Ela deve operar sobre o backing fornecido pela Main Arena, e não sobre uma segunda alocação de memória invisível ao jogo.

Critérios mínimos antes de conectar `Heap_InitSystem`:

1. Handle C estável baseado no endereço inicial do backing e cabeçalhos compatíveis com os acessos públicos usados pelo jogo.
2. Alocação pela frente e por trás, com alinhamento positivo/negativo, fragmentação e coalescência.
3. Liberação, consulta de tamanho, consulta de espaço livre e redimensionamento nos casos usados por Platinum.
4. Rejeição segura de handle inválido, ponteiro estrangeiro, double-free, overflow e região insuficiente.
5. Testes de layout C/Rust e comportamento em Windows x64, Linux x64 e Android arm64.
6. Teste de integração que execute a sequência real de criação dos quatro heaps raiz antes dos quatro SysTaskManagers.

A camada não deve afirmar compatibilidade integral com todas as funções do NitroSystem até que a superfície usada por Platinum tenha sido auditada e testada. O caminho de inicialização deve continuar falhando de forma explícita se algum heap não puder ser criado.

## Referência de comportamento

O Eidos continua sendo a referência de comportamento e de critérios de validação. Sua documentação de boot descreve a execução do código real do jogo, com serviços hospedeiros para as dependências de plataforma; seu status separa claramente o que está executando do que ainda depende de integração. O Arkeon deve aplicar esse rigor ao código e às estruturas de Platinum, com implementação própria:

- [Eidos — boot](https://github.com/Project-Holon/eidos/blob/ecd7e11debd815eecf207845022f1656efe172ec/docs/boot.md)
- [Eidos — status](https://github.com/Project-Holon/eidos/blob/ecd7e11debd815eecf207845022f1656efe172ec/docs/status.md)

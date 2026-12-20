# Gate de compatibilidade NNS ExpHeap — Arkeon

> **Estado em 05/12/2026:** camada NNS ExpHeap, allocator ExpHeap e API C/Rust do heap system Platinum implementados. O perfil SDK_4M/SDK_TS de Main Arena agora reconstrói `SDK_MAIN_ARENA_LO` e a capacidade a partir dos metadados ARM9/overlays; a integração do preparador à sessão que executará o jogo, a CI desta nova etapa e a chamada da sequência original `InitSystem` ainda estão pendentes.

## Revisão e CI

- Branch de trabalho: `main`.
- Commit da fixture C/Rust de `Heap_InitSystem`: `a1a4f401acc8c40b114c8b3524229404cb69b48394231dda011f29a860daf974`.
- GitHub Actions: [run 47557084097](https://github.com/CarlosCosta07-s/Arkeon/actions/runs/47557084097).
- Windows x64: formatação, testes, SaveTable, ABI C/Rust, Clippy e ícone aprovados.
- Linux x64: formatação, testes, SaveTable, ABI C/Rust, Clippy e ícone aprovados.
- Android arm64: compilação cruzada do runtime e dos componentes de compatibilidade C/Rust aprovada.

Esses resultados validam a implementação Rust e as fixtures nos alvos executados. Não comprovam o boot completo do jogo nem que o `InitSystem` original tenha chamado esta API.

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
- `platinum_heap_init_block.rs` inicializa e verifica o wire layout das tabelas.
- `platinum_heap_profile.rs` contém os quatro templates originais de Platinum e a função pura para calcular preSize a partir do digest MD5.
- `platinum_heap_runtime.rs` permanece como modelo Rust de heaps lógicos; não é usado como substituto de handle NNS.
- `nns_exp_heap.rs` fornece a implementação hospedeira original do Arkeon para a superfície NNS exercitada: handles C no próprio backing, cabeçalhos `repr(C)`, listas livres/usadas, alocação frente/trás, resize, free/coalescência, grupos, modos, consultas e verificações.
- O mesmo módulo implementa o adapter público `NNSFndAllocator` do sabor ExpHeap: `NNS_FndInitAllocatorForExpHeap`, `NNS_FndAllocFromAllocator` e `NNS_FndFreeToAllocator`.
- `arkeon_nns_exp_heap_abi_probe.c` compara 31 valores de tamanho, alinhamento e offsets das estruturas C/Rust, incluindo `NNSFndAllocator`.
- **Novo:** `platinum_heap_ffi.rs` expõe uma implementação Rust C ABI de `Heap_InitSystem` e dos wrappers usados por Platinum. A inicialização calcula e reserva as cinco tabelas na Main Arena, prepara os handles dos quatro templates, índices lógicos, slots sentinela e contadores. Também implementa criação/destruição de subheaps, `Heap_Alloc`, `Heap_AllocAtEnd`, `Heap_Free`, `Heap_FreeExplicit`, `Heap_Realloc`, consulta de espaço livre e `HeapExp_FndInitAllocator`.
- A função exportada `Heap_InitSystem` é uma **implementação de compatibilidade do Arkeon**, não o corpo compilado de `pret/pokeplatinum/src/heap.c`. Ela tem a assinatura C esperada e deve substituir esse símbolo quando o código do jogo for integrado ao link do host; não se deve ligar as duas definições simultaneamente.
- **Fixture direta nova:** `probe_platinum_heap_system_api` em `os_arena_abi_probe.c` chama a API `Heap_InitSystem` pelo C ABI. Testa os três heaps raiz que comportam cabeçalhos NNS (System, Save e Application), o Debug de 16 bytes com handle nulo, alocação/liberação/resize, subheaps de frente e de trás, allocator, contagem de erros esperados e invalidação após teardown. O teste antigo de baixo nível continua cobrindo o layout NNS e os quatro SysTaskManagers.
- O run [47557084097](https://github.com/CarlosCosta07-s/Arkeon/actions/runs/47557084097) passou no Windows x64 e Linux x64 (formatação, testes, SaveTable, ABI C/Rust, Clippy e ícone) e Android arm64 (compilação cruzada e ABI C/Rust).

A implementação eleva o alinhamento físico ao mínimo exigido pelo ABI nativo do host quando necessário. Portanto, esses testes validam o layout e os acessos C/Rust do host, não a identidade byte-a-byte com cada detalhe do heap ARM32 original.

**Limites de integração que permanecem:**

1. A fixture chama a nova API diretamente, mas o `InitSystem` de `src/system.c` ainda não chama essa função; o restante da sequência OS/FX/GX/IRQ/FS também não está ligado à execução do jogo.
2. A fixture C/Rust ainda usa `0x02100000` como base sintética; esse valor continua proibido no caminho de produção. O diagnóstico `--prepare-main-arena` já chama `prepare_platinum_main_arena`, valida o orçamento e configura/verifica o backing. A sessão de jogo ainda precisa manter esse backing e chamar o preparador antes de `OS_Init`.
3. A API reserva as tabelas e backings a partir do OS arena, mas ainda falta validar o caminho de boot com os objetos reais do sistema Platinum e a integração dos handles com todo o código de heap de upstream.
4. A implementação NNS cobre a superfície verificada nesta etapa; não equivale a toda a biblioteca NitroSystem e ainda faltam sabores Frame/Unit/SDK e APIs não usadas pelos testes.

## Próxima implementação exigida

1. Integrar `prepare_platinum_main_arena` ao launcher/sessão nativa que manterá o backing vivo durante o jogo, preservando a separação entre endereços DS e ponteiros host.
2. Integrar a substituição de `Heap_InitSystem` no link C/Rust do código Platinum, garantindo que só exista uma definição do símbolo e que a ABI dos templates seja comparada com o header upstream.
3. Conectar as chamadas originais de `InitSystem` em sua ordem comprovada, adicionando serviços de OS/FX/GX/IRQ/FS antes de declarar a inicialização real concluída.
4. Testar o ciclo de vida do heap sob as chamadas de jogo reais, incluindo criação/destruição de heaps filhos, contadores, alocações explícitas, falhas e reinício.

A inicialização deve falhar explicitamente quando uma reserva ou heap obrigatório não puder ser criado. O heap Debug de 16 bytes deve continuar sem handle funcional, conforme sua capacidade real.

## Referência de comportamento

O Eidos continua sendo a referência de comportamento e de critérios de validação. Sua documentação de boot descreve a execução do código real do jogo, com serviços hospedeiros para as dependências de plataforma; seu status separa claramente o que está executando do que ainda depende de integração. O Arkeon deve aplicar esse rigor ao código e às estruturas de Platinum, com implementação própria:

- [Eidos — boot](https://github.com/Project-Holon/eidos/blob/ecd7e11debd815eecf207845022f1656efe172ec/docs/boot.md)
- [Eidos — status](https://github.com/Project-Holon/eidos/blob/ecd7e11debd815eecf207845022f1656efe172ec/docs/status.md)

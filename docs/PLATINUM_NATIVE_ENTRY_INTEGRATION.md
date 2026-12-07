# Integração das unidades originais de entrada Platinum

**Estado:** as fontes originais de entrada agora são obrigatórias no checkout esparso e no preflight do crate. Elas ainda não são compiladas, ligadas ou executadas.

## Referências fixadas

- Pokémon Platinum: `pret/pokeplatinum` em `79f40c44924565dc1e88a498db9728f633dabe01`.
- Eidos como referência arquitetural: `Project-Holon/eidos` HEAD `e997721357ff9ec634cbc370f48262f01c686c40`, consultado em 07/12/2026.
- Política de referência/reimplementação: `docs/EIDOS_REFERENCE_POLICY.md`.
- Proveniência do código autorizado: `docs/UPSTREAM_ATTRIBUTION.md`.

Fontes de Platinum:

- `src/main.c` — `NitroMain`, fila inicial de aplicações, laço principal e espera de VBlank.
- `src/system.c` — `InitSystem`, `InitVRAM`, inicialização de task managers, IRQ/VBlank, NitroFS e estado global.
- `include/main.h` e `include/system.h` — contratos de entrada e estrutura `System`.

## Ordem real observada nas fontes

`NitroMain` inicia por `InitSystem()`, `InitVRAM()` e `InitKeypadAndTouchpad()`. Em seguida prepara estado de sistema e fontes, chama `SaveData_Init()`, inicia áudio e timer, escolhe a aplicação inicial conforme o estado do save/reset, inicializa RNG e estado global e entra no laço original. Esse laço processa entrada, aplicação e tarefas; espera VBlank por `OS_WaitIrq`; e depois atualiza callbacks, áudio e tarefas post-VBlank.

`InitSystem` começa com `OS_Init()`, depois FX/GX, tick e heaps, cria os quatro task managers originais (main, VBlank, post-VBlank e print), configura display/IRQ, ativa VBlank, executa `FS_Init(1)` e carrega a tabela de filesystem. A ordem não deve ser substituída por um segundo loop de jogo do host.

## Mudanças desta etapa

`scripts/sync_pokeplatinum.sh` agora solicita `src/main.c` e `src/system.c` e exige os dois arquivos, além de `include/main.h` e `include/system.h`. `crates/pokeplatinum/build.rs` passa a monitorar os quatro caminhos como entradas obrigatórias do upstream.

A inclusão é deliberadamente de inventário/preflight. Não significa que estas unidades compilaram. A compilação só deve começar depois de fechar a ABI host das dependências e a tradução dos endereços DS.

## Bloqueios para compilação e execução

1. Acessos de C a endereços DS precisam chegar ao backing correto do processo host. A resolução de ponteiros de RAM comum já começou em `GuestMemoryMap`/`GuestMemorySession`; os serviços MMIO/VRAM/Palette/OAM/entrada/PXI permanecem separados e não podem ser expostos como RAM.
2. O tradutor de endereços precisa ser implementação própria e auditável do Arkeon. Deve reescrever somente casts de ponteiro e expressões cuja semântica de endereço DS esteja comprovada. Literais usados em máscaras, comparações, argumentos inteiros, assembly, ponteiros de função e inicializadores estáticos exigem tratamento distinto ou relatório de resíduos.
3. `OS_Init` ainda precisa de inventário completo de dependências e implementação de cada serviço necessário, sem retorno fictício.
4. As funções de sistema dependem de uma sessão guest persistente, DTCM/Main Arena derivados do linker/imagem, registradores compartilhados com o renderer, scheduler e entrega de IRQ/VBlank.
5. `NitroMain` também depende de DWC, RTC, áudio, SaveData, entrada, ApplicationManager e overlays. Compilar o arquivo isoladamente não comprova boot.

## Próxima sequência

- Fechar e testar a tradução de ponteiros C sobre a sessão exclusiva.
- Fazer inventário de cada símbolo externo requerido por `system.c`; compilar essa unidade sem stubs falsos.
- Completar `OS_Init` e integrar a ordem real de `InitSystem`.
- Inventariar e integrar a cadeia de `main.c`, incluindo SaveData e o primeiro overlay.
- Executar `NitroMain` em sessão persistente, com VBlank real da simulação e apresentação de quadros derivados do estado original.

ROM, firmware, saves e dados extraídos permanecem fora de Git, CI, artefatos e releases.

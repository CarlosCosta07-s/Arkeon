# Gerenciadores SysTask originais de Pokémon Platinum

## Fonte de autoridade e revisão

A semântica deste módulo foi auditada diretamente contra a revisão fixada de `pret/pokeplatinum`:

- `src/sys_task_manager.c`
- `include/sys_task_manager.h`
- `src/sys_task.c`
- `include/sys_task.h`
- `src/system.c`
- `src/main.c`

Revisão: `79f40c44924565dc1e88a498db9728f633dabe01`.

O Eidos permanece a referência de comportamento para o host, o run token e o ciclo idle; sua lista de task callbacks de Pokémon Black não é tratada como substituta do `SysTaskManager` específico de Platinum.

## Os quatro gerenciadores

`InitSystem` cria quatro instâncias com armazenamento vindo da arena principal:

| Gerenciador | Capacidade | Callsite original |
|---|---:|---|
| `mainTaskMgr` | 160 | loop principal de `NitroMain` |
| `vBlankTaskMgr` | 32 | handler `VBlankIntr` |
| `postVBlankTaskMgr` | 32 | depois de `OS_WaitIrq` em `NitroMain` |
| `printTaskMgr` | 4 | duas posições do loop de `NitroMain` |

As capacidades estão expostas no modelo Rust como `PLATINUM_*_TASK_CAPACITY`.

## Regras observadas no código original

- A lista é duplamente encadeada e fica ordenada por prioridade numérica crescente; tarefas com a mesma prioridade preservam a ordem de inserção.
- A alocação de nós usa um pool de capacidade fixa. A remoção devolve o slot ao topo da pilha de slots livres.
- Durante a execução, o runner captura `nextTask` antes de chamar o callback. Isso permite que o callback exclua a si mesmo, exclua a próxima tarefa ou insira outra tarefa sem invalidar a travessia.
- Uma tarefa inserida durante um callback não executa nessa mesma passagem. Dependendo de sua posição, ela pode ser visitada como `INACTIVE` e reativada, ou permanecer `ACTIVE` para a próxima passagem.
- O teste de prioridade que define o estado inicial é feito contra a prioridade da tarefa corrente enquanto seu callback permanece registrado.
- `SysTask_SetCallback` troca o callback sem recriar o nó; `SysTask_Delete` remove a tarefa e libera seu slot.

## Ordem de execução de Platinum

`src/system.c` define dois handlers relevantes:

- `VBlankIntr` marca a flag VBlank, espera a conclusão do DMA de GX, executa `vBlankTaskMgr` e incrementa `gSystem.frameCounter`.
- `DummyVBlankIntr` marca a flag e espera DMA, mas **não** executa `vBlankTaskMgr`. O port não deve executar VBlank tasks simplesmente porque um evento VBlank aconteceu; precisa respeitar o handler que estiver registrado.

Em `src/main.c`, dentro do loop de `NitroMain`:

1. Quando `CommSys_Update()` permite a atualização, o jogo executa `RunApplication`, `mainTaskMgr` e `printTaskMgr`.
2. O mesmo trecho pode aguardar VBlank condicionalmente quando `frameCounter` ainda é zero.
3. Depois das atualizações de RTC/tempo e de `sub_020241CC`, o jogo executa `printTaskMgr` novamente.
4. `NitroMain` aguarda VBlank, atualiza os contadores e as rotinas de brilho/fade, chama o callback VBlank, executa `SoundSystem_Tick` e finalmente `postVBlankTaskMgr`.

Portanto, a plataforma não deve consolidar os quatro gerenciadores em uma passagem genérica no frame pump. Os callsites originais determinam o contexto e a frequência.

## Modelo Rust do Arkeon

`arkeon_ds_services::sys_task` implementa:

- capacidade fixa e erro explícito ao esgotar slots;
- IDs monotônicos para que um slot reutilizado não revalide um ID antigo;
- prioridade crescente com desempate estável;
- estados `Active`/`Inactive`;
- inserção, exclusão e troca de callback durante a passagem;
- relatórios de execução e snapshots de diagnóstico;
- construção de `PlatinumTaskManagers` com as quatro capacidades originais.

Os callbacks Rust recebem o gerenciador mutável para modelar as mutações permitidas pela lista original.

## Limites atuais

Este é um modelo de comportamento Rust, não a ABI C concluída:

- não declara `#[repr(C)]` para os structs Nitro;
- não implementa o bloco de memória contíguo medido por `SysTaskManager_GetRequiredSize`;
- não expõe ainda `SysTaskManager_Init`, `SysTaskManager_AddTask`, `SysTaskManager_ExecuteTasks`, `SysTask_Delete` ou os wrappers `SysTask_*` para C;
- não está ainda instalado nos callsites originais de `NitroMain` e `VBlankIntr`.

O layout precisa ser fechado junto da estratégia de ponteiros/endereços de convidado em hosts 32 e 64 bits. Só depois disso os símbolos C serão ligados ao modelo Rust.

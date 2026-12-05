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

## Implementação Rust e ABI C do Arkeon

O módulo `arkeon_ds_services::sys_task` mantém um modelo Rust seguro para diagnóstico e testes. A fronteira C independente está em `sys_task_ffi`:

- `SysTaskWire` e `SysTaskManagerWire` usam `#[repr(C)]` e ponteiros nativos do alvo atual;
- `SysTaskManager_GetRequiredSize`, `Init`, `InternalInit`, `AddTask` e `ExecuteTasks` estão implementadas em Rust;
- `SysTask_Delete`, `SysTask_Done`, `SysTask_SetCallback`, `SysTask_GetParam` e `SysTask_GetPriority` estão exportadas;
- os wrappers globais `SysTask_Start`, `SysTask_ExecuteOnVBlank`, `SysTask_ExecuteAfterVBlank` e `SysTask_CreateOnPrintQueue` usam os quatro managers vinculados;
- `Arkeon_BindSysTaskManagers` só aceita um conjunto ativo; `Arkeon_UnbindSysTaskManagers` encerra o binding.

O probe original em `crates/ffi-probe` compara `sizeof`, `_Alignof` e offsets C/Rust, além de chamar os símbolos Rust a partir de C. Ele cobre ordenação, callback que adiciona outra tarefa, exclusão da próxima tarefa, substituição de callback e reutilização de slots.

## Alocação na arena Main

`PlatinumTaskManagerArena` aloca e inicializa os quatro blocos pela `OsArenaManager`, na ordem Main → VBlank → PostVBlank → Print e com as capacidades originais 160/32/32/4. O cálculo do tamanho é o mesmo símbolo C usado por Platinum. A vista de memória de cada reserva é mantida viva pelo proprietário, para que o endereço dos nós e do gerenciador continue estável.

A camada usa `align_of::<SysTaskManagerWire>()` no host, que pode ser maior que os quatro bytes usados pelo código DS original. Isso é necessário para ponteiros nativos LP64 e não muda os offsets medidos pelo compilador do alvo.

`bind_global_wrappers` cria um `PlatinumTaskManagerBinding` que empresta o proprietário e desvincula os wrappers ao ser descartado. Para liberar as reservas, o chamador precisa parar o fluxo do jogo, deixar callbacks inativos, descartar o guard e chamar o método `release` em contexto `unsafe`. A API não tenta parar NitroMain automaticamente.

## Limites atuais

A ABI validada é host-native. Ela não define um formato fixo de ponteiros ARM32 e não transforma ponteiros de host em endereços guest DS. Os probes CI validam as toolchains desktop e cross-compile Android arm64.

O proprietário e os wrappers já existem, mas ainda não foram conectados ao `gSystem.mainTaskMgr`, `gSystem.vBlankTaskMgr`, `gSystem.postVBlankTaskMgr` e `gSystem.printTaskMgr` no fluxo original compilado. Também não foram ligados aos callsites originais de `NitroMain`, `VBlankIntr` e `DummyVBlankIntr`. Essa integração exige fechar a ABI/semântica de `OS_AllocFromMainArenaLo`, `OS_Init` e do dispatcher/interrupt context.

O modelo Eidos serve para validar o host, o token e o ciclo idle; os contratos de tarefas, capacidades, estados e callsites continuam vindo de Platinum. Nenhum primeiro boot visual é declarado.

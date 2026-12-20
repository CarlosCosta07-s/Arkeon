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

Antes desta integração, a revisão atual consultada do Eidos foi `ecd7e11debd815eecf207845022f1656efe172ec` (`main`, 05/12/2026), incluindo `docs/boot.md` e `docs/runtime.md`. O contrato observado mantém o loop do próprio jogo como fluxo de gameplay: no boot real, o host só avança hardware/eventos quando as threads do jogo estão aguardando; os callbacks de tarefa continuam sendo executados pelos callsites do jogo. A adaptação do Arkeon usa os quatro gerenciadores e os pontos de execução específicos de Platinum, não a lista de tarefas de Black.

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

## Ponte C para `System/gSystem`

A ABI agora expõe `Arkeon_BindPlatinumSystemTaskManagers(System *)`. Ela lê os quatro ponteiros já escritos pelo código C de Platinum nos campos `mainTaskMgr`, `vBlankTaskMgr`, `postVBlankTaskMgr` e `printTaskMgr`, usando o prefixo real de `System` em `include/system.h` da revisão fixada. Antes de publicar o binding, confere alinhamento, capacidades 160/32/32/4, arrays internos e identidade distinta dos quatro managers. Assim, os wrappers Rust `SysTask_Start`, `SysTask_ExecuteOnVBlank`, `SysTask_ExecuteAfterVBlank` e `SysTask_CreateOnPrintQueue` passam a usar exatamente os endereços de `gSystem`.

O caminho de desligamento `Arkeon_UnbindSysTaskManagers` também zera os quatro campos no objeto `System` registrado, evitando deixar ponteiros pendentes quando a sessão é encerrada. O chamador só pode desligar depois de parar NitroMain, callbacks e interrupções.

A fixture C em `crates/ffi-probe` reproduz o prefixo de `System` e fixa seus offsets com `_Static_assert`; ela verifica rejeição de capacidade incorreta sem binding parcial, ligação dos quatro wrappers aos managers certos, execução dos callbacks e limpeza dos campos no unbind. A fixture é sintética e não inclui conteúdo do jogo.

## Instalação host-owned em `System`

Além do binding posterior à alocação original, a camada oferece
`Arkeon_InstallPlatinumSystemTaskManagers`. Ela recebe quatro managers
host-native já inicializados, valida as capacidades 160/32/32/4 e instala os
ponteiros no prefixo C real de `System` antes de publicar os wrappers globais.
Só aceita campos inicialmente vazios; em caso de falha, não deixa binding ou
campos parcialmente preenchidos.

`PlatinumTaskManagerArena::bind_to_system` expõe essa operação com um guard
RAII que mantém o proprietário emprestado enquanto os wrappers estão ativos.
Ao descartar o guard, `Arkeon_UnbindSysTaskManagers` limpa os quatro campos
de `System`. Isso dá ao bootstrap host uma forma explícita de criar a sessão
com ownership rastreável. O caminho do `InitSystem` original continua usando
`Arkeon_BindPlatinumSystemTaskManagers` depois de preencher os campos por suas
chamadas Nitro originais.

O teste C/Rust cobre os dois caminhos do bootstrap host: ligação de um
`System` já preenchido e instalação host-owned em um `System` vazio,
incluindo rejeição de segunda instalação e limpeza no unbind.

## Binding dentro do InitSystem original

O build host gera `system_without_global.c` a partir da revisão fixada de
`pret/pokeplatinum` e insere uma única chamada a
`Arkeon_Pokeplatinum_RequireSysTaskManagerBinding` imediatamente após a
inicialização dos quatro managers, ainda dentro de `InitSystem` e antes de
`OS_SetIrqFunction`/habilitação da IRQ VBlank. O módulo do jogo não depende
diretamente de `arkeon-ds-services`: o engine registra, antes de chamar
`InitSystem`, o callback C ABI
`Arkeon_BindPlatinumSystemTaskManagers` através de
`set_system_task_manager_bind_callback`. O helper C invoca o dispatcher
Rust, que encaminha ao callback registrado e valida capacidades 160/32/32/4,
alinhamento, arrays internos e identidade distinta. Uma falha ou callback
ausente faz o processo parar por `abort()`; o jogo não continua com wrappers
globais sem binding.

O teste `original_init_system_hook_uses_engine_supplied_task_manager_binder`
executa o helper C com um callback sintético e verifica o endereço real de
`gSystem`. A validação real dos quatro managers continua coberta por
`arkeon-ds-services` e pelo teste de arena Main que inicializa os managers
160/32/32/4 e confirma o unbind que zera os campos de `System`.

Os callsites originais permanecem intactos: `VBlankIntr` executa o manager
VBlank, `DummyVBlankIntr` apenas sinaliza a interrupção e espera DMA, e
`NitroMain` conserva as passagens main/print/post-VBlank. O hook disponibiliza
os wrappers antes da primeira IRQ; não cria um dispatcher paralelo.

## Limites atuais

A ABI validada é host-native. Ela não define um formato fixo de ponteiros ARM32 e não transforma ponteiros de host em endereços guest DS. Os probes CI validam as toolchains desktop e cross-compile Android arm64.

A ponte já é chamada pelo `InitSystem` original na cópia host gerada pelo build, depois das quatro alocações e antes da habilitação da IRQ VBlank. Isso integra os wrappers C `SysTask_*` aos managers criados pelo próprio jogo. Entretanto, `NitroMain` continua arquivado e não está ligado ao runtime ativo; portanto, os callsites de execução main/print/post-VBlank ainda não foram exercitados em uma sessão real. A próxima etapa é fechar a dependência de serviços de `NitroMain`, ligar sua entrada e validar a sequência com eventos IRQ/VBlank reais. O handler `DummyVBlankIntr` permanece sem executar tarefas VBlank, conforme o upstream.

O modelo Eidos serve para validar o host, o token e o ciclo idle; os contratos de tarefas, capacidades, estados e callsites continuam vindo de Platinum. Nenhum primeiro boot visual é declarado.

# Auditoria do bootstrap nativo de Pokémon Platinum

> **Estado:** auditoria técnica da etapa 1. Este documento não declara o boot implementado nem o jogo executável.

## Revisões examinadas

- Arkeon: branch \`main\`, HEAD \`ba5e81301d25a0cd5286178b1033adf080de7b1aa818a6d8e5ee0a985754f894\` (05/12/2026).
- Eidos: branch \`main\`, HEAD \`ecd7e11debd815eecf207845022f1656efe172ec\`, consultado em 05/12/2026.
- Código de Pokémon Platinum: \`pret/pokeplatinum\`, revisão fixada pelo Arkeon \`79f40c44924565dc1e88a498db9728f633dabe01\`.

O Eidos foi consultado como referência de comportamento e arquitetura de alto nível. Nenhum código, asset, ferramenta, fixture ou estrutura interna do Eidos foi usado como implementação. O código do jogo continua vindo exclusivamente da fonte Platinum autorizada e fixada, com os créditos de pret preservados.

## 1. O que o Eidos realmente faz no boot

A documentação atual do Eidos descreve a execução do \`NitroMain\` real do jogo, compilado para o host, e não uma tela de demonstração que imita o início do jogo. A solução separa três responsabilidades:

1. Código do jogo compilado para o host.
2. Espaço de endereçamento DS representado por memória hospedeira.
3. Serviços de host para o que depende de CPU, interrupções, ARM7, DMA e cartucho.

O ponto mais importante para o Arkeon é o comportamento do loop: durante o jogo, \`NitroMain\` aguarda \`OS_WaitIrq\`. Quando as threads do jogo estão bloqueadas aguardando o próximo evento, o mecanismo de espera do host avança o frame, produz o VBlank, entrega a interrupção ao dispatcher e acorda a thread que estava esperando. O jogo continua executando seu próprio loop.

O Eidos também mantém um caminho headless reproduzível, com limite de frames e diagnóstico do ponto em que o boot parou. Isso permite testar a execução do código real sem depender inicialmente da janela gráfica.

**Adaptação obrigatória:** o Arkeon seguirá esse princípio, mas usará os contratos, símbolos, overlays, estruturas e dados de Platinum. O \`FrameDriver\` síncrono que já existe no Arkeon é útil para testes e apresentação, mas não substitui o loop de \`NitroMain\` nem o bloqueio/retomada de \`OS_WaitIrq\`.

Referências consultadas:

- [Eidos — boot do código original](https://github.com/Project-Holon/eidos/blob/ecd7e11debd815eecf207845022f1656efe172ec/docs/boot.md)
- [Eidos — runtime, frame loop e VBlank](https://github.com/Project-Holon/eidos/blob/ecd7e11debd815eecf207845022f1656efe172ec/docs/runtime.md)
- [Eidos — README e marcos de funcionalidade](https://github.com/Project-Holon/eidos/tree/ecd7e11debd815eecf207845022f1656efe172ec)

## 2. Sequência real de inicialização de Platinum

A sequência abaixo foi conferida no código de Platinum da revisão fixada. A ordem importa: não devemos inicializar o campo diretamente nem chamar serviços de uma etapa posterior antes que suas dependências existam.

### 2.1 Entrada em \`NitroMain\`

Arquivo upstream: [src/main.c](https://github.com/pret/pokeplatinum/blob/79f40c44924565dc1e88a498db9728f633dabe01/src/main.c).

A ordem observada é:

1. \`InitSystem()\`.
2. \`InitVRAM()\`.
3. \`InitKeypadAndTouchpad()\`.
4. Configuração da versão de cartucho GBA e leitura do estado de backlight.
5. Inicialização de serviços auxiliares e RTC.
6. \`InitApplication()\`, que limpa os ponteiros e IDs da aplicação atual/próxima.
7. Inicialização dos sistemas de fonte e dos três gerenciadores de fontes.
8. \`SaveData_Init()\`, guardando o objeto retornado em \`ApplicationArgs\`.
9. \`SoundSystem_Init()\`, recebendo dados de Chatot e Options do save.
10. \`Timer_Start()\`.
11. Verificações de estado de comunicação e backup do cartucho.
12. Enfileiramento da aplicação inicial conforme o estado do save e o parâmetro de reset.
13. Inicialização de RNG, brilho, tempo de jogo e flags globais.
14. Entrada no loop principal, que não retorna.

O caminho de aplicação inicial depende do estado do save. Quando há backup, o reset limpo encaminha para a abertura; o reset de erro encaminha ao fluxo de carregamento do save. Isso não deve ser substituído por uma tela ou por um estado de runtime inventado.

### 2.2 Dependências de \`InitSystem\`

Arquivo upstream: [src/system.c](https://github.com/pret/pokeplatinum/blob/79f40c44924565dc1e88a498db9728f633dabe01/src/system.c).

A implementação observada executa, nesta ordem:

1. \`OS_Init()\`.
2. \`FX_Init()\`.
3. \`GX_SetPower(GX_POWER_ALL)\` e \`GX_Init()\`.
4. \`OS_InitTick()\`.
5. \`InitHeapSystem()\`.
6. Criação dos quatro gerenciadores de tarefas (main, VBlank, post-VBlank e print), usando memória da Main Arena.
7. Desligamento inicial dos dois engines de display e seleção do modo main/sub.
8. Registro do handler de VBlank, habilitação das máscaras VBlank/FIFO e habilitação de IRQ.
9. Ativação da interrupção VBlank do GX.
10. \`FS_Init(1)\`.
11. Reserva do espaço de FAT/FNT na Main Arena e chamada de \`FS_LoadTable\`.
12. Inicialização do estado global de callbacks, canary e contadores.
13. Configuração do cache de cartão e inicialização da tabela CRC16.

Esse é o primeiro grande bloco executável do bootstrap. O Arkeon não deve declarar \`InitSystem\` funcional até que a sequência real tenha serviços hospedeiros compatíveis e testes de ordem, memória, erros e interrupções.

### 2.3 Loop principal do jogo

O loop de Platinum faz mais do que chamar um callback de atualização. Ele executa verificações de heap, atualiza entrada, trata reset, processa comunicação/aplicações e executa os gerenciadores de tarefas. Em seguida, aguarda VBlank por \`OS_WaitIrq\`, atualiza os contadores e executa callbacks de VBlank, áudio e tarefas post-VBlank.

Consequência: o futuro driver do Arkeon deverá deixar o loop original do jogo controlar a lógica. O host deve fornecer espera, interrupções, temporização e apresentação no momento correto; não deve executar um segundo loop que avance o jogo por fora.

### 2.4 Quando o \`FieldSystem\` aparece

Arquivo upstream: [src/field_system.c](https://github.com/pret/pokeplatinum/blob/79f40c44924565dc1e88a498db9728f633dabe01/src/field_system.c).

O \`FieldSystem\` não é criado diretamente no início de \`NitroMain\`. A aplicação de abertura/título e o fluxo de New Game/Continue determinam quando o template do campo é executado. Os templates \`gFieldSystemNewGameTemplate\` e \`gFieldSystemContinueTemplate\` usam callbacks próprios de inicialização, execução e saída.

Na inicialização do campo, Platinum cria os heaps Field2, Field3 e NetworkIcon; aloca e limpa a estrutura \`FieldSystem\`; cria o gerenciador de processos; associa o \`SaveData\`; restaura a localização do jogador; cria MapMatrix e inicializa dados de mapa, cursor da bolsa, Radar Chain, memória da Pokédex e estado do subscreen de batalha. O encerramento libera esses recursos e destrói os heaps correspondentes.

Portanto, tentar implementar apenas \`InitFieldSystem\` sem o caminho de aplicações, dados de save, heaps, mapas, arquivos e overlays não produz uma entrada válida no jogo.

### 2.5 Semântica de \`SaveData_Init\`

Arquivo upstream: [src/savedata.c](https://github.com/pret/pokeplatinum/blob/79f40c44924565dc1e88a498db9728f633dabe01/src/savedata.c).

\`SaveData_Init\` aloca e limpa o objeto \`SaveData\`, configura os metadados das páginas/blocos, verifica o conteúdo persistido e escolhe o caminho de carga. Para um save válido, reconstrói os dados existentes; para dados corrompidos, preserva o estado de erro e tenta a recuperação prevista pelo jogo; para um arquivo vazio, chama a inicialização do save novo. Também consulta os saves extras de Frontier e Video e atualiza as flags de diagnóstico.

A sessão Rust já existente para arquivos de save cobre partes importantes do formato, reconstrução, validação e persistência de saves existentes. Ela **não equivale ainda** à execução completa de \`SaveData_Init\`: em particular, a inicialização de um jogo novo precisa executar as 38 funções originais de inicialização da SaveTable, e os saves extras precisam ser coordenados de acordo com o fluxo do jogo.

## 3. Estado verificado do Arkeon

A inspeção foi feita na branch \`main\` do commit indicado no início deste documento.

| Área | Estado encontrado | O que ainda falta para o boot |
|---|---|---|
| Entrada do aplicativo | \`app/src/main.rs\` valida cartucho e oferece diagnósticos/inspeção; termina sem iniciar o jogo | Caminho de sessão nativa em vez de somente CLI de diagnóstico |
| Ciclo de vida | \`EngineLifecycle\` e \`GameRuntime\` possuem fases, relógios, fila de IRQ, alarmes e estado econômico mínimo | Orquestrar os serviços reais de inicialização de Platinum |
| OS tick e Timer 3 | Relógios host e respectivas superfícies C/Rust já possuem implementação parcial | Inicialização integrada a \`OS_Init\` e ao loop real |
| IRQ | Tabela lógica de handlers, máscaras e espera de IRQ têm cobertura host | Dispatcher completo, produtor físico de VBlank, entrega no ponto correto e retomada das threads do jogo |
| Heap e arenas | Há arenas host, heaps aninhados, perfil de heaps Platinum e backing para as tabelas de heap | Executar a sequência real de \`InitHeapSystem\`, expor as funções Nitro necessárias e provar o ciclo completo de alocação/liberação |
| NitroFS | Leitores, VFS, sessões, registry, tabelas FAT/FNT, `nitro_fs_ffi` e binding da sessão já existem | A ABI C síncrona do archive ROM principal exporta `FS_Init`, `FS_IsAvailable`, `FS_GetTableSize`, `FS_LoadTable`, `FS_InitFile`, `FS_OpenFile`, `FS_ReadFile`, `FS_SeekFile` e `FS_CloseFile`. `run_platinum_init_system` mantém o binding durante a chamada C original. Uma fixture independente C/Rust do ciclo init/tabelas/open/read/seek/close foi adicionada; aguarda CI. | Fechar as APIs FS adicionais exigidas pelo overlay e provar os arquivos da abertura sobre a ROM local; a fixture sintética não comprova NitroMain nem a closure completa do overlay. |
| Renderização | Renderer 2D headless e primitivas afins existem | Estado VRAM/registradores, inicialização GX, OAM/paletas, composição e ligação ao VBlank; GX 3D continua incompleto |
| Entrada | Há modelos e ferramentas auxiliares no workspace | \`InitKeypadAndTouchpad\`, amostragem de botões e touch no ciclo do jogo |
| SaveData | Parser, reconstrução, sessão de arquivo e persistência parcial de saves existentes | Chamada e ABI do caminho original, save novo, inicializadores SaveTable e integração ao bootstrap |
| Áudio | Leitores e engine host de sequências e vozes evoluíram | \`SoundSystem_Init\`, callsites SND/NNS reais, driver e saída de dispositivo |
| Aplicações e overlays | Catálogo e partes do runtime de overlays existem | ApplicationManager, carregamento/descarregamento e execução dos templates reais |
| FieldSystem | Há adaptadores isolados para alguns dados/funções de Platinum | Inicialização, execução e teardown do campo na ordem original |
| Loop do jogo | \`FrameDriver\` oferece execução headless síncrona de callbacks | Loop de \`NitroMain\`, \`OS_WaitIrq\`, scheduler e interrupções dirigindo frames |

### Limite importante do FrameDriver

O próprio código de \`crates/engine/src/frame_driver.rs\` documenta que o driver trabalha sobre um \`GameRuntime\` já inicializado e não substitui o loop de boot de Platinum. Isso está correto e deve permanecer assim. Não devemos conectar a lógica do jogo ao FrameDriver como atalho para simular \`NitroMain\`.

## 4. Decisões técnicas para a próxima implementação

A próxima implementação deverá começar no início da cadeia real e avançar na ordem abaixo:

1. **Contrato hospedeiro de \`OS_Init\`:** inventariar o estado global e os serviços de OS efetivamente usados por Platinum na inicialização; compor relógio, estado de IRQ, arenas e mecanismos de espera sem declarar suporte a threads ou interrupções ainda ausentes.
2. **\`InitHeapSystem\`:** ligar a inicialização original de arenas e heaps aos serviços host existentes, conferindo a ordem e os tamanhos contra os contratos medidos de Platinum.
3. **Gerenciadores de tarefas e interrupções:** integrar a criação dos quatro task managers, handler/mascaras IRQ e VBlank com testes determinísticos de ordem e retomada.
4. **NitroFS no boot:** conectar \`NitroFsGuestContext\` e \`NitroFsArchiveSession\` à memória da sessão e à ABI C real de \`FS_Init\`, \`FS_GetTableSize\` e \`FS_LoadTable\`; depois ligar as chamadas \`FSFile\` exigidas pelo inventário de callsites.
5. **GX, VRAM e entrada:** implementar a parte de registradores/estado necessária aos caminhos de Platinum, mantendo renderer e host separados.
6. **Save, fontes, RTC e áudio:** ligar os serviços ao objeto \`ApplicationArgs\` e à ordem real de \`NitroMain\`; completar o caminho de save novo antes de aceitar New Game.
7. **ApplicationManager, overlays e loop:** executar as aplicações iniciais e chegar à abertura/título com o código do jogo. Só depois avançar para New Game/Continue e \`FieldSystem\`.

A primeira meta de boot verificável é executar o caminho original até a abertura/tela de título, sem ROMs ou dados de jogo no repositório/CI. A integração de New Game/Continue e a entrada no campo será uma meta posterior.

## 5. Critérios para declarar a etapa concluída

- [ ] \`InitSystem\` executa na ordem de Platinum, sem stubs que retornem sucesso falsamente.
- [ ] \`InitVRAM\` e entrada têm estado hospedeiro mensurável e coberto por testes.
- [ ] \`FS_Init\`/tabelas/FSFile funcionam pela ABI C com dados NitroFS locais.
- [ ] SaveData válido, corrompido e vazio seguem resultados próprios de Platinum; save vazio executa os 38 inicializadores originais.
- [ ] O host entrega VBlank/IRQ e acorda \`OS_WaitIrq\` no momento esperado.
- [ ] \`NitroMain\` e o ApplicationManager executam o fluxo inicial sem um loop paralelo de simulação.
- [ ] A abertura/tela de título é atingida e observada numa sessão real de Platinum.
- [ ] O mesmo contrato é compilado para Windows x64, Linux x64 e Android arm64; testes de dispositivo serão registrados separadamente.

**Resultado desta auditoria:** a ordem real e os principais bloqueios estão identificados. Nenhum desses critérios de boot foi marcado como concluído nesta etapa.
## 6. Detalhamento do contrato ARM9 de \`OS_Init\`

A documentação de referência do NitroSDK declara que, no ARM9, \`OS_Init\` executa uma sequência de inicializações, não apenas a configuração de IRQ. O contrato documentado enumera:

1. \`OS_InitArena\`;
2. \`PXI_Init\`;
3. \`OS_InitLock\`;
4. \`OS_InitArenaEx\`;
5. inicialização da tabela IRQ por \`OS_InitIrqTable\`;
6. instalação do mecanismo de verificação da pilha IRQ;
7. \`OS_InitException\`;
8. \`MI_Init\`;
9. \`OS_InitVAlarm\`;
10. \`OS_InitThread\`;
11. \`OS_InitReset\`;
12. \`CTRDG_Init\`;
13. \`CARD_Init\`;
14. \`PM_Init\`.

Referência de contrato: [NitroSDK — OS_Init](https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/os/init/OS_Init.html).

**Importante:** no ARM9, \`OS_Init\` não inicializa o OS Tick nem o alarme comum. A documentação orienta chamar \`OS_InitTick\` e, se necessário, \`OS_InitAlarm\` separadamente. O código de Platinum segue essa separação: \`InitSystem\` chama \`OS_Init()\` primeiro e \`OS_InitTick()\` depois de \`GX_Init()\`. O Arkeon já possui a conversão monotônica de OS Tick e as exportações C correspondentes; elas não devem ser reinicializadas por um atalho dentro de \`OS_Init\`.

### Cobertura atual e lacunas

| Responsabilidade de \`OS_Init\` | Situação do Arkeon | Próxima prova exigida |
|---|---|---|
| Arenas Main/MainEx e limites | \`OsArenaManager\` reserva backing host e acompanha cursores; não configura os nove espaços/endpoints DS a partir do layout de build | Derivar limites e alinhamento do perfil Platinum e validar as reservas iniciais |
| PXI e serviços do outro processador | Não há serviço PXI/IPC integrado ao boot | Definir mensagens/estados realmente chamados por Platinum e um adaptador host, sem criar um ARM7 emulador |
| Lock/MainEx | Sem contrato Nitro de locks/MainEx ligado ao bootstrap | Inventariar callsites e decidir suporte conforme o alvo e a imagem validada |
| IRQ table | Tabela C de handlers, máscaras IE/IME e dispatcher lógico host existem | Conectar a inicialização, os handlers internos exigidos, flags e entrega no ponto real de interrupção |
| IRQ stack checker | Não implementado | Definir backing de pilha e contrato de diagnóstico sem confundir com o heap canary de Platinum |
| Exceções | Diagnóstico/crash report de boot ainda não existe | Criar relatório de falhas com thread, PC/estado disponível e etapa de inicialização |
| MI | Primitivas de cópia/preenchimento host já existem | Verificar se \`MI_Init\` requer estado global adicional na revisão NitroSDK fixada |
| V-Alarm | Não existe ABI Nitro de V-Alarm; \`AlarmQueue\` é um serviço genérico e não substitui essa API | Inventariar usos reais e implementar somente o contrato necessário |
| Threads | Política de estado/prioridade, filas, run token cooperativo e handoff de OS_WaitIrq para threads vinculadas já existem em Rust | Completar ABI/layout OSThread, associação ao bootstrap original, idle/Halt event pump e regras Nitro ainda não verificadas |
| Reset | Há estados de ciclo de vida do motor, mas não os parâmetros e a semântica completa de reset Nitro | Auditar \`OS_GetResetParameter\`, \`OS_InitReset\`, \`SoftReset\` e reinício da sessão |
| CTRDG/CARD/PM | Não há adaptadores completos dessas bibliotecas no bootstrap | Mapear apenas os comportamentos de cartucho/backup/energia usados pelo caminho escolhido de Platinum |

### Threads: dependência crítica para o loop

A documentação NitroSDK informa que \`OS_InitThread\` registra a própria aplicação como thread launcher, com prioridade 16, e cria a thread ociosa com prioridade 32. O idle é a menor prioridade e permanece em Halt quando não há outra thread executável. Referência: [NitroSDK — OS_InitThread](https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/os/thread/OS_InitThread.html).

O Eidos documenta que seu boot executa o loop real do jogo e que a espera por IRQ, a entrega de VBlank e a retomada de threads estão conectadas ao modelo single-core do DS. A observação de comportamento que importa ao Arkeon é: **não podem existir duas threads do jogo executando simultaneamente como se o DS tivesse múltiplos ARM9**. A implementação Arkeon deve ser própria e em Rust, sem copiar código, estruturas, scheduler ou mecanismos internos do Eidos.

O estado atual da ponte \`OS_WaitIrq\` é insuficiente para declarar esse requisito atendido: uma Condvar bloqueia a thread chamadora e pode acordar vários waiters para reavaliar flags; isso não representa por si só seleção por prioridade, transferência de execução, launcher/idle ou retorno da thread após interrupção.

### Decisão desta subetapa

Não exportar um \`OS_Init\` vazio/parcial nem chamar \`OS_InitTick\` dentro dele. Isso faria o código C acreditar que serviços fundamentais estão prontos quando não estão. Antes de habilitar a chamada original, implementar e testar os componentes faltantes requeridos pelo caminho de Platinum e somente então compor a sequência do ARM9.

A próxima subetapa deve completar os serviços do início de `OS_Init` (principalmente PXI, lock e estado de IRQ/stack) antes de compor o encadeamento. Depois, avançar para o **event/idle-Halt pump**: deve participar do scheduler, produzir VBlank/Timer nos limites corretos e acordar a launcher sem introduzir um segundo loop de simulação. Em seguida, integrar a inicialização de threads e os gerenciadores de tarefas ao caminho original de NitroMain. Não exportar OS_Init antes de fechar suas dependências.

## 7. Núcleo inicial do scheduler (05/12/2026)

O crate \`arkeon-ds-services\` agora contém \`os_thread\`, um modelo determinístico de estados, fila executável e prioridades. A fatia cobre o estado inicial launcher/idle, criação de threads de usuário em Sleeping, wakeup, preempção por prioridade superior, sleep, yield, encerramento de threads de usuário e Disable/EnableScheduler aninhados.

**Limite:** esse código ainda não cria threads do host, transfere contexto, implementa OSThread/OSThreadQueue C ou liga a thread idle ao Halt/VBlank. Não exporta \`OS_InitThread\` nem torna \`OS_Init\` operacional. O comportamento de empate entre threads da mesma prioridade ainda precisa de confirmação completa contra o contrato Nitro nas combinações de create/wakeup/sleep.

O contrato, o escopo e as limitações estão em [docs/OS_THREAD_SCHEDULER.md](OS_THREAD_SCHEDULER.md).

## 8. Filas de espera no núcleo do scheduler

O módulo \`arkeon_ds_services::os_thread\` agora modela filas de espera identificadas pela sessão. Uma thread pode dormir numa fila, \`wake_queue\` acorda todos os waiters válidos e o scheduler escolhe a próxima thread por prioridade. O wakeup direto remove a thread da fila antes de torná-la Ready, impedindo wakeup duplicado. Snapshots mostram a fila atual sem expor ponteiros.

A semântica está coberta por testes sintéticos. Ainda não há \`OSThreadQueue\` C, ABI de \`OS_InitThreadQueue\`, \`OS_SleepThread\` ou \`OS_WakeupThread\`, nem handoff de execução real. Ver [docs/OS_THREAD_SCHEDULER.md](OS_THREAD_SCHEDULER.md).

## 9. Handoff cooperativo entre threads host

\`OsThreadHostRuntime\` agora coordena o scheduler por \`Arc<Mutex<OsThreadScheduler>>\` e \`Condvar\`. O chamador cria cada thread host Rust, faz a thread chamar \`wait_for_turn\` e usa as operações de handoff para sleep, wakeup, yield e encerramento. Uma thread só pode modificar o scheduler quando sua identidade é a corrente; quando perde o token, bloqueia até voltar a ser selecionada.

O teste concorrente cria uma thread host real, entrega o token, dorme em uma fila, acorda a thread e confirma o retorno do token e o encerramento. Isso demonstra o mecanismo de handoff cooperativo do host em testes; não demonstra ainda a execução de \`NitroMain\`.

Ainda faltam associação automática dos threads ao bootstrap original, idle/Halt event pump, integração de IRQ/VBlank e ABI C/layout de \`OSThread\`. A espera de IRQ atual continua sem handoff ao scheduler. Ver [docs/OS_THREAD_SCHEDULER.md](OS_THREAD_SCHEDULER.md).


## 10. Primeira integração entre OS_WaitIrq e o run token

A ponte C agora reconhece threads host vinculadas ao OsThreadHostRuntime. Quando o código chama OS_WaitIrq ou OS_WaitVBlankIntr, a espera pode usar a fila Nitro associada, entrar em Sleeping e liberar o token. Uma thread produtora vinculada publica a flag, acorda a fila e o waiter só continua quando for selecionado novamente.

A checagem do latch e a transição para Sleeping são sincronizadas sob o lock do scheduler. O fallback Condvar permanece para ferramentas e chamadas sem binding. Um teste concorrente verifica launcher produtora e worker aguardando IRQ.

**Limites:** event/idle-Halt pump, produtor automático de VBlank/Timer, ABI OSThread, ligação automática com NitroMain e GameRuntime::wait_irq por sessão permanecem pendentes. Esta subetapa não comprova boot ou jogo executável.


## 11. Validação CI da integração IRQ/run token

A revisão da subetapa 1.5 foi validada no run 2025: https://github.com/CarlosCosta07-s/Arkeon/actions/runs/47482454787.

- Linux e Windows passaram por formatação, testes do workspace, SaveTable, ABI C/Rust, Clippy e verificação do SVG.
- Android arm64 passou pela configuração SDK/NDK e compilação cruzada do runtime e das crates de compatibilidade.
- O teste concorrente scheduler_bound_irq_wait_releases_and_regains_the_run_token passou em Linux e Windows.

O resultado comprova o handoff IRQ cooperativo em threads host Rust e a compilação Android arm64. Não comprova boot, ROM real, tela inicial nem execução em aparelho.


## 12. Reauditoria do host idle e dos task managers de Platinum (05/12/2026)

### Referência Eidos atual

A revisão consultada do Eidos é `ecd7e11debd815eecf207845022f1656efe172ec`. `docs/boot.md`, `docs/runtime.md`, `sdk/os_interrupt.c`, `sdk/os_thread.c` e `demo/eidos_boot.c` descrevem o mesmo princípio: o jogo mantém NitroMain; o contexto idle produz um frame no halt hook; depois que o hook retorna, o OS toma a IRQ e acorda a thread apropriada. A lista de task callbacks do Eidos é específica da arquitetura dele e não substitui os quatro gerenciadores de Platinum.

### Fonte Platinum revisada

A revisão fixada de `pret/pokeplatinum` `79f40c44924565dc1e88a498db9728f633dabe01` foi revisada em `src/sys_task_manager.c`, `include/sys_task_manager.h`, `src/sys_task.c`, `include/sys_task.h`, `src/system.c` e `src/main.c`.

As quatro capacidades originais são main 160, VBlank 32, post-VBlank 32 e print 4. A execução é feita em callsites diferentes: `VBlankIntr` roda o manager VBlank após marcar a flag e esperar DMA; NitroMain executa main/print no trecho condicional de atualização, print novamente mais adiante e post-VBlank após sua espera. `DummyVBlankIntr` não executa as VBlank tasks.

### Código novo do Arkeon

- `OsThreadIdlePump` cria uma thread host que só executa quando a identidade Idle possui o run token.
- `IdleFramePump` usa `FramePacer`, consulta Timer 3 e preserva o prazo do VBlank caso uma IRQ de Timer 3 entregue o token ao jogo.
- `signal_vblank_after_render` coloca commit e render antes da entrega da IRQ C.
- `arkeon_ds_services::sys_task` fornece o modelo Rust dos quatro managers, com capacidades originais, ordenação estável, estado Active/Inactive e mutação durante callbacks.

### O que ainda não está comprovado

O pump ainda não está ligado ao caminho de boot da aplicação nem aos callsites originais de NitroMain. O modelo SysTask ainda não tem layout/ABI C e não está conectado aos handlers. Ainda faltam os layouts/serviços completos de OSThread, OS_Halt e OS_Init, os periféricos/ARM7, a apresentação de vídeo e a execução real de NitroMain. Portanto, nenhum boot visual de Platinum é declarado.


## 13. ABI e alocação dos quatro SysTaskManagers (05/12/2026)

A revisão Eidos reconsultada é `ecd7e11debd815eecf207845022f1656efe172ec`. Ela confirma que o boot mantém NitroMain original, usa um único run token, levanta IF durante o halt hook e só toma a interrupção quando o halt retorna. O Arkeon passou a separar pedido IF e dispatcher da mesma forma: VBlank/Timer 3 podem ficar pendentes, o dispatcher roda após o retorno do hook, os handlers acordam waiters sem trocar o token no meio da IRQ e Idle cede o token após o dispatcher terminar.

Para Platinum, a revisão `pret/pokeplatinum` `79f40c44924565dc1e88a498db9728f633dabe01` continua sendo a autoridade para os quatro gerenciadores. O Arkeon agora possui:

- `repr(C)` host-native `SysTaskWire`/`SysTaskManagerWire`, sizing contíguo e símbolos C implementados em Rust;
- fixture C que compara sizeof/alinhamento/offsets e chama os símbolos C/Rust;
- wrappers globais `SysTask_Start`, VBlank, post-VBlank e print;
- `PlatinumTaskManagerArena`, que reserva os quatro blocos da arena Main em ordem original e retém as vistas de memória;
- `PlatinumTaskManagerBinding`, guard que mantém o proprietário emprestado e desvincula os wrappers ao ser descartado;
- testes de capacidade 160/32/32/4, execução C, rollback, retorno LIFO da arena e ciclo de binding/unbinding.

### Validação CI 2069

[GitHub Actions run 2069](https://github.com/CarlosCosta07-s/Arkeon/actions/runs/47541094011) passou em Linux, Windows e cross-compile Android arm64. Incluiu workspace tests, SaveTable, C/Rust ABI, Clippy e verificação do SVG. A etapa Android foi compilação cruzada, não execução num dispositivo.

### Próximo bloqueio real

Os quatro managers ainda não estão atribuídos aos campos `gSystem.mainTaskMgr`, `vBlankTaskMgr`, `postVBlankTaskMgr` e `printTaskMgr`, nem os callsites originais de `NitroMain`/`VBlankIntr` foram ativados. Antes disso, falta a fronteira C de alocação da arena que executa o contrato de `OS_AllocFromMainArenaLo`, além do encadeamento completo de `InitSystem`/IRQ/OS_Init. O port ainda não declara primeiro boot visual nem janela de jogo.


## 14. ABI C de arenas Main/MainEx e validação (05/12/2026)

A revisão Eidos consultada é `ecd7e11debd815eecf207845022f1656efe172ec`. A documentação NitroSDK confirma que `OS_InitArena` inicializa limites e que os allocators reservam regiões low/high; Eidos oferece uma adaptação host com backings estáveis e verificação dos limites. O Arkeon implementa agora uma fronteira C própria em `os_arena_ffi.rs`.

### Estado implementado

- Configuração host de backing antes do boot por `Arkeon_ConfigureHostArena`.
- `OS_InitArena` one-shot, que exige Main e aceita MainEx opcional.
- `OS_GetArenaLo/Hi`, `OS_SetArenaLo/Hi`, `OS_AllocFromArenaLo/Hi` e wrappers Main/MainEx.
- Ponteiros nativos estáveis provenientes do `OsArenaManager`, não truncados em campos guest de 32 bits.
- Validação de alinhamento/limites/falta de espaço, e rollback LIFO quando o limite é reposicionado para trás.
- Fixture C/Rust em `crates/ffi-probe` que testa os símbolos e os cursores reais.

### CI 2075

[GitHub Actions run 2075](https://github.com/CarlosCosta07-s/Arkeon/actions/runs/47542295124) passou em Linux e Windows (formatação, workspace tests, SaveTable, C/Rust ABI, Clippy e ícone) e cross-compilou runtime e ABI para Android arm64.

### Limitações

A camada aceita somente Main e MainEx, não as nove arenas Nitro. Ela não grava a tabela compartilhada OSiArenaInfo em memória guest e não calcula por conta própria os limites iniciais: o futuro launcher precisa fornecer a capacidade derivada do layout de Platinum antes de chamar o boot. `OS_InitArena` ainda não está integrado a `OS_Init`; consequentemente, `InitSystem`, `NitroMain` e as reservas reais dos quatro managers ainda não foram executadas pela cadeia original. Nenhum boot visual é declarado.


## 15. Diagnóstico C da prontidão das arenas (05/12/2026)

A fronteira de arena expõe agora consultas host somente leitura para o launcher: `Arkeon_HostArenaIsConfigured`, `Arkeon_HostArenaIsInitialized` e `Arkeon_HostArenaCapacity`. O contador `Arkeon_HostArenaInvalidCallCount` torna observáveis falhas que a assinatura `void OS_InitArena(void)` não pode devolver diretamente ao chamador C.

A fixture C/Rust valida dois caminhos: uma tentativa de `OS_InitArena` antes de Main estar configurada não marca a arena como inicializada e incrementa o contador; em seguida, a configuração correta permite a inicialização, expõe as capacidades, preserva a inicialização idempotente e limpa estado/diagnóstico no reset. Também testa a falha por falta de espaço.

**Limite mantido:** isso não calcula a capacidade Main a partir do linker/imagem Platinum, não implementa as outras arenas Nitro e não liga `OS_InitArena` à função original `OS_Init`. O serviço apenas torna a prontidão verificável pelo futuro loader; `OS_Init` continua bloqueado pelas dependências listadas na seção 6.

A referência comportamental Eidos foi atualizada para `ecd7e11debd815eecf207845022f1656efe172ec`. Sua separação entre jogo original, memória DS e serviços de host orienta a arquitetura; nenhum código, fixture ou estrutura interna foi reutilizado.


## 16. Revisão de progresso: System, SysTask e footprint ARM9 (05/12/2026)

### Revisões verificadas

- Arkeon `main`: HEAD `d3299b8c4decd55d03ef26c3c7006c8ada12d702fa900623827f1f8b657263a7`.
- Eidos `main`: HEAD consultado `ecd7e11debd815eecf207845022f1656efe172ec`; foram revisitados `docs/boot.md` e `docs/runtime.md`.
- Platinum: revisão autorizada e fixada `79f40c44924565dc1e88a498db9728f633dabe01`; foram rechecados `src/system.c`, `src/main.c` e `include/system.h`.

O Eidos continua executando o loop original do jogo e separando código do jogo, memória DS e serviços dependentes de CPU/hardware. Essa observação orienta o comportamento-alvo, mas não autoriza copiar código, fixtures, estruturas internas ou ferramentas. A sequência e o layout de `System` abaixo vêm exclusivamente do código fixado de Platinum.

### Progresso novo desde a seção 15

1. **Instalação host-owned dos quatro SysTaskManagers em `System`.** `PlatinumTaskManagerArena::bind_to_system` agora instala os managers Main/VBlank/PostVBlank/Print nos quatro campos correspondentes do prefixo original de `System`. A ponte C valida alinhamento, campos inicialmente nulos, capacidades 160/32/32/4 e identidade distinta dos quatro ponteiros antes de publicar os wrappers. O guard mantém o proprietário emprestado e o unbind limpa os campos. A fixture C/Rust verifica instalação, rejeição de segunda instalação, execução de tarefa e limpeza.

2. **Diagnóstico da prontidão das arenas.** A ABI de arena passou a expor consultas somente leitura de configuração, inicialização e capacidade, além de contador de chamadas inválidas. Isso permite ao loader detectar que `OS_InitArena` não aceitou a Main, apesar de sua assinatura Nitro retornar `void`.

3. **Medição de regiões residentes ARM9.** `NdsArm9MemoryFootprint` reúne interseções da imagem estática inicial, BSS, seções autoload e overlays ARM9 com uma janela de memória informada pelo chamador. Calcula um limite inferior alinhado a 32 bytes para o cursor candidato. Esse valor **não é** o símbolo de linker `SDK_MAIN_ARENA_LO`, não determina sozinho a capacidade da arena e não inclui heaps/threads/estado de SDK. A janela de memória e o mapeamento real ainda precisam ser determinados por evidência específica de Platinum.

### Ordem original confirmada em Platinum

A rechecagem de `src/system.c` confirma a ordem dentro de `InitSystem`:

1. `OS_Init`;
2. `FX_Init`, `GX_SetPower`, `GX_Init`;
3. `OS_InitTick`;
4. `InitHeapSystem`;
5. alocação e inicialização dos quatro SysTaskManagers na Main Arena;
6. configuração de display e handler/máscaras de VBlank/FIFO;
7. `GX_VBlankIntr(TRUE)`;
8. `FS_Init(1)`, `FS_GetTableSize`, alocação da tabela e `FS_LoadTable`.

A ordem de `NitroMain` continua começando por `InitSystem`, `InitVRAM` e `InitKeypadAndTouchpad`, antes de SaveData e SoundSystem. A instalação host-owned dos managers é uma capacidade de sessão/diagnóstico; **não** significa que o `InitSystem` original já tenha sido executado nem que os callsites originais estejam conectados.

### Validação observada

A execução GitHub Actions `47548822841` passou em Linux, Windows e cross-compile Android arm64. O resultado cobre formatação, testes do workspace, SaveTable, ABI C/Rust, Clippy, verificação do SVG e compilação cruzada Android. O job Android não é teste de execução em aparelho.

### Bloqueios que permanecem

- O footprint medido ainda não substitui a obtenção do mapa de memória/linker real de Platinum nem calcula o backing correto de Main/MainEx.
- A ABI de arena ainda só oferece Main e MainEx e não representa a tabela guest completa de arenas Nitro.
- `OS_Init` não deve ser exportado como stub: PXI, locks, MainEx, IRQ table/stack, exceções, V-Alarm, threads, reset e serviços de cartucho/energia ainda precisam de contratos e integração verificáveis.
- A criação host-owned dos SysTaskManagers ainda não executa o caminho original de alocação de `InitSystem`; os handlers e callsites de `NitroMain`, `VBlankIntr` e `DummyVBlankIntr` continuam sem integração ponta a ponta.
- NitroFS, GX/VRAM, entrada, SaveData de jogo novo, áudio, ApplicationManager e overlays ainda precisam ser ligados ao bootstrap real.

**Próximo incremento recomendado:** auditar e fechar o contrato de memória usado por `Heap_InitSystem` e `OS_AllocFromMainArenaLo`, derivando o ponto inicial da Main Arena do layout real de Platinum. Só depois disso conectar a alocação original dos quatro managers e testar a sequência C completa. Não usar o candidato do footprint como endereço definitivo sem uma segunda fonte de validação.

Nenhum ROM, save, firmware ou dado extraído foi adicionado ao repositório. Nenhum código, asset, fixture, estrutura interna ou ferramenta do Eidos foi copiado.


## 17. Auditoria de capacidade e limites do bootstrap (05/12/2026)

### 17.1 O que pode ser determinado com evidência

A revisão fixada de Platinum fornece os quatro tamanhos de heaps raiz e as capacidades dos quatro SysTaskManagers. A soma dos heaps raiz é `0x13B810` bytes. O bloco de metadados de `Heap_InitSystem` depende da largura de ponteiro do processo: para 32 bits, a equação da fonte produz 724 bytes; para 64 bits, 1064 bytes. O preSize derivado do MD5 fica no intervalo de 0 a 256 bytes, alinhado a quatro.

Foi adicionado `PlatinumMainArenaBudget`, que calcula, para a ABI C/Rust do host atual, o limite inferior conhecido: preSize, metadados, quatro heaps raiz e os quatro blocos de SysTaskManager com alinhamento nativo. Também permite somar o tamanho de FAT/FNT retornado por `FS_GetTableSize`, após a inicialização do FS.

Esse orçamento é **somente um mínimo conhecido**. Ele não é o limite superior da Main Arena, não inclui memória livre para heaps dinâmicos e overlays, nem prova que os bytes correspondentes estão livres no mapa de memória do ARM9.

### 17.2 Correção: configuração real do linker e limite superior do SDK

A auditoria inicial não havia identificado que `platinum.us/main.lsf.in` é a especificação de link de Platinum e que `platinum.us/meson.build` gera `main.lcf` usando o template do NitroSDK. A revisão do NitroSDK fixada pelo `subprojects/NitroSDK.wrap` é `eaae40f199c0a8827947afbc33227b6ba2f9d45c`.

As evidências fixam os limites da região Main:

- `tools/m2ctx/m2ctx.sh` e `tools/devtools/gen_compile_commands.py` confirmam `SDK_4M`, `SDK_TS` e `SDK_ARM9`.
- `include/nitro/hw/ARM9/mmap_global.h` fixa `HW_MAIN_MEM = 0x02000000` e a janela física de 4 MiB.
- `include/nitro/hw/ARM9/mmap_main.h` define `HW_MAIN_MEM_MAIN_SIZE = 0x3E0000` quando `SDK_TS` está ativo.
- `libraries/os/src/os_arena.c` define `OSi_MAIN_ARENA_HI_DEFAULT = HW_MAIN_MEM_MAIN_END`.
- Logo, **Main Arena HI = `0x023E0000`** para o build Platinum fixado.
- `platinum.us/main.lsf.in` começa o módulo estático em `0x02000000`. O template `specfiles/ARM9-TS.lcf.template` posiciona `arena.MAIN` após a imagem estática e todos os overlays residentes em MAIN, alinha `SDK_SECTION_ARENA_START` a 32 bytes e define `SDK_MAIN_ARENA_LO = SDK_SECTION_ARENA_START`.

O layout retail agora pode ser reconstruído pelo `PlatinumSdkTsMainArenaLayout::measure`, que aplica a janela SDK_TS e a regra `SDK_SECTION_ARENA_START` aos module params ARM9 e a todos os overlays ARM9 validados. `NitroFs::measure_platinum_main_arena` obtém esses metadados diretamente da imagem selecionada. A base `0x02100000` continua sendo apenas uma entrada sintética de teste.

A configuração `SDK_4M` também desabilita MainEx no NitroSDK (`OSi_MainExArenaEnabled = FALSE`). Portanto, MainEx não pode ser tratado como memória extra disponível para este perfil Platinum.

### 17.3 Estado real das quatro integrações solicitadas

| Item | Estado verificável |
|---|---|
| Auditoria dos heaps raiz e ordem | Confirmada na fonte Platinum fixada |
| Limite inferior de memória conhecido | Calculado por `PlatinumMainArenaBudget` |
| Limites da Main Arena | High fixado em `0x023E0000`; low reconstruído por `PlatinumSdkTsMainArenaLayout` a partir do módulo ARM9 e da tabela completa de overlays residentes |
| Validação de capacidade/alinhamento | Bounds, high, low/alinhamento e orçamento mínimo são validados; fixture C/Rust executa as reservas em backing host |
| `OS_InitArena` / `OS_InitArenaEx` | Duas fases C/Rust testadas; MainEx só fica visível após enable prévio + segunda fase + backing; demais arenas/MPU ainda ausentes |
| `Heap_InitSystem` | Fixture C/Rust reserva preSize, metadados e quatro backings; ainda não cria os quatro NNS ExpHeaps nem handles válidos |
| Quatro SysTaskManagers | Fixture C/Rust aloca e inicializa os quatro blocos na Main, instala no prefixo `System` sintético e executa uma tarefa; os callsites originais ainda não estão conectados |
| Sequência C/Rust | Há fixture da sequência inicial de reservas e managers; ainda não executa `OS_Init` completo nem os callsites originais de `InitSystem` |

### 17.4 Próximo bloqueio concreto

Para concluir a integração real, o caminho de boot precisa chamar a preparação baseada em `NitroFs::measure_platinum_main_arena` antes de `OS_InitArena`, e depois conectar a sequência original de `InitSystem` à implementação C/Rust de heap e aos quatro managers. O low calculado deve permanecer rastreável aos module params e overlays da imagem selecionada.

A implementação não deve transformar `OS_InitArena` em um alias enganoso de `OS_Init`, nem escrever handles host em slots de ponteiro NNS. O teste ponta a ponta deverá chamar o caminho C original e verificar os quatro campos de `System`, o consumo real da Main Arena, o alinhamento de cada bloco e a falha limpa quando a capacidade for insuficiente.

### 17.5 Testes adicionados nesta etapa

- `PlatinumMainArenaBudget`: ordem, soma dos quatro heaps raiz, alinhamento dos quatro managers, acréscimo da tabela FS e máximo de preSize.
- Rejeição de preSize fora do intervalo possível pelo algoritmo original.

Os testes do C ABI dos SysTaskManagers e do layout C/Rust do bloco Heap_InitSystem, incluindo a nova fixture de reservas, continuam complementares; eles não substituem a futura execução dos callsites originais. Nenhum ROM, save, firmware ou dado extraído foi adicionado ao repositório.


## 18. Integração do mapa ARM9 e configuração segura da Main Arena (05/12/2026)

### 18.1 Contrato implementado

Foi adicionado `PlatinumArm9MainArenaBounds`, que valida:

- `low` reconstruído pelo layout Platinum SDK_TS a partir dos module params ARM9 e overlays residentes;
- `high` exatamente igual a `0x023E0000`;
- `low` dentro da região ARM9 Main e alinhado a 32 bytes;
- capacidade positiva;
- capacidade suficiente para o pior `preSize` possível (256 bytes), metadados, heaps raiz e quatro SysTaskManagers na ABI host.

A ABI `Arkeon_ConfigurePlatinumMainArena` recebe o low/high calculado pelo preparador do cartucho, verifica o contrato e configura o backing Main antes de `OS_InitArena`. O caminho de diagnóstico `--prepare-main-arena` já chama `prepare_platinum_main_arena`, que lê o módulo ARM9 e overlays por NitroFS, calcula o layout e configura o backing. Esse comando não chama `OS_InitArena`, `OS_Init`, `InitSystem` nem `NitroMain`; a preparação no fluxo normal de boot ainda deve ser conectada explicitamente.

### 18.2 Sequência original de OS_Init confirmada

O NitroSDK fixado confirma que `OS_Init` chama `OS_InitArena` antes de `PXI_Init`, `OS_InitLock`, `OS_InitArenaEx`, inicialização da tabela IRQ, stack checker, exceções, MI, VAlarm, VRAM-exclusive, threads, reset, cartucho e cartão. A rotina original `OS_InitArena` configura Main, zera MainEx para SDK_4M e também inicializa ITCM, DTCM, Shared e WRAM Main.

O Arkeon agora exporta duas fases host: `OS_InitArena` torna Main acessível e mantém MainEx nula; `OS_InitArenaEx`, chamada posteriormente na ordem NitroSDK, só expõe MainEx se ela tiver sido habilitada antes da primeira fase e houver backing explícito. `OS_EnableMainExArena`/`OS_DisableMainExArena` rejeitam chamadas após a inicialização. A fixture C/Rust testa o perfil Platinum SDK_4M com MainEx desabilitada e o caminho genérico habilitado.

O contrato continua parcial: o host ainda não consulta `OS_GetConsoleType()` para reproduzir a guarda de tamanho físico de 4 MB antes de expor MainEx, não programa as duas regiões de proteção/MPU de `OS_InitArenaEx` e não configura ITCM, DTCM, Shared e WRAM Main. O teste genérico que habilita MainEx cobre somente enable/backing e não deve ser interpretado como prova da decisão de hardware Platinum. PXI, lock, IRQ stack checker, exceções, MI, VAlarm, VRAM-exclusive e threads também não estão encadeados em uma implementação completa de `OS_Init`. Não foi criado um `OS_Init` falso para ocultar essas ausências.

### 18.3 O que ainda bloqueia a execução dos callsites originais

- O low é reconstruído pelo layout SDK_TS a partir da imagem ARM9 e dos overlays; o high está fixado. A integração normal do preparador à sequência de boot ainda está pendente.
- O Arkeon ainda não compila/integra a implementação original NitroSDK `OS_Init` e todos os seus serviços dependentes.
- O runtime de heaps mantém handles NNS opacos/nulos: ainda falta a ABI compatível de `NNS_FndCreateExpHeap` e a criação real dos quatro ExpHeaps.
- Os quatro SysTaskManagers host-native e o prefixo `System` já possuem testes C/Rust, mas não são chamados pelos quatro callsites do `InitSystem` original.
- Portanto, ainda não existe um teste end-to-end que execute `OS_Init` → `Heap_InitSystem` → quatro callsites originais, usando o intervalo resolvido do linker.

Não foram copiados código, assets ou ferramentas do Eidos. As novas constantes e contratos vêm do NitroSDK e da especificação de link Platinum fixados, com suas origens documentadas. Nenhum ROM, save, firmware ou dado extraído foi adicionado ao repositório.

### 18.4 Fixture C/Rust da sequência inicial

A fixture C `arkeon_os_arena_abi_probe` agora percorre, em um único cenário:

1. Configuração da Main Arena usando low/high do perfil Platinum e validação Rust.
2. `OS_InitArena` e primeira alocação pela ABI C.
3. Reserva do pior `preSize` (256 bytes).
4. Cálculo e inicialização física das cinco tabelas de `Heap_InitSystem`, com layout medido na ABI C.
5. Reserva dos quatro backing blocks de heap raiz, nas dimensões e ordem originais.
6. Alocação e inicialização C dos quatro `SysTaskManager`, com capacidades 160/32/32/4.
7. Instalação no prefixo `System`, execução de uma tarefa e unbind/limpeza.

Essa fixture valida a ordem de reservas e as fronteiras C/Rust. Ela **não** instancia NNS ExpHeaps reais, não chama o `OS_Init` completo do SDK e não é uma execução dos callsites originais compilados de `InitSystem`. Os handles NNS continuam nulos, conforme o contrato do bloco físico atual.



## 18.21 Mapeamento guest completo de OSSystemWork (06/12/2026)

### Referência e implementação

Mantemos Eidos como referência de comportamento do host: o estado compartilhado que o código do jogo lê precisa corresponder ao estado consultado pelos serviços. A adaptação usa o layout Nitro de Platinum e uma implementação própria, sem reutilizar código ou estrutura interna do Eidos.

`OsSystemWork` agora expõe leitura/escrita guest little-endian de toda a faixa `0x027FFC00–0x02800000` (0x400 bytes). Os campos foram ligados explicitamente aos offsets do layout, incluindo bytes reservados, áreas de ROM/RTC, parâmetros e callbacks PXI, máscaras de lock, sete lock words, memória de touch e command area. As áreas de bytes usam backing atômico e os campos escalares continuam com largura/alinhamento de Nitro.

`GuestMemorySession` reconhece o bloco completo em suas operações de leitura/escrita e retorna erro para acessos que saem da região. O snapshot serializado é uma visão dos campos reais do serviço, não uma cópia paralela de bytes.

### Limites

Esta é a região Rust/MMIO da sessão guest. Ela ainda não fornece um ponteiro host contíguo válido para loads/stores C volatile, não liga as operações ao binário original de `OS_Init` e não comprova a passagem por `InitSystem`. As chamadas especiais PXI/lock, a composição de host e a sequência de boot precisam continuar coerentes quando o mapa de memória C for conectado. O loop de `NitroMain` e a abertura/título de Platinum seguem pendentes.

A sequência observada em Platinum continua sendo a referência funcional para o próximo serviço: `InitSystem` executa `OS_Init`, depois configura gráficos/tick/heaps, inicializa IRQ/VBlank e carrega as tabelas NitroFS com `FS_Init`, `FS_GetTableSize` e `FS_LoadTable`. O runtime NitroFS existente ainda precisa ser conectado a essa memória e à ABI C.

Referências: [Eidos — boot](https://github.com/Project-Holon/eidos/blob/5a0ea3f9ba0b20afb08a9e762999dbb31b58fc45/docs/boot.md), [Platinum — system.c](https://github.com/pret/pokeplatinum/blob/79f40c44924565dc1e88a498db9728f633dabe01/src/system.c).

## 19. Estado atualizado de NNS ExpHeap, Heap_InitSystem e footprint ARM9 (05/12/2026)

Esta seção atualiza os pontos de estado das seções anteriores que ficaram superados pelas implementações e provas C/Rust posteriores.

### 19.1 Heaps Platinum e NNS

A camada `crates/ds-services/src/nns_exp_heap.rs` agora implementa a superfície NNS ExpHeap usada pelos testes do Arkeon, com handles C no backing fornecido, cabeçalhos de heap/bloco, listas de blocos livres/usados, alocação pela frente e por trás, liberação, resize, grupos, modos, consultas e verificações. Também implementa o adapter NNSFndAllocator do sabor ExpHeap.

A camada `crates/ds-services/src/platinum_heap_ffi.rs` fornece a implementação de compatibilidade C ABI do Arkeon para `Heap_InitSystem` e wrappers da API lógica de heaps Platinum. Ela prepara as cinco tabelas, os quatro templates raiz, IDs lógicos, sentinela, contadores, subheaps, alocações e liberação. Essa função é uma implementação Rust do Arkeon com a assinatura C esperada; não é o corpo original de `pret/pokeplatinum/src/heap.c`. Na integração futura, o link deve selecionar uma única definição desse símbolo.

A fixture C `probe_platinum_heap_system_api` chama diretamente a API Rust pelo ABI C e verifica:
- os handles System, Save e Application;
- a ausência de handle funcional para o backing Debug de 16 bytes;
- alocação frente/trás, free, resize e contador de blocos;
- criação/destruição de subheaps nos dois sentidos;
- allocator ExpHeap e invalidação de handles após teardown.

O run [47557084097](https://github.com/CarlosCosta07-s/Arkeon/actions/runs/47557084097) passou em Windows x64, Linux x64 e Android arm64 para essa implementação e fixture. Isso valida a API hospedeira e sua fronteira C/Rust, não executa o `InitSystem` original.

### 19.2 Validação do low da Main Arena contra a memória residente

O parser `arkeon-cartridge` expõe `NdsArm9MemoryFootprint`, que mede as regiões residentes ARM9 que intersectam uma janela escolhida: imagem estática inicial, BSS estático, seções autoload/copy e entradas de overlay ARM9 (incluindo o intervalo BSS declarado nos registros).

A função genérica `validate_linker_arena_low` valida um low fornecido externamente. Para o perfil efetivo do projeto, a implementação paralela acrescentou `PlatinumSdkTsMainArenaLayout::measure`, que aplica a janela exata do SDK fixado e reconstrói o `SDK_MAIN_ARENA_LO` a partir do maior fim residente, alinhado a 32 bytes. A API `NitroFs::measure_platinum_main_arena` lê o ARM9 do cartucho selecionado, expande BLZ quando aplicável, interpreta os module params e passa a tabela de overlays ARM9 validada a esse cálculo.

A evidência de build foi conferida na configuração Meson do NitroSDK fixado pelo wrap: ela define `SDK_4M`, `SDK_TS` e `SDK_ARM9`. A configuração do NitroSDK, e não apenas o arquivo raiz Meson de Platinum, é a fonte do define efetivo. Assim, o limite alto de Main RAM é `0x023E0000` e a capacidade antes das alocações é calculada pelo layout reconstruído. O low `0x02100000` da fixture C continua sendo apenas uma entrada sintética; não deve ser tratado como o valor real da build.

A medição pelo NitroFS tem limite explícito para a quantidade de bytes ARM9 que pode carregar/descomprimir e não inclui ROMs, jogos ou dados protegidos em CI. Ela já possui um teste de leitura a partir de uma ROM sintética. O novo teste `reconstructs_platinum_sdk_ts_main_arena_from_cartridge_metadata` valida diretamente a reconstrução do layout completo.

O run [47557651988](https://github.com/CarlosCosta07-s/Arkeon/actions/runs/47557651988) passou em Windows x64, Linux x64 e Android arm64 para a implementação inicial da validação do footprint e para as demais provas existentes. O teste NitroFS de reconstrução do perfil SDK_TS foi adicionado depois dessa execução e aguarda sua própria CI.

### 19.3 Limites que permanecem

1. A fixture chama `Heap_InitSystem` diretamente, mas os callsites de `InitSystem` no código original ainda não estão conectados ao serviço C/Rust.
2. O caminho de diagnóstico `--prepare-main-arena` já calcula e configura a Main Arena a partir do cartucho selecionado. Ainda falta chamar essa preparação no fluxo de inicialização normal antes de `OS_InitArena`; `0x02100000` continua restrito às fixtures sintéticas.
3. O `OS_Init` host continua parcial: ainda faltam os serviços originais de OS/PXI/IRQ/threads/reset/MI/VRAM e sua ordem completa.
4. O `InitSystem` ainda requer FX, GX, VBlank/IRQ, FS_Init, tabela FAT/FNT, cache e CRC em execução encadeada ao código original.
5. A superfície NNS implementada abrange o sabor ExpHeap e as operações testadas; não equivale a toda a biblioteca NitroSystem nem cobre todos os sabores de allocator ou todas as funções NNS.

A CI comprova os testes e os alvos indicados em cada run. Ela não substitui o teste end-to-end com o executável nativo de Platinum e a Main Arena resolvida pelo linker.

## 18.5 PXI como próxima dependência do bootstrap

O contrato NitroSDK fixado mostra que `PXI_Init()` chama `PXI_InitFifo()`. No ARM9, o FIFO prepara a tabela de callbacks e o indicador de callbacks do `OSSystemWork`, limpa/ativa o canal de FIFO, registra `PXIi_HandlerRecvFifoNotEmpty` no IRQ de recepção e executa o handshake IPCSYNC com o ARM7. O handshake troca nibbles de quatro bits e só termina ao observar o zero de retorno depois de pelo menos cinco iterações; a espera é limitada a 1000 polls por avanço do peer.

O Eidos confirma que esse ponto requer uma camada hospedeira: mantém o transporte IPC FIFO, um ciclo de serviço ARM7 e responders por tag; a rotina de boot avança o peer durante os pontos de espera do processador. A implementação host do Eidos serve como evidência arquitetural e de comportamento. Nenhum código, estrutura interna ou responder do Eidos foi copiado. Fontes examinadas: [NitroSDK `pxi_init.c`](https://github.com/ntrtwl/NitroSDK/blob/eaae40f199c0a8827947afbc33227b6ba2f9d45c/libraries/pxi/src/pxi_init.c), [NitroSDK `pxi_fifo.c`](https://github.com/ntrtwl/NitroSDK/blob/eaae40f199c0a8827947afbc33227b6ba2f9d45c/libraries/pxi/src/pxi_fifo.c), [NitroSDK `os_spinLock.c`](https://github.com/ntrtwl/NitroSDK/blob/eaae40f199c0a8827947afbc33227b6ba2f9d45c/libraries/os/src/os_spinLock.c) e [Eidos `sdk/pxi.c`](https://github.com/Project-Holon/eidos/blob/d6b69d45afee3117e151639b7a9293ad4c632789/sdk/pxi.c).

### Núcleo Rust adicionado

`arkeon-ds-services::pxi` agora contém dois blocos separados:

- `PxiHandshakePeer` + `run_pxi_startup_handshake`: eco e avanço do nibble IPCSYNC, janela de 1000 polls, timeout limitado e fidelidade ao incremento do loop NitroSDK depois de um timeout;
- `PxiMessage` + `PxiTransport`: wire format de tag (5 bits), erro (1 bit), payload (26 bits), duas filas circulares independentes de 16 palavras e estado correspondente aos flags principais de `IPCFIFOCNT` (empty/full, enable, erro sticky e habilitação de IRQ).
- `PxiCallbackTable` + `dispatch_one_for_arm9` / `dispatch_one_for_arm7`: duas tabelas independentes de callbacks por endpoint, máscara host de callbacks disponíveis, tratamento do tag zero reservado, chamada do callback e regra de devolver mensagens sem callback com o bit de erro; respostas que já chegam marcadas como erro são descartadas em vez de gerar um loop de respostas.

Os testes cobrem o wrap de 16 nibbles, latência do peer, timeout/recuperação, nibble inválido, limites da mensagem, capacidade 16, fila cheia/vazia, wrap dos slots, independência das direções, erro sticky/acknowledge, flags de IRQ, máscara de callbacks, chamada de callback, retorno de erro e descarte de erro sem callback.

**Limite atual:** o transporte continua sendo um modelo de estado Rust, não um mapeamento de registradores MMIO nem um driver PXI completo. O callback table é estado host e ainda não publica a máscara no `OSSystemWork::pxiHandleChecker` guest. Também faltam a exposição/atualização real de IPCSYNC/IPCFIFOCNT, a integração de recepção com IRQ 18, um serviço ARM7 ligado ao run token e os responders ARM7. Não exporta `PXI_Init` nem `PXI_InitFifo`; portanto, ainda não pode ser chamado pelo `OS_Init` original. O peer de handshake usado nos testes é controlado em teste e não executa firmware ARM7.

### Próxima implementação em ordem

1. Ligar o transporte ao serviço ARM7 hospedado e à agenda/run token, incluindo o par IPCSYNC e o ciclo de avanço do peer.
2. Publicar a máscara de callbacks no SystemWork guest e implementar o lado ARM7 dos callbacks, sem confundir a tabela host com memória guest.
3. Ligar a solicitação de IRQ 18 à tabela IRQ host e testar entrega, mascaramento e reentrada no ponto correto de despacho.
4. Implementar os responders ARM7 usados pelo arranque de Platinum (OS/lock, RTC, PM, cartão/FS e áudio) conforme os callsites reais, sem simular sucesso quando uma resposta obrigatória não existe.
5. Só então exportar a ABI C `PXI_Init`/`PXI_InitFifo` e permitir que a sequência NitroSDK avance para `OS_InitLock`.

O mesmo rigor vale para `OS_InitLock`: ele depende de estado compartilhado de lock com o ARM7 e não deve ser representado por um no-op. Até que PXI e a contraparte ARM7 forneçam esse handshake, `OS_Init` continua bloqueado e não há declaração de inicialização do jogo concluída.

## 18.6 OSLockWord: contrato atômico adicionado, inicialização ARM7 ainda pendente

O header NitroSDK fixado define `OSLockWord` como `u32 lockFlag`, `u16 ownerID`, `u16 extension`, totalizando 8 bytes, alinhamento de 4, offsets 0/4/6. O código original `OS_TryLockByWord` usa `MI_SwapWord(lockID, &lockp->lockFlag)`; só quando o valor anterior é zero chama o callback e publica `ownerID`. `OS_UnlockByWord` valida `ownerID`, limpa o owner, executa o callback e só depois libera `lockFlag`.

Fontes fixadas: [NitroSDK `spinLock.h`](https://github.com/ntrtwl/NitroSDK/blob/eaae40f199c0a8827947afbc33227b6ba2f9d45c/include/nitro/os/common/spinLock.h) e [NitroSDK `os_spinLock.c`](https://github.com/ntrtwl/NitroSDK/blob/eaae40f199c0a8827947afbc33227b6ba2f9d45c/libraries/os/src/os_spinLock.c).

### Núcleo host implementado

`arkeon-ds-services::os_lock` agora fornece `#[repr(C)] OsLockWord` com campos atômicos de 32/16/16 bits, layout medido, snapshot, try-lock, unlock, leitura do proprietário e publicação explícita de `extension` pelo serviço peer. A operação de try-lock usa `AtomicU32::swap` com ordering acquire/release, preserva o resultado de busy do valor anterior e só atualiza `ownerID` depois da aquisição. O unlock reproduz a ordem owner-zero → callback → flag-zero.

O mesmo módulo fornece `OsLockIdPool` para os namespaces ARM9 e ARM7. As duas máscaras iniciais são `0xFFFFFFFF` e `0xFFFF0000`; a alocação usa o primeiro bit alto disponível na ordem CLZ do NitroSDK, e as operações de retorno não liberam os IDs reservados de debug/sistema (`0x70/0x7F` e `0xB0/0xBF`).

`lock_by_word_with_service` fornece o equivalente cooperativo do spin loop Nitro, mas com limite de tentativas e um ponto explícito de serviço/yield. Um host bloqueado não fica preso em loop infinito sem dar oportunidade ao peer ARM7.

A fixture `arkeon-ffi-probe::os_lock_abi_probe` mede `sizeof`, `_Alignof` e `offsetof` do lado C e compara com o layout Rust: 8 bytes, alinhamento 4, offsets 0/4/6. Testes Rust adicionais cobrem aquisição, contenda, owner mismatch, ordem do callback de unlock, timeout cooperativo, exaustão/reuso dos pools e namespaces dos dois processadores.

### OSSystemWork e o handshake cooperativo

O Arkeon agora modela `OSSystemWork` como um wire block `#[repr(C)]` de `0x400` bytes, alinhamento 4, no endereço guest `HW_MAIN_MEM_SYSTEM = 0x027FFC00`. Os offsets validados em Rust são: `pxiSignalParam=0x380`, `pxiHandleChecker=0x388`, máscaras de IDs ARM9/ARM7 em `0x3B0/0x3B8`, sete locks em `0x3C0..0x3F8`, `lock_INIT=0x3F0` e `command_area=0x3FE`. Endereços de thread continuam como `u32` guest; não são ponteiros host.

A fixture `arkeon-ffi-probe::os_system_work_abi_probe` compara o tamanho, alinhamento e offsets-chave com uma estrutura C equivalente, pelo mesmo módulo FFI autorizado do crate. Ela cobre tanto a forma do bloco quanto o `OSLockWord` aninhado.

As duas metades de `OS_InitLock` agora estão representadas como máquinas de estados cooperativas:
- `OsArm9LockInit::step`: zera `lockFlag`, adquire o temporário `0x7E`, aguarda `extension==0`, inicializa a máscara ARM9, limpa exatamente os cinco locks no intervalo Nitro `[HW_SHARED_LOCK_BUF, HW_CTRDG_LOCK_BUF)`, libera `0x7E` e adquire `0x7F`;
- `OsArm7LockInit::step`: publica `extension=0`, aguarda `ownerID==0x7F`, inicializa a máscara ARM7 e publica `extension=0xBF`.

O scheduler deve chamar os dois `step` sobre a **mesma instância** de `OsSystemWork`. Cada chamada é limitada a uma transição; não há spin infinito nem avanço automático do ARM7 escondido dentro de uma função ARM9. Os testes exercitam o handshake intercalado, a espera por uma extensão não-zero, as máscaras finais e a retenção do system lock `0x7F` pelo ARM9.

### Por que OS_InitLock ainda não foi ligado

O contrato de memória e as duas metades do protocolo existem, mas a função Nitro ainda depende de:
1. colocar o único `OsSystemWork` no backing guest persistente em `0x027FFC00` e mapear o subintervalo `HW_INIT_LOCK_BUF=0x027FFFF0` como a mesma palavra para ARM9 e ARM7;
2. chamar os `step` de cada lado pelo scheduler/run-token real ligado ao peer ARM7, não por uma fixture ou um callback sintético;
3. transferir os owners dos buses de cartão/cartucho (`MIi_SetCardProcessor` e `MIi_SetCartridgeProcessor`) para ARM7 na etapa ARM9 correta;
4. preservar o controle de interrupções/Fiq e validar os callsites de lock concorrentes reais;
5. exportar e integrar as ABI C `OS_InitLock`, `OS_LockByWord`, `OS_TryLockByWord` e `OS_UnlockByWord` somente depois que o scheduler e o backing compartilhado existirem.

O novo estado Rust é uma implementação host original das transições, não um substituto para a chamada de hardware MI nem para o runtime ARM7. Não se deve escrever `extension=0` no lado ARM9 para contornar o peer.

### Próxima implementação em ordem

1. Ligar `PxiTransport` ao serviço ARM7 hospedado e ao run-token, começando pelo passo IPCSYNC e a agenda do peer.
2. Criar a alocação guest persistente e única de `OsSystemWork` e publicar os mesmos bytes/atomics para os dois processadores.
3. Fazer o scheduler intercalar `OsArm9LockInit::step` e `OsArm7LockInit::step`, depois ligar os registros MI de propriedade dos buses.
4. Só então expor a ABI C de locks e inserir `OS_InitLock` no segundo estágio de `OS_Init`.

Até esses passos passarem com o backing real, a sequência original permanece bloqueada depois de `PXI_Init`; não há `OS_Init` parcial que retorne sucesso.


### Gate adicional: operações MI obrigatórias na metade ARM9

A máquina `OsArm9LockInit` agora recebe uma implementação explícita de `OsInitLockHardware`. Essa interface exige as duas operações na ordem NitroSDK — transferência do bus de cartão ao ARM7 e depois do bus do cartucho ao ARM7 — após inicializar as máscaras/limpar os cinco locks compartilhados e antes de liberar o lock temporário `0x7E`.

Cada operação retorna sucesso ou erro. A máquina tem fases separadas para as duas transferências; se uma falhar, o passo retorna erro e mantém o lock temporário adquirido. Ao retomar, continua na operação que falhou e não repete uma transferência anterior já concluída. A fixture verifica essa recuperação.

**Ainda não existe uma implementação concreta do adapter host** que acesse os registradores/call sites MI correspondentes no mapeamento guest. Portanto, a interface impede que a máquina avance sem um adapter, mas não prova que a transferência de hardware já acontece. Até o runtime fornecer esse adapter e chamar os passos pelo run-token real, nenhuma ABI pública `OS_InitLock` deve ser ligada ao `OS_Init`.

## 18.7 Backing host do MI_EXMEMCNT para OS_InitLock

### Contrato NitroSDK revisado

A revisão fixada do NitroSDK (`eaae40f199c0a8827947afbc33227b6ba2f9d45c`) confirma que `MIi_SetCardProcessor` e `MIi_SetCartridgeProcessor` fazem read-modify-write de `reg_MI_EXMEMCNT`, no endereço ARM9 `0x04000204`. Os campos são independentes:

| Campo | Máscara | Shift |
|---|---:|---:|
| MP — proprietário do bus de cartão | `0x0800` | 11 |
| CP — proprietário do bus de cartucho DS | `0x0080` | 7 |

O valor `MI_PROCESSOR_ARM7` é 1 e `MI_PROCESSOR_ARM9` é 0. Cada escrita deve preservar todos os demais bits do registrador.

Fontes: [NitroSDK `exMemory.h`](https://github.com/ntrtwl/NitroSDK/blob/eaae40f199c0a8827947afbc33227b6ba2f9d45c/include/nitro/mi/exMemory.h) e [NitroSDK `ioreg_MI.h`](https://github.com/ntrtwl/NitroSDK/blob/eaae40f199c0a8827947afbc33227b6ba2f9d45c/include/nitro/hw/ARM9/ioreg_MI.h). A referência Eidos foi reconsultada em `main`, HEAD `c4838f1d3ff33d1b441d723783e9c019f8c360d2`, nos documentos [boot](https://github.com/Project-Holon/eidos/blob/c4838f1d3ff33d1b441d723783e9c019f8c360d2/docs/boot.md) e [runtime](https://github.com/Project-Holon/eidos/blob/c4838f1d3ff33d1b441d723783e9c019f8c360d2/docs/runtime.md). O Eidos orienta a separação entre código do jogo, registradores/memória guest e serviços host; nenhuma implementação, estrutura ou fixture foi copiada.

### Implementação Arkeon

`arkeon-ds-services::mi_exmemcnt::MiExMemcntRegister` contém um backing host `AtomicU16` e implementa `OsInitLockHardware`. As atualizações MP/CP usam operação atômica read-modify-write, portanto uma atualização concorrente não apaga o campo alterado pela outra nem modifica os demais bits.

A fixture `nitro_arm9_os_init_lock_adapter_updates_both_mi_bus_owner_fields` avança as máquinas ARM9/ARM7 sobre uma instância comum de `OsSystemWork` e passa o adapter `MiExMemcntRegister` à máquina ARM9. Ela verifica que MP muda para ARM7 antes de CP, que o handshake alcança o lock de sistema e que os bits não relacionados permanecem preservados. Outro teste verifica as duas máscaras e as mudanças de proprietário isoladamente.

### Limite obrigatório

`MiExMemcntRegister` ainda é um backing atômico host. **Ele não está mapeado no registrador guest `0x04000204`, não possui read/write hooks no mapa MMIO e não é acessado pelo código C original de Platinum.** A implementação valida a semântica das operações exigidas pelo NitroSDK, mas não prova acesso real ao hardware virtualizado.

Também continuam pendentes o único backing persistente de `OSSystemWork` compartilhado pelos domínios ARM9/ARM7, a conexão do transporte PXI ao peer ARM7/run-token e a integração das máquinas de estado ao caminho original `OS_Init`. Portanto, este adapter não libera o gate de `OS_InitLock`, não é uma implementação completa de `OS_InitLock` e não altera a decisão de manter `OS_Init` fora do fluxo até que a memória compartilhada, o peer e a MMIO guest estejam ligados e testados.
## 18.8 Peer ARM7 determinístico para o handshake IPCSYNC

### Contrato observado no NitroSDK

`PXI_Init()` chama `PXI_InitFifo()`. Na inicialização não-emulador, o lado ARM9 lê o nibble recebido, publica o mesmo valor como eco e aguarda uma mudança; o loop só termina quando recebe zero após pelo menos cinco iterações. O lado ARM7 publica os nibbles de 8 até 0 e aguarda o eco de cada um antes de avançar. O handshake acontece antes do tráfego normal de mensagens PXI.

Fonte fixada: [NitroSDK `pxi_init.c`](https://github.com/ntrtwl/NitroSDK/blob/eaae40f199c0a8827947afbc33227b6ba2f9d45c/libraries/pxi/src/pxi_init.c) e [NitroSDK `pxi_fifo.c`](https://github.com/ntrtwl/NitroSDK/blob/eaae40f199c0a8827947afbc33227b6ba2f9d45c/libraries/pxi/src/pxi_fifo.c). A revisão Eidos consultada continua `c4838f1d3ff33d1b441d723783e9c019f8c360d2` (`main`), incluindo `docs/boot.md` e `docs/runtime.md`; a separação entre código do jogo, memória/registradores guest e serviço host é a referência de comportamento. Nenhum código, asset ou fixture do Eidos foi reutilizado.

### Implementação Arkeon

`arkeon-ds-services::pxi::PxiIpcSyncLink` modela os dois nibbles de saída independentes com estado atômico compartilhado. `PxiArm7StartupPeer` implementa somente o lado ARM7 do protocolo: publica 8 e avança em direção a 0 quando observa o eco correspondente do ARM9. O `run_pxi_startup_handshake` existente continua sendo o lado ARM9, com limite de tentativas e relatório de progresso.

A fixture `nitro_arm7_startup_peer_echoes_the_arm9_sync_sequence_from_eight_to_zero` verifica a sequência, a ausência de avanço antes do eco, oito mudanças aceitas e a observação do eco terminal zero pelo peer ARM7. Esse peer é uma máquina de estados cooperativa, não um interpretador ARM nem uma implementação de firmware ARM7.

### Limite obrigatório

`PxiIpcSyncLink` ainda não está conectado ao registrador guest `REG_PXI_INTF` em `0x04000180`. O Arkeon ainda não liga o peer ao run-token/scheduler da sessão, ao backing compartilhado de `OSSystemWork`, ao registrador IPCFIFOCNT/FIFO, à IRQ de recepção ou aos callbacks Nitro. `PxiTransport` continua sendo uma primitiva de fila host separada.

Portanto, o teste demonstra somente o protocolo de nibble entre dois endpoints host. Não comprova `PXI_InitFifo` executado pelo código original, não habilita `PXI_Init` na cadeia de `OS_Init` e não altera o gate de boot. O próximo passo é conectar o link IPCSYNC a uma camada MMIO guest e agendar o peer no runtime ARM7 da sessão, mantendo FIFO, IRQ e `OSSystemWork` como etapas separadas.
## 18.9 Visões complementares do registrador IPCSYNC

A revisão fixada do NitroSDK define o mesmo offset `0x180` com nomes de endpoint espelhados: ARM9 lê `REG_PXI_SUBPINTF` e ARM7 lê `REG_PXI_MAINPINTF`. No lado ARM9, `A9STATUS` é a saída nos bits 8-11 e `A7STATUS` é a entrada nos bits 0-3. No lado ARM7, `A7STATUS` é a saída nos bits 8-11 e `A9STATUS` é a entrada nos bits 0-3. O endereço guest compartilhado é `0x04000180`.

Fontes: [NitroSDK ARM9 `ioreg_PXI.h`](https://github.com/ntrtwl/NitroSDK/blob/eaae40f199c0a8827947afbc33227b6ba2f9d45c/include/nitro/hw/ARM9/ioreg_PXI.h) e [NitroSDK ARM7 `ioreg_PXI.h`](https://github.com/ntrtwl/NitroSDK/blob/eaae40f199c0a8827947afbc33227b6ba2f9d45c/include/nitro/hw/ARM7/ioreg_PXI.h).

`PxiIpcSyncLink` agora expõe as visões `read_arm9_subpintf`/`write_arm9_subpintf` e `read_arm7_mainpintf`/`write_arm7_mainpintf`. A leitura de cada lado combina o nibble local de saída com o nibble remoto de entrada. As escritas alteram somente os bits 8-11 do endpoint chamador. As constantes públicas registram o endereço e as máscaras `0x0F00`/`0x000F`; a fixture verifica os dois formatos espelhados e a sequência de eco.

**Limite mantido:** essas funções são uma representação tipada do registrador, não hooks de MMIO. `GuestMemorySession` ainda não encaminha acessos em `0x04000180` para `PxiIpcSyncLink`; o registrador ainda não está conectado ao runtime ARM9/ARM7 nem ao run-token. Não declarar `PXI_InitFifo` integrado até que leituras/escritas reais do guest, scheduler do peer, IRQ e FIFO estejam conectados.
## 18.10 Despacho de IPCSYNC pela sessão MMIO guest

### Referência comportamental

A revisão Eidos main consultada nesta etapa é 23104feea25a92a418398bca46f7ee70352e8141 (06/12/2026, 06:12:14 no horário de Belém). Em docs/boot.md, o Eidos separa o código real do jogo, o espaço de endereços DS e os serviços host para operações que não podem ser executadas diretamente como código ARM no host. O documento descreve um arquivo de registradores I/O com hooks de leitura para valores dinâmicos e hooks de escrita para efeitos de hardware. docs/runtime.md reforça que o estado guest é construído explicitamente antes da execução e que a execução do jogo é serializada pelo run-token, com o agendamento pertencendo ao runtime. O Arkeon adota a separação e o despacho explícito, mas mantém seus próprios tipos e código; nenhuma implementação, estrutura, fixture ou código do Eidos foi copiado.

### Implementação Arkeon

GuestMemorySession agora possui um PxiIpcSyncLink compartilhado e encaminha acessos sobrepostos ao intervalo de dois bytes iniciado em PXI_INTF_GUEST_ADDRESS = 0x04000180:

- ARM9 lê a visão SUBPINTF e escreve somente seu nibble de saída nos bits 8-11.
- ARM7 lê a visão MAINPINTF e escreve somente seu nibble de saída nos bits 8-11.
- As leituras e escritas genéricas de dois bytes, assim como os wrappers little-endian u16, usam o despacho MMIO.
- Acesso de byte, palavra de 32 bits, endereço desalinhado ou qualquer intervalo que apenas atravesse parte do registrador retorna UnsupportedMmioAccess; não é tratado como RAM.
- pxi_ipc_sync_link() fornece um handle compartilhado para o runtime anexar seu peer ARM7. Uma chamada de leitura MMIO não avança nem agenda o peer.

As novas fixtures cobrem as duas visões no mesmo endereço, a escrita ARM9 observada pelo ARM7, o avanço cooperativo de nibble do peer para o registrador guest, a escrita do endpoint ARM7 e a rejeição de acessos parciais/largos. O registrador não consome a capacidade de backing de RAM da sessão.

### Limite obrigatório

Este incremento conecta o registrador IPCSYNC ao despacho Rust de GuestMemorySession, não à execução direta do jogo. Ainda não há tradução de ponteiros guest para uma janela de memória com hooks, acesso volatile C ao endereço, ligação do peer ao run-token/scheduler, transporte IPCFIFOCNT/FIFO, IRQ 18, callbacks PXI ou backing persistente único de OSSystemWork. Também não conecta MI_EXMEMCNT em 0x04000204 ao mesmo despacho; seu AtomicU16 continua sendo somente um adapter host.

Portanto, os testes desta etapa só podem comprovar o despacho tipado pelo runtime e o compartilhamento dos nibbles IPCSYNC. Não comprovam PXI_InitFifo executado pelo código original, não liberam OS_InitLock/OS_Init e não representam boot do jogo. A próxima etapa deve integrar o peer ARM7 ao scheduler da sessão, preservando o run-token e só então conectar FIFO, IRQ e OSSystemWork.
## 18.11 Despacho MMIO compartilhado de MI_EXMEMCNT

### Contrato NitroSDK conferido

A revisão fixada do NitroSDK eaae40f199c0a8827947afbc33227b6ba2f9d45c confirma que ARM9 usa REG_EXMEMCNT em 0x04000204, enquanto ARM7 expõe o mesmo endereço como REG_EXMEMCNT_L. Ambos definem o registrador de 16 bits e os campos MP (0x0800, shift 11) e CP (0x0080, shift 7). As rotinas MIi_SetCardProcessor e MIi_SetCartridgeProcessor que alteram os proprietários são compiladas no caminho SDK_ARM9; isso não torna o registrador invisível ao ARM7. Fontes: NitroSDK include/nitro/hw/ARM9/ioreg_MI.h, include/nitro/hw/ARM7/ioreg_MI.h e include/nitro/mi/exMemory.h.

A referência Eidos foi reconsultada em main, HEAD 23104feea25a92a418398bca46f7ee70352e8141. docs/boot.md descreve o arquivo de I/O com hooks de leitura e escrita separados do backing de memória guest; docs/runtime.md exige inicialização explícita do estado da máquina antes de executar o código do jogo e mantém o agendamento do processador dentro do runtime. O Arkeon aplica esse limite com um modelo Rust próprio, sem copiar código, estrutura ou fixtures.

### Implementação Arkeon

GuestMemorySession agora mantém uma única instância MiExMemcntRegister e despacha acessos little-endian de 16 bits em 0x04000204 para o mesmo backing nos domínios ARM9 e ARM7. A escrita MMIO substitui os 16 bits completos; os helpers set_card_processor e set_cartridge_processor continuam sendo atualizações atômicas read-modify-write que preservam os campos não selecionados.

O método mi_exmemcnt_register_mut() devolve a mesma instância usada pelo despacho MMIO, para que o adapter OsInitLockHardware do estado cooperativo ARM9 use o registrador da sessão em vez de um backing paralelo. As fixtures confirmam: valor escrito no ARM9 visível no ARM7, alterações MP/CP refletidas na leitura guest, escrita ARM7 visível no ARM9 e rejeição de acessos parciais/largos. O valor inicial zero é somente o estado sintético padrão deste backing; não é apresentado como uma medição do valor de power-on do hardware.

### Limite obrigatório

Este passo conecta PXI_INTF (18.10) e MI_EXMEMCNT (18.11) às APIs de acesso Rust de GuestMemorySession. Ainda não instala uma janela completa de registradores nem converte ponteiros/loads/stores volatile do C original para hooks; o código de Platinum ainda não lê/escreve esses registradores através desta sessão. O peer ARM7 permanece cooperativo e não é agendado pelo run-token; FIFO, IRQ18, callbacks PXI e backing compartilhado real de OSSystemWork continuam pendentes.

Por isso, a fixture prova somente que o mesmo modelo host é usado pelas leituras/escritas de 16 bits dos dois domínios e que o estado OS_InitLock pode receber esse backing. Não prova que OS_InitLock original ou PXI_InitFifo já executem no caminho NitroMain e não libera OS_Init/boot. A integração seguinte deve ligar o peer ao scheduler com run-token; depois, ligar FIFO, IRQ, callbacks e o OSSystemWork compartilhado, antes de abrir a fronteira do código original.
## 18.12 Turno do peer ARM7 protegido pelo run-token

### Referência Eidos

A revisão Eidos main consultada permanece em 23104feea25a92a418398bca46f7ee70352e8141. docs/boot.md descreve um único run-token para as threads de jogo: só a thread que possui o token executa, e o token é transferido nos pontos em que o DS troca de contexto. A mesma seção descreve ARM7 como serviço host de PXI. docs/runtime.md registra que o lado ARM7 recebe seu turno nos pontos de retorno de OS_RestoreInterrupts. O Arkeon aplica o princípio com sua própria API Rust; não copia os mecanismos internos do Eidos.

### Implementação Arkeon

OsThreadHostRuntime agora oferece service_arm7_peer_step(caller, peer). A operação exige que caller seja a thread atualmente selecionada, mantém o mutex do scheduler durante um único PxiHandshakePeer::step() e retorna NotCurrentThread sem tocar o peer quando o chamador não possui o run-token.

A fixture run_token_gates_each_bounded_arm7_peer_service_step verifica que o launcher pode ceder um passo ao peer, que uma thread idle apenas Ready não pode fazê-lo e que o nibble do peer permanece inalterado quando o token pertence a outra identidade. A chamada exige um passo curto e não reentrante; o contrato não permite executar loops de espera nem reentrar no scheduler dentro de step().

### Limite obrigatório

Este é um ponto de serviço protegido pelo scheduler, não uma ligação completa de OS_RestoreInterrupts. Ainda não existe uma função C do NitroSDK conectada a service_arm7_peer_step, o peer não foi anexado automaticamente à inicialização PXI da GuestMemorySession e o ARM7 não executa firmware/código de jogo. O método também não transfere o run-token para uma segunda thread guest: o serviço cooperativo é executado no ponto autorizado da thread dona do token.

Portanto, o teste prova apenas a autorização pelo run-token e a atomicidade do passo cooperativo. Não prova a execução simultânea de dois processadores, PXI_InitFifo original, FIFO, IRQ18 ou callbacks PXI. O passo seguinte é ligar o hook real de restauração de interrupções e o peer ao mesmo runtime/session; somente depois integrar os registradores e a fila FIFO/IRQ sem avançar o peer por leituras MMIO ou por um segundo loop independente.
## 18.13 ABI C de OS_RestoreInterrupts e turno do peer ARM7

### Referência NitroSDK

A revisão fixada do NitroSDK (eaae40f199c0a8827947afbc33227b6ba2f9d45c) define OSIntrMode como u32. Em libraries/os/src/os_system.c, OS_DisableInterrupts guarda e define somente HW_PSR_IRQ_DISABLE no CPSR; OS_EnableInterrupts limpa esse bit; OS_RestoreInterrupts restaura o bit IRQ do estado recebido e retorna o bit IRQ que estava ativo antes da restauração. O bit é 0x80. Isso é distinto de OS_DisableIrq/OS_EnableIrq/OS_RestoreIrq, que alteram o master enable IME no registrador de IRQ.

Fontes NitroSDK: [os_system.c](https://github.com/ntrtwl/NitroSDK/blob/eaae40f199c0a8827947afbc33227b6ba2f9d45c/libraries/os/src/os_system.c) e [system.h](https://github.com/ntrtwl/NitroSDK/blob/eaae40f199c0a8827947afbc33227b6ba2f9d45c/include/nitro/os/common/system.h).

### Referência comportamental Eidos

A revisão Eidos main foi atualizada e consultada nesta etapa: 5a0ea3f9ba0b20afb08a9e762999dbb31b58fc45. docs/runtime.md descreve o run-token único e declara que cada retorno de OS_RestoreInterrupts concede um turno ao serviço ARM7. O Arkeon adota essa fronteira de serviço cooperativa mantendo o runtime, a tabela de threads e o peer em implementações Rust próprias; nenhum código, fixture, estrutura ou asset do Eidos foi copiado.

Fonte: [Eidos docs/runtime.md](https://github.com/Project-Holon/eidos/blob/5a0ea3f9ba0b20afb08a9e762999dbb31b58fc45/docs/runtime.md).

### Implementação Arkeon

- OsThreadHostRuntime mantém um único slot para o peer PxiHandshakePeer da sessão. install_arm7_peer instala um peer e rejeita uma segunda instalação.
- service_bound_arm7_peer_step encontra a associação Nitro da thread host atual. Sem associação retorna None; com associação exige que o chamador ainda seja o proprietário do run-token antes de avançar o peer.
- O passo do peer ocorre com o lock do scheduler mantido. O contrato exige que PxiHandshakePeer::step seja curto, limitado e não reentrante; o serviço não cria uma segunda thread guest nem executa uma CPU ARM7.
- O Arkeon exporta OS_DisableInterrupts, OS_EnableInterrupts e OS_RestoreInterrupts com valores OSIntrMode de 32 bits. O modelo host por thread representa somente o I-bit CPSR IRQ (0x80); não representa todos os campos/modos do CPSR nem o estado FIQ.
- OS_RestoreInterrupts restaura o bit IRQ da thread host e, se essa thread estiver vinculada ao scheduler, solicita exatamente um passo ao peer ARM7 registrado. Uma chamada sem vínculo não avança peer algum. Erros de propriedade do run-token são contabilizados em arm7_peer_service_error_count, pois a ABI C original não oferece retorno de erro separado.
- A fixture C arkeon_os_irq_probe_restore_interrupts chama o símbolo OS_RestoreInterrupts exportado por Rust. O teste Rust valida o valor de retorno anterior 0x80 e observa o nibble ARM7 avançar de 8 para 7 pelo mesmo PxiIpcSyncLink.

### Limite obrigatório

Esta etapa liga o símbolo C host OS_RestoreInterrupts ao serviço cooperativo ARM7 e prova a ligação C -> Rust por uma fixture compilada. Ainda não liga as chamadas de OS_RestoreInterrupts do código C original de Platinum a uma sessão GuestMemorySession/NitroMain real: a fixture é um chamador C de teste, e o vínculo Nitro depende de bind_current_thread ter sido estabelecido pelo runtime. O modelo de CPSR é apenas o bit IRQ; não se afirma simulação arquitetural completa.

O peer ainda implementa somente o handshake IPCSYNC limitado. PXI_InitFifo original não está integrado ao fluxo NitroMain; FIFO, IPCFIFOCNT, IRQ 18, callbacks PXI e um serviço ARM7 completo ainda faltam. O backing de OSSystemWork ainda não é um único bloco persistente mapeado para ARM9/ARM7, e OS_InitLock/OS_Init/NitroMain continuam fora do caminho de inicialização executável.

Validação do código desta etapa: workflow 47639209183, com Linux e Windows aprovados (formatação, testes, relatório SaveTable, ABI C/Rust, Clippy e verificação do ícone). A compilação cruzada Android arm64 deve ser considerada separadamente até concluir. Essa validação não é teste em aparelho.
## 18.14 Peer ARM7 instalado a partir da sessão MMIO guest

### Implementação integrada

GuestMemorySession::install_arm7_startup_peer(&runtime) instala no OsThreadHostRuntime um PxiArm7StartupPeer criado a partir do próprio PxiIpcSyncLink pertencente à sessão. Assim, o registrador guest em 0x04000180 e o peer instalado compartilham a mesma instância; o chamador não precisa construir um segundo link nem sincronizar cópias de estado.

O contrato continua explícito: a sessão instala o peer uma única vez; a thread que executa o código guest precisa estar vinculada pelo runtime; OS_RestoreInterrupts solicita um único passo curto ao peer quando o chamador possui o run-token. A leitura ou escrita MMIO isolada não agenda nem avança o peer. O scheduler mantém a propriedade do token enquanto executa esse passo.

### Fixture de integração

A nova fixture guest_session_mmio_drives_its_registered_arm7_peer_via_os_restore_interrupts cobre o caminho composto:

- A criação do peer pela sessão publica o nibble ARM7 inicial 8, visível pela leitura MMIO de ARM7.
- ARM9 escreve o eco 8 pelo endereço guest 0x04000180.
- OS_DisableInterrupts salva o I-bit CPSR e OS_RestoreInterrupts restaura o estado anterior, solicitando o turno ARM7.
- A leitura do mesmo registrador pelo domínio ARM7 observa o nibble 7 e o eco 8 (0x0708).
- O ciclo seguinte ecoa 7, chama OS_RestoreInterrupts novamente e observa o nibble 6 com eco 7 (0x0607).

Isso elimina o link de teste paralelo que era usado nas fixtures anteriores: o MMIO lido/escrito e o peer servido pelo run-token agora pertencem à mesma sessão guest.

### Referência e validação

A referência comportamental continua sendo Eidos main 5a0ea3f9ba0b20afb08a9e762999dbb31b58fc45, em particular docs/runtime.md, que descreve o turno ARM7 em retornos de OS_RestoreInterrupts sob o run-token único. O Arkeon mantém seu próprio código Rust e a própria fronteira C de compatibilidade, sem copiar implementação ou estrutura do Eidos.

O código desta etapa passou formatação, testes, relatório SaveTable, validação ABI C/Rust, Clippy e verificação do ícone nos jobs Linux e Windows do workflow 47639561430. A compilação cruzada Android arm64 desse mesmo workflow ainda estava em execução ao registrar esta seção; não deve ser contabilizada como aprovada até a etapa de cross-compile terminar.

### Limite obrigatório

Apesar da fixture integrada, a instalação do peer ainda é uma operação explícita do host durante a preparação da sessão. O código C original de Platinum/NitroMain ainda não cria GuestMemorySession, não chama install_arm7_startup_peer e não estabelece por si só o vínculo host Nitro. A fixture testa a sequência real das APIs Rust da sessão e o símbolo C OS_RestoreInterrupts através do estado compartilhado, mas não é uma execução de NitroMain.

PxiArm7StartupPeer continua limitado ao handshake IPCSYNC 8..0; não é uma CPU ARM7, firmware ou serviço completo. IPC FIFO, IPCFIFOCNT, IRQ 18, callbacks PXI e um único OSSystemWork persistentemente compartilhado ainda faltam. OS_InitLock/OS_Init/NitroMain continuam sem estar completos no caminho real de inicialização.
## 18.15 Transporte PXI IPC FIFO — MMIO e interrupções 17/18

### Referências consultadas

A revisão Eidos consultada nesta etapa é 5a0ea3f9ba0b20afb08a9e762999dbb31b58fc45. Foram conferidos sdk/pxi.c, sdk/pxi.h, sdk/os_irq.c, docs/runtime.md e tests/test_pxi.c. O Eidos modela duas filas FIFO independentes de 16 palavras, mensagem com tag de 5 bits, bit de erro e payload de 26 bits; solicita IRQs por meio de um latch e deixa o dispatcher OS entregar o handler na fronteira de interrupção apropriada.

No NitroSDK fixado eaae40f199c0a8827947afbc33227b6ba2f9d45c, foram conferidos libraries/pxi/src/pxi_fifo.c, include/nitro/pxi/common/fifo.h, os headers ioreg_PXI ARM9/ARM7 e os headers de IRQ OS. Os registradores expostos pelo Arkeon usam os endereços guest 0x04000184 (IPCFIFOCNT), 0x04000188 (SEND_FIFO) e 0x04100000 (RECV_FIFO). As interrupções são OS_IE_FIFO_SEND (IRQ 17) e OS_IE_FIFO_RECV (IRQ 18).

Fontes: [Eidos pxi.c](https://github.com/Project-Holon/eidos/blob/5a0ea3f9ba0b20afb08a9e762999dbb31b58fc45/sdk/pxi.c), [Eidos pxi.h](https://github.com/Project-Holon/eidos/blob/5a0ea3f9ba0b20afb08a9e762999dbb31b58fc45/sdk/pxi.h), [Eidos runtime](https://github.com/Project-Holon/eidos/blob/5a0ea3f9ba0b20afb08a9e762999dbb31b58fc45/docs/runtime.md), [NitroSDK pxi_fifo.c](https://github.com/ntrtwl/NitroSDK/blob/eaae40f199c0a8827947afbc33227b6ba2f9d45c/libraries/pxi/src/pxi_fifo.c), [NitroSDK ioreg_PXI ARM9](https://github.com/ntrtwl/NitroSDK/blob/eaae40f199c0a8827947afbc33227b6ba2f9d45c/include/nitro/hw/ARM9/ioreg_PXI.h), [NitroSDK IRQ definitions](https://github.com/ntrtwl/NitroSDK/blob/eaae40f199c0a8827947afbc33227b6ba2f9d45c/include/nitro/os/common/interrupt.h).

### Implementação original do Arkeon

- PxiTransport mantém as duas direções (ARM9→ARM7 e ARM7→ARM9) como filas de 16 palavras e fornece vistas locais invertidas para SEND/RECV conforme PxiProcessor.
- PxiMessage preserva a codificação Nitro da palavra FIFO: tag 5 bits, indicador de erro 1 bit e payload 26 bits.
- GuestMemorySession possui um único PxiTransport protegido por Mutex e encaminha os acessos guest de largura exata: IPCFIFOCNT em 16 bits, SEND_FIFO em 32 bits para escrita e RECV_FIFO em 32 bits para leitura. Acesso parcial, largura incorreta e escrita em RECV_FIFO são recusados.
- IPCFIFOCNT expõe flags locais SEND_EMPTY/FULL, RECV_EMPTY/FULL, ERR, ENABLE e os enables de IRQ. SEND_CLEAR e ERR são comandos write-one; SEND_CLEAR esvazia somente a fila de envio do processador que escreveu.
- Os dois sentidos de envio e recebimento estão conectados ao backing compartilhado da sessão. A fila cheia gera PxiTransportError::Full e seta o estado sticky ERR do endpoint. A próxima operação FIFO detecta esse estado, reconhece ERR e retorna StickyError sem repetir a transferência; uma operação posterior volta a verificar a fila.
- Quando ARM7 envia com o receive-not-empty IRQ de ARM9 habilitado, ou quando ARM9 habilita essa IRQ havendo mensagem pendente, o Arkeon registra IRQ 18 no latch de IF do host. Quando ARM7 consome a última palavra da fila de envio ARM9→ARM7 com send-empty IRQ habilitado no ARM9, registra IRQ 17.
- A escrita FIFO não executa callback. As solicitações de IRQ apenas entram no latch host por raise_host_irq_request; a entrega de handlers continua pertencendo ao dispatcher de IRQ em seu ponto normal.

### Fixtures e validação

A fixture session_dispatches_bidirectional_pxi_fifo_registers_and_latches_irq18 exercita ARM7→ARM9 e ARM9→ARM7, leitura de status de cada endpoint, flags de FIFO vazio/não vazio, IRQ 18 e IRQ 17, profundidade de 16 palavras, fila cheia, ERR sticky, reconhecimento do erro e SEND_CLEAR. A fixture session_rejects_partial_and_wrong_direction_pxi_fifo_mmio_accesses valida as larguras e direções de MMIO. A fixture de serviço PXI em crates/ds-services/src/pxi.rs também verifica que a tentativa seguinte a um erro sticky reconhece ERR e falha antes de uma nova tentativa.

O workflow 47641988889 concluiu formatação, testes, relatório SaveTable, ABI C/Rust, Clippy e verificação do ícone com sucesso em Linux e Windows. A compilação cruzada Android arm64 desse workflow estava em execução ao registrar esta seção; não é contabilizada como aprovada até sua conclusão. O CI não é teste em dispositivo físico.

### Limites ainda abertos

Esta etapa liga os registradores FIFO e o latch host de IRQ 17/18 ao MMIO de GuestMemorySession, mas ainda não implementa PXI_InitFifo original nem liga automaticamente a tabela PxiCallbackTable aos símbolos C PXI_SetFifoRecvCallback/PXI_IsCallbackReady ou ao dispatcher OS. Não há responder ARM7 por tag, firmware ARM7, thread de CPU ARM7, fila de processamento assíncrona, nem atualização de OSSystemWork.pxiHandleChecker compartilhado. O serviço PxiArm7StartupPeer ainda trata apenas o handshake IPCSYNC.

As requisições de IRQ são testadas no latch pendente; ainda não há uma fixture que registre o handler Nitro PXI original e prove sua execução por toda a cadeia original do dispatcher. A janela MMIO continua disponível pelas APIs Rust da GuestMemorySession; loads/stores C voláteis do código Platinum ainda não são redirecionados automaticamente para ela.

Esta seção atualiza os limites FIFO/IRQ registrados anteriormente em 18.13 e 18.14, mas não altera a conclusão de que OS_InitLock, OS_Init, InitSystem e NitroMain ainda não estão integrados em um caminho de boot executável.


## 18.16 Tabela de callbacks PXI por endpoint e despacho limitado

### Referências consultadas

A revisão Eidos `main` consultada nesta etapa é `5a0ea3f9ba0b20afb08a9e762999dbb31b58fc45` (commit de 06/12/2026 às 10:09:05 UTC). Foram revisitados `sdk/pxi.c`, `sdk/pxi.h`, `sdk/os_irq.c` e `docs/runtime.md`. O comportamento de referência é: callbacks registrados por tag; mensagem de tag zero reservada e ignorada; callback executado no handler de recepção; ausência de callback numa mensagem normal causa resposta com ERR; mensagem já marcada como erro e sem callback é descartada. O handler percorre a FIFO de recepção até ficar vazia. A solicitação IRQ é apenas latched; a entrega do handler pertence ao dispatcher e à fronteira segura do runtime.

No NitroSDK fixado em `eaae40f199c0a8827947afbc33227b6ba2f9d45c`, foram conferidos `libraries/pxi/src/pxi_fifo.c` e `include/nitro/pxi/common/fifo.h`. `PXI_SetFifoRecvCallback` atualiza a tabela e o bit correspondente em `OSSystemWork.pxiHandleChecker[PXI_PROC_ARM]`; `PXI_IsCallbackReady` lê esse bit. `PXIi_HandlerRecvFifoNotEmpty` drena as mensagens e aplica as regras descritas acima.

Fontes: [Eidos pxi.c](https://github.com/Project-Holon/eidos/blob/5a0ea3f9ba0b20afb08a9e762999dbb31b58fc45/sdk/pxi.c), [Eidos pxi.h](https://github.com/Project-Holon/eidos/blob/5a0ea3f9ba0b20afb08a9e762999dbb31b58fc45/sdk/pxi.h), [Eidos os_irq.c](https://github.com/Project-Holon/eidos/blob/5a0ea3f9ba0b20afb08a9e762999dbb31b58fc45/sdk/os_irq.c), [Eidos runtime](https://github.com/Project-Holon/eidos/blob/5a0ea3f9ba0b20afb08a9e762999dbb31b58fc45/docs/runtime.md), [NitroSDK pxi_fifo.c](https://github.com/ntrtwl/NitroSDK/blob/eaae40f199c0a8827947afbc33227b6ba2f9d45c/libraries/pxi/src/pxi_fifo.c) e [NitroSDK fifo.h](https://github.com/ntrtwl/NitroSDK/blob/eaae40f199c0a8827947afbc33227b6ba2f9d45c/include/nitro/pxi/common/fifo.h).

### Implementação própria do Arkeon

- `PxiCallbackTable::callback_for` devolve uma cópia do function pointer associado a uma tag válida, evitando que a invocação dependa da vida do lock da tabela.
- `GuestMemorySession` mantém duas tabelas independentes, uma por endpoint, e oferece `set_pxi_receive_callback`, `pxi_is_callback_ready` e `pxi_callback_ready_mask`. A prontidão é derivada da tabela host atual.
- `dispatch_one_pxi_message` remove uma mensagem da FIFO sob o lock de transporte, consulta a tabela sob seu lock e libera ambos antes de executar o callback. Assim, um callback não é chamado de dentro de uma operação MMIO nem enquanto o transporte/tabela está bloqueado.
- `dispatch_pending_pxi_messages` drena até 16 mensagens por chamada — o limite físico da FIFO — e para ao encontrar a fila vazia. O limite evita que callback que reenvia mensagens monopolize indefinidamente o ponto de serviço.
- Tag zero é ignorada. Callback registrado recebe tag, payload e flag de erro. Uma mensagem sem callback e sem erro recebe resposta com a mesma tag/payload e bit ERR ligado; uma mensagem sem callback que já contém ERR é descartada sem criar resposta recursiva.
- O envio da resposta ARM7→ARM9 solicita IRQ 18 por meio do latch host quando o endpoint ARM9 tem receive-not-empty habilitado. A chamada de despacho em si não finge que o handler original já foi executado.

### Fixtures e validação

As novas fixtures em `crates/engine/src/guest_memory.rs` exercitam: tabelas isoladas por endpoint; registro, remoção e prontidão de callbacks; invocação com os três argumentos corretos; tag zero reservada; drenagem múltipla; estado de FIFO vazia; resposta de erro para mensagem sem callback; descarte de uma resposta já marcada com erro. As fixtures são sintéticas e não dependem de ROM, firmware ou conteúdo proprietário.

O workflow do commit de código formatado `27fb12f723c6ea92ca66f3c8f86c0b3184ba661c0f9171796b5426122a2934f8` é [47643291460](https://github.com/CarlosCosta07-s/Arkeon/actions/runs/47643291460): Linux concluiu formatação, testes, relatório SaveTable, ABI C/Rust, Clippy e verificação do ícone com sucesso; no último estado consultado, Windows já havia concluído testes, relatório SaveTable e ABI C/Rust com sucesso, mas Clippy e verificação do ícone ainda estavam em execução. O workflow mais novo, acionado pelo registro de referências, também estava em execução. Portanto, não se marca aqui a validação multiplataforma completa até todos os jobs relevantes terminarem. CI não equivale a teste em dispositivo Android físico.

### Limites obrigatórios

Esta etapa integra tabelas de callbacks e uma API Rust explícita de despacho na sessão; ela **não** conecta ainda os símbolos C `PXI_SetFifoRecvCallback` e `PXI_IsCallbackReady`, nem executa automaticamente `PXIi_HandlerRecvFifoNotEmpty` a partir do latch IRQ 18/dispatcher OS. O ready mask ainda não é publicado em um único backing guest compartilhado de `OSSystemWork.pxiHandleChecker`; `PXI_InitFifo` continua fora do caminho original de boot. O host precisa chamar explicitamente `dispatch_pending_pxi_messages` no ponto de serviço apropriado.

Também não há responders PXI ARM7 por tag, execução de firmware/código ARM7, nem a cadeia completa de IRQ do código original de Platinum. Loads/stores C voláteis do jogo ainda não são redirecionados automaticamente para a janela MMIO de `GuestMemorySession`. Assim, as fixtures comprovam o contrato do serviço Rust e não uma inicialização original NitroMain, uma comunicação real com firmware, nem boot jogável. `OS_InitLock`, `OS_Init`, `InitSystem` e `NitroMain` permanecem sem integração completa ao caminho executável.


## 18.17 Serviço PXI ARM9 na fronteira IRQ18 do GameRuntime

### Referência comportamental e ponto de serviço

A referência Eidos continua fixada no commit `5a0ea3f9ba0b20afb08a9e762999dbb31b58fc45`: `sdk/pxi.c`, `sdk/pxi.h`, `sdk/os_irq.c` e `docs/runtime.md`. O handler de recepção é acionado pelo dispatcher após o retorno do halt hook; a escrita no FIFO apenas atualiza o periférico e solicita IF. O contrato NitroSDK continua ancorado em `eaae40f199c0a8827947afbc33227b6ba2f9d45c`, `libraries/pxi/src/pxi_fifo.c` e `include/nitro/pxi/common/fifo.h`.

No Arkeon, `IdleFramePump` já chama `GameRuntime::dispatch_pending_platform_irqs` depois que o halt hook retorna. Esse método é, portanto, o ponto de integração correto para o serviço host: a entrega do IRQ18 acontece na fronteira normal do runtime, antes de sinalizar a fila de espera de IRQ.

### Implementação desta etapa

- `GuestMemorySession` passou a manter o transporte e as tabelas de callback em backings `Arc<Mutex<_>>` e disponibiliza `pxi_receive_service()`, um handle clonável que compartilha apenas esses recursos. Não há ponteiros crus nem dependência do tempo de vida da struct original da sessão.
- `GameRuntime::install_pxi_receive_service` associa esse handle ao runtime; `remove_pxi_receive_service` retira o serviço e devolve o handle anterior.
- Quando `dispatch_pending_platform_irqs` efetivamente recebe IRQ 18, o GameRuntime consulta a entrada correspondente de `OS_IRQTable`. Se ela continua no handler vazio padrão, o adaptador host drena a FIFO ARM9 com limite de 16 mensagens antes de sinalizar os waiters. Se um handler C/Nitro diferente já foi registrado, o fallback não é executado, preservando a precedência e evitando consumir a mesma FIFO duas vezes.
- O serviço é clonado para fora do lock do GameRuntime antes de chamar callbacks. Os locks do transporte e da tabela também são liberados antes de invocá-los. Falhas do serviço são contadas por `pxi_irq_service_error_count`.
- `PxiReceiveService::dispatch_pending` reconhece um erro sticky numa tentativa e continua o loop limitado; fila vazia encerra o handler.

A fixture `game_runtime_dispatches_pxi_receive_at_irq18_safe_point` valida a cadeia: ARM7 escreve uma mensagem, a sessão ARM9 solicita IRQ18, GameRuntime toma o IF no dispatcher, a callback de tag 13 é chamada com payload/flag corretos, e a requisição pendente é limpa. A fixture `registered_c_irq18_handler_takes_precedence_over_host_pxi_fallback` registra um handler C não padrão, confirma que ele é chamado uma única vez, que o fallback Rust não executa a callback e que a mensagem permanece disponível para o handler C consumir. As fixtures de 18.16 continuam validando as regras de tag/resposta e o isolamento das tabelas.

### OSSystemWork e endereços guest

O backing PXI agora compartilha o mesmo objeto `Arc<OsSystemWork>` pertencente à `GuestMemorySession`. Ao registrar ou remover um callback Rust, o serviço atualiza somente o bit da tag correspondente em `pxiHandleChecker`, preservando os bits das demais tags e o estado do outro endpoint. `pxi_is_callback_ready` e `pxi_callback_ready_mask` leem a palavra atômica desse backing, não uma cópia separada da tabela de callbacks.

As duas palavras são interceptadas no MMIO guest como acessos alinhados de 32 bits:
- ARM9/main: `0x027FFF88` = `HW_MAIN_MEM_SYSTEM_ADDRESS + 0x388`
- ARM7/sub: `0x027FFF8C` = `HW_MAIN_MEM_SYSTEM_ADDRESS + 0x38C`

Leituras de ARM9 e ARM7 observam o mesmo backing; uma escrita guest a qualquer palavra altera o estado lido pelo outro endpoint. A fixture `session_maps_both_os_system_work_pxi_callback_checker_words` cobre publicação por registro, remoção, observação cruzada e rejeição de acesso parcial de 16 bits. O probe existente C/Rust continua medindo o tamanho 0x400, alinhamento e offset 0x388 da estrutura completa.

A escolha do endereço segue o mapa físico NitroSDK/Platinum: `HW_MAIN_MEM = 0x02000000`, `HW_MAIN_MEM_EX_SIZE = 0x00800000` e `HW_MAIN_MEM_SYSTEM = HW_MAIN_MEM + 0x007FFC00 = 0x027FFC00`. Eidos usa `0x02FFFF88` como endereço do seu port para o campo equivalente; Arkeon não copia esse alias. Ele mantém o comportamento Eidos, mas calcula o endereço guest a partir do mapa NitroSDK fixado, resultando em `0x027FFF88` e `0x027FFF8C`.

Referências adicionais: NitroSDK fixado em `eaae40f199c0a8827947afbc33227b6ba2f9d45c`, `include/nitro/hw/ARM9/mmap_global.h`, `include/nitro/hw/common/mmap_shared.h` e `include/nitro/os/common/systemWork.h`; Eidos fixado em `5a0ea3f9ba0b20afb08a9e762999dbb31b58fc45`, `sdk/pxi.h`.

### Validação observada

O workflow do commit `52d1393a2fb3b331ea3aae7191ab614b3c4e024d23af958d99b7a033156b3ef4` é [47645493664](https://github.com/CarlosCosta07-s/Arkeon/actions/runs/47645493664). Linux e Windows concluíram formatação, `cargo test --workspace --all-targets`, relatório SaveTable, ABI C/Rust, Clippy e verificação do ícone com sucesso. O job Android arm64 também concluiu com sucesso a configuração NDK/target e o cross-compile de runtime e crates de compatibilidade C/Rust. Isso confirma compilação cruzada, não execução em dispositivo Android físico.

### Limites ainda abertos

Esta etapa integra o checker Rust a um backing `OsSystemWork` compartilhado na sessão e intercepta somente as duas palavras `pxiHandleChecker`; não mapeia ainda todos os 0x400 bytes de `OSSystemWork` como uma região genérica nem redireciona os loads/stores C voláteis originais para ela. Os símbolos C `PXI_SetFifoRecvCallback` e `PXI_IsCallbackReady` ainda não foram exportados/ligados à sessão, e `PXI_InitFifo`/handler Nitro C original continuam fora do caminho executável do jogo. O fallback host IRQ18 processa apenas o endpoint ARM9 quando a tabela de IRQ não tem handler Nitro C registrado. Não há serviço automático ARM7 por tag, firmware/responders ARM7, nem a cadeia PXI original integrada a `NitroMain`. Assim, os testes validam o contrato do serviço Rust, o checker guest e o dispatcher host após halt, não o boot completo nem gameplay real.


## 18.18 Peer cooperativo para OS_InitLock (06/12/2026)

### Referências e comportamento esperado

A referência comportamental Eidos permanece no commit `5a0ea3f9ba0b20afb08a9e762999dbb31b58fc45`; seu boot executa NitroMain com um peer ARM7 host e mantém o avanço de eventos no idle/halt. Para os detalhes específicos do handshake, a implementação segue os contratos de `OS_InitLock` do NitroSDK fixado em `eaae40f199c0a8827947afbc33227b6ba2f9d45c`, já auditados em `os_lock.rs`, `os_system_work.rs` e `mi_exmemcnt.rs`. Eidos orienta o comportamento do host; os IDs, a ordem de lock e os campos MP/CP vêm do SDK de Platinum.

### Implementação

- `run_host_os_init_lock_peer_pair` intercala passos limitados de `OsArm9LockInit` e `OsArm7LockInit` contra o mesmo `OsSystemWork`.
- O adaptador `MiExMemcntRegister` executa as transferências de propriedade de CARD e CARTRIDGE para ARM7, preservando os demais bits do registrador.
- O chamador define o orçamento de passos. Um orçamento esgotado retorna `OsInitLockPairError::StepLimitExceeded`; falhas do lado ARM9 preservam a causa. A execução concluída informa quantos passos cooperativos foram usados.
- A API foi exportada pelo crate `arkeon-ds-services` e ligada a `GuestMemorySession::initialize_os_lock_pair_with_host_peer`. A sessão usa o seu próprio `Arc<OsSystemWork>` e o mesmo `MiExMemcntRegister` que atende os acessos MMIO guest. Uma tentativa é permitida por sessão; sucesso fica observável e falhas não deixam repetir parcialmente o handshake.

Este é um peer host focado no handshake Nitro `OS_InitLock`. Não executa firmware ARM7, não exporta o símbolo C global `OS_InitLock`, não inicializa os periféricos completos do ARM7 e ainda não é chamado por `NitroMain`. Portanto, fecha uma primitiva reutilizável da fase inicial; não significa que `OS_Init`, `InitSystem` ou o boot visual estejam integrados.

### Validação observada

A primeira CI da conexão com `GuestMemorySession` foi interrompida pela verificação de formatação. Após ajustar os arquivos, a CI do commit `55dbbd17ce31ac912f51f760d1cf50fef5fea728d54f65e6aac6109ec137ae3b` passou integralmente: [run 2471](https://github.com/CarlosCosta07-s/Arkeon/actions/runs/47664578147). Linux e Windows concluíram formatação, testes, auditoria SaveTable, ABI C/Rust, Clippy e verificação do ícone; Android arm64 concluiu a compilação cruzada dos crates cobertos. A revisão posterior `4d675d7d82bc5c82316362124b5ce5a5767e6dd9605c666bee1c1b69eee2bc57` só ajusta a documentação do método. Nenhum teste foi executado manualmente nesta etapa.


## 18.19 Composição da fundação OS antes de InitSystem (06/12/2026)

### Referência comportamental

A referência Eidos foi revisada no commit `5a0ea3f9ba0b20afb08a9e762999dbb31b58fc45`, em especial `docs/boot.md` e `docs/runtime.md`: o boot executa as rotinas do jogo dentro do modelo de scheduler/idle do host e informa a última etapa alcançada. Arkeon segue essa expectativa de preparar serviços reais antes de tentar NitroMain; não reutiliza o código do port.

O contrato de arena vem do NitroSDK de Platinum. A documentação do SDK especifica que `OS_InitArena` é one-shot e também é chamado por `OS_Init`; a implementação host deve, portanto, detectar se a arena já foi inicializada antes de repetir a operação. A composição aqui é uma fundação host explícita, não uma reimplementação completa de `OS_Init`.

### Implementação

- Novo módulo `arkeon-engine::platinum_os_init` verifica que o loader configurou a Main Arena derivada da imagem.
- Se ainda não inicializada, chama a ABI C própria `OS_InitArena`; então verifica novamente o estado do backing.
- Em seguida, executa o handshake `OS_InitLock` cooperativo uma vez na `GuestMemorySession`, compartilhando o `OSSystemWork` e o `MI_EXMEMCNT` dessa sessão.
- O relatório separa a inicialização da arena do número de passos do handshake. Falhas de configuração, rejeição do backing e erros/limite do handshake permanecem distinguíveis.

A composição cobre somente a arena Main host representada pelo serviço atual e o protocolo de locks. Não configura todas as arenas Nitro, MMIO genérico de `OSSystemWork`, IRQ, threads, VRAM, FS, hardware, nem chama o `OS_Init` original. `InitSystem`, `NitroMain` e a primeira tela de Platinum continuam pendentes.

### Validação

A CI da alteração de código passou integralmente: [run 2475](https://github.com/CarlosCosta07-s/Arkeon/actions/runs/47665401070). Linux e Windows concluíram formatação, testes, ABI C/Rust, Clippy e verificação do ícone; Android arm64 concluiu a compilação cruzada dos crates cobertos.


## 18.20 Espelhamento guest das máscaras e lock words Nitro (06/12/2026)

### Referência e contrato

A referência de comportamento do host continua sendo Eidos no commit `5a0ea3f9ba0b20afb08a9e762999dbb31b58fc45`, especialmente o mapa de memória compartilhada e o princípio de que o estado observado pelo jogo deve ser o estado usado pelos serviços do host. Arkeon implementa esse vínculo por faixa e campos Nitro, sem copiar o mapeamento de endereços do Eidos.

Os offsets e a ordem dos sete lock words vêm do `OSSystemWork` medido contra o NitroSDK fixado e o layout Platinum: flags ARM9/ARM7 em `0x027FFFB0–0x027FFFC0`; lock words de `0x027FFFC0` até `0x027FFFF8`. A faixa cobre VRAM C/D, WRAM 0/1, CARD, CARTRIDGE e INIT.

### Implementação

- `OsSystemWork::read_guest_lock_storage` e `write_guest_lock_storage` expõem os dois mapas de IDs e os sete lock words no mesmo backing atômico utilizado pelo serviço host.
- `OsLockWord` recebe acessos guest little-endian alinhados de 1, 2 ou 4 bytes nos campos `lockFlag`, `ownerID` e `extension`.
- `GuestMemorySession` encaminha leituras e escritas dessa faixa para o backing, incluindo validação de faixa, largura e alinhamento. Acessos parciais ou não suportados retornam erro em vez de cair em uma cópia desconectada.
- Os outros bytes de `OSSystemWork` ainda não formam uma região genérica; os dois words de callback PXI continuam no adaptador específico já documentado.

Esta etapa liga a memória guest aos serviços de lock e cobre os dados usados pelo handshake em um único backing. Ela não instala o código ARM9 original de `OS_InitLock`, não implementa o acesso C volatile direto nem conclui a inicialização NitroMain. O boot de Platinum segue incompleto.

### Validação

A CI final passou no commit `1dc57f84f926e48a0af42d511aff45a8691c583749da11c070bef35759646431`: [run 2490](https://github.com/CarlosCosta07-s/Arkeon/actions/runs/47667348732). Linux e Windows concluíram formatação, testes, ABI C/Rust, Clippy e verificação do ícone; Android arm64 concluiu a compilação cruzada. As execuções anteriores interrompidas por formatação/Clippy foram corrigidas antes desta validação.


## 18.21 Checker IRQ ARM9: ABI C do NitroSDK e binding por sessão (07/12/2026)

### Referência e contrato

O contrato foi conferido no NitroSDK fixado em `eaae40f199c0a8827947afbc33227b6ba2f9d45c`:

- `libraries/os/src/os_interrupt.c`: marcadores de topo/base, magic values, warning offset e ordem de prioridade de `OS_GetIrqStackStatus`.
- `include/nitro/os/common/thread.h`: valores ABI de `OSStackStatus` — `NO_ERROR=0`, `OVERFLOW=1`, `ABOUT_TO_OVERFLOW=2`, `UNDERFLOW=3`.
- `libraries/os/src/os_init.c`: o checker é chamado imediatamente depois de `OS_InitIrqTable` na sequência ARM9.

A referência Eidos foi consultada em `docs/boot.md`, commit `0fc02597aa50e4d868fe30a8c59fa0432fb8f9dc` (07/12/2026). Arkeon adota somente o princípio de separar código original compilado, mapa de memória guest e serviços host para dependências de CPU/hardware; não copia implementação ou assets do Eidos.

### Implementação

- `arkeon-engine::platinum_irq_stack_ffi` exporta os símbolos C `OS_SetIrqStackChecker`, `OS_SetIrqStackWarningOffset` e `OS_GetIrqStackStatus` nos nomes esperados pelo SDK.
- O binding usa uma pilha thread-local de sessões guest e um guarda que retém o borrow mutável da sessão, não pode ser enviado a outra thread e remove o vínculo em `Drop`. Não existe singleton global de cartucho.
- Os setters mantêm a ABI void do SDK. Falhas de serviço são contabilizadas no host; o getter retorna os valores Nitro 0–3 e usa `-1` como sentinel host para ausência de sessão ou falha de leitura.
- `GuestMemorySession::bind_platinum_irq_stack_c_api` e `with_platinum_irq_stack_c_api` delimitam a duração do vínculo.
- Uma fixture C em `crates/ffi-probe/src/platinum_irq_stack_abi_probe.c` chama os símbolos exportados; os testes Rust validam os status, os marcadores no DTCM e o comportamento sem sessão vinculada.
- O prefixo host de `initialize_platinum_os_init_foundation` agora chama `OS_SetIrqStackChecker` e `OS_GetIrqStackStatus` pelo binding C depois de `OS_InitIrqTable`, em vez de acessar diretamente as funções Rust do checker.

### Limites ainda abertos

O vínculo atual dura somente durante a chamada síncrona do prefixo de diagnóstico. A sessão de `--prepare-os-init` ainda é temporária; o runtime persistente precisa manter o mesmo backing DTCM ligado durante inicialização, callbacks e frames. Isto não executa o restante de `OS_Init` nem comprova `InitSystem`, `NitroMain`, tela inicial ou gameplay.

As próximas etapas após esta fronteira são a integração persistente da sessão e a implementação host de `OS_InitException`. `MI_Init` foi posteriormente integrado como etapa host pós-exceção e está documentado na seção 18.22; a sequência ainda não é chamada pelo prefixo anterior enquanto o tratamento de exceções não estiver implementado.

## 18.22 ABI host de `MI_Init` e registradores DMA ARM9 (08/12/2026)

### Referência e contrato

A implementação foi conferida contra a revisão NitroSDK fixada em `eaae40f199c0a8827947afbc33227b6ba2f9d45c`:

- `libraries/mi/src/mi_init.c`: em ARM9, `MI_Init` chama `MI_SetWramBank(MI_WRAM_ARM7_ALL)` e `MI_StopDma(0)`.
- `libraries/mi/src/mi_wram.c` e `include/nitro/hw/ARM9/ioreg_GX.h`: `MI_WRAM_ARM7_ALL` grava `0x03` no campo WRAMCNT em `0x04000247`.
- `libraries/mi/src/mi_dma.c`, `include/nitro/mi/dma.h` e `include/nitro/hw/ARM9/ioreg_MI.h`: `MI_StopDma(0)` limpa MODE (`0x38000000`), CM (`0x02000000`) e E (`0x80000000`) do DMA0CNT, mantendo os outros campos. No halfword superior de DMA0CNT, o mask equivalente é `0xBA00`, no endereço `0x040000BA`.

`MI_GetWramBank` no fonte NitroSDK fixado retorna `reg_GX_VRAMCNT_WRAM & MI_WRAM_ARM9_ALL`; como `MI_WRAM_ARM9_ALL` é a enumeração de valor zero, essa expressão sempre devolve zero. Arkeon usa a máscara física `0x03` dos dois bits WRAMCNT, corrigindo esse getter para que reflita os modos 0–3 que `MI_SetWramBank` grava.

### Implementação

- `arkeon-ds-services::dma::DsDmaRegisterFile` mantém a janela de estado dos registradores DMA por endpoint, sem compartilhar estado ARM9/ARM7.
- `GuestMemorySession` encaminha leituras e escritas MMIO da janela `0x040000B0..0x040000DF` para o backing correspondente. Acesso que ultrapassa os limites da janela é rejeitado.
- `arkeon-engine::mi_ffi` exporta `MI_SetWramBank`, `MI_GetWramBank` e `MI_Init`. O vínculo é thread-local, exclusivo por sessão e usa o mesmo MMIO guest que os demais serviços. `MI_Init` atribui WRAM ao ARM7 e então desabilita IRQ apenas durante `MI_StopDma(0)`, restaurando o estado anterior mesmo se o acesso MMIO falhar.
- `initialize_platinum_mi_after_exception` chama o símbolo C e verifica por readback WRAMCNT e DMA0CNT. Ela representa a etapa na posição do SDK: depois de `OS_InitException` e antes de `OS_InitVAlarm`.

### Testes e limites

Os testes cobrem armazenamento e limites da janela DMA, isolamento ARM9/ARM7, máscara exata de stop de DMA0, preservação dos demais bits de DMA0CNT, binding aninhado, falha sem sessão, modos WRAM 0–3 por `MI_SetWramBank`/`MI_GetWramBank` e a chamada dos três símbolos por fixture C.

**Limite obrigatório:** o backing atual não executa transferências DMA, não modela arbitragem/bloqueio de barramento e não conclui `MI_Init` dentro de uma sequência `OS_Init` end-to-end. A função `initialize_platinum_os_init_foundation` permanece intencionalmente limitada ao prefixo anterior. Não chamar a etapa MI antes de implementar `OS_InitException` no host. `NitroMain`, `InitSystem` e gameplay continuam não demonstrados.

## 18.23 Exclusividade VRAM Nitro e ABI OSi_* (08/12/2026)

### Referência e contrato

A revisão NitroSDK `1302d791946b31809527a343b2c5d84f1c85111d` foi usada para conferir `libraries/os/src/os_vramExclusive.c` e `include/nitro/os/ARM9/vramExclusive.h`.

- `OS_VRAM_BANK_ID_ALL` é `0x01FF`, cobrindo VRAM A–I.
- `OSi_InitVramExclusive` limpa o bitmap de exclusividade e os nove lock IDs.
- `OSi_TryLockVram` verifica primeiro todos os bancos ocupados pedidos; se algum pertence a outro lock ID, retorna falso sem adquirir qualquer banco adicional. Quando não há conflito, registra o lock ID nos bancos selecionados.
- `OSi_UnlockVram` só libera bancos selecionados cujo lock ID coincide com o proprietário atual.

### Implementação

- `arkeon-ds-services::vram_exclusive::DsVramExclusiveLocks` implementa o bitmap e os nove proprietários, com estado isolado por `GuestMemorySession`.
- `GuestMemorySession` mantém esse backing separado do conteúdo físico VRAM e dos registradores VRAMCNT.
- `arkeon-engine::vram_exclusive_ffi` exporta os nomes C originais `OSi_InitVramExclusive`, `OSi_TryLockVram` e `OSi_UnlockVram`; os bindings são locais à thread, aninháveis e vinculados à sessão.
- `initialize_platinum_vram_exclusive` chama a ABI C e verifica que todas as banks ficaram livres.
- A fixture C de `arkeon-ffi-probe` chama os três símbolos e verifica conflito de proprietário, reaquisição pelo mesmo ID e liberação seletiva.

### Limites e ordem de boot

No NitroSDK ARM9, `OSi_InitVramExclusive` vem imediatamente depois de `OS_InitVAlarm`. O prefixo de inicialização de VAlarm já foi portado e a sequência MI → VAlarm → exclusividade VRAM está composta em `initialize_platinum_post_exception_services` (seção 18.24). O agendador de callbacks por scanline/VCount real ainda não está implementado; por isso a sequência continua sendo um serviço pós-exceção independente, não o `OS_Init` completo.

Esta etapa não substitui os mapeamentos físicos VRAM, a arbitragem entre CPU/renderizador nem o scheduler de VAlarm. A inicialização do lock não prova o boot completo, `InitSystem`, `NitroMain` ou gameplay. A validação automatizada desta revisão está em andamento.
## 18.24 Prefixo VAlarm e sequência de serviços pós-exceção (08/12/2026)

### Referência e contrato

A revisão NitroSDK `1302d791946b31809527a343b2c5d84f1c85111d` foi usada para conferir `libraries/os/src/os_valarm.c`, `libraries/os/src/os_vramExclusive.c` e a ordem ARM9 de `libraries/os/src/os_init.c`.

`OS_InitVAlarm` faz a inicialização one-shot: marca VAlarm disponível, desabilita `OS_IE_V_COUNT` (bit 2), zera `OSi_VFrameCount` e `OSi_PreviousVCount`. `OS_IsVAlarmAvailable` devolve o estado de disponibilidade. `OSi_InitVramExclusive` é chamado em seguida na sequência Nitro. O host representa atualmente a disponibilidade e os dois contadores; a fila de `OSVAlarm` ainda não existe.

### Implementação

- `arkeon-ds-services::v_alarm::VAlarmInitState` guarda disponibilidade, frame count e último VCount por `GuestMemorySession`; não implementa ainda a fila/lista de alarmes.
- `arkeon-engine::v_alarm_ffi` exporta `OS_InitVAlarm` e `OS_IsVAlarmAvailable` por binding thread-local exclusivo à sessão. A primeira chamada inicializa os contadores e desabilita IRQ V_COUNT; chamadas seguintes são no-op, como no SDK.
- `OS_IE_V_COUNT` usa a posição do registrador ARM9 Nitro (`1 << 2`).
- A fixture C em `crates/ffi-probe/src/v_alarm_abi_probe.c` chama os símbolos Nitro e verifica disponibilidade, máscara IRQ e comportamento one-shot.
- `initialize_platinum_v_alarm` chama a ABI C e verifica estado e readback.
- `initialize_platinum_post_exception_services` compõe, na ordem Nitro, `initialize_platinum_mi_after_exception → initialize_platinum_v_alarm → initialize_platinum_vram_exclusive → initialize_platinum_os_thread_host`. A etapa de threads inicializa launcher/idle no scheduler host, valida IDs, prioridades e estados, e interrompe a sequência na primeira falha.

### Limites e pré-condições

A função composta exige que o chamador já tenha concluído `OS_InitException`; ela **não** simula nem substitui esse handler. Também não executa o `OS_Init` completo.

O prefixo de inicialização de VAlarm está implementado, mas a fila de `OSVAlarm`, criação/cancelamento de alarmes, comparação de scanlines, callbacks e avanço de `OSi_VFrameCount` a partir de eventos VCount reais ainda estão pendentes. `VBlankService` por frame não equivale ao VCount de cada linha. Não declarar VAlarm completo nem iniciar callbacks por scanline sem esse serviço.

O prefixo host `OS_InitThread`/`OS_IsThreadAvailable` também foi adicionado depois da exclusividade VRAM. Ele guarda o scheduler por sessão e verifica launcher ID 0 (prioridade 16, Running) e idle ID 1 (prioridade 32, Ready). Ainda não publica uma estrutura C `OSThreadInfo` nem `OSSystemWork.threadinfo_mainp`, não implementa os layouts C `OSThread`/`OSThreadQueue`, não cria o worker GDS nem inicia o idle pump por eventos reais.

Os testes cobrem a inicialização one-shot, desabilitação de V_COUNT, isolamento entre sessões, ABI C e a ordem MI → VAlarm → VRAM → OS_InitThread. A validação automatizada da revisão que contém a mudança de threads está em andamento no GitHub Actions. `OS_InitException`, VAlarm por scanline, ABI de threads de usuário, `OS_Sleep` temporizado, reset/cartão/PM e o runner persistente continuam pendentes; `InitSystem`, `NitroMain`, primeira tela e gameplay não foram demonstrados.
## 18.25 WRAM compartilhada física e atribuição por WRAMCNT (08/12/2026)

### Referência e contrato

A tabela de modos foi conferida no NitroSDK fixado `eaae40f199c0a8827947afbc33227b6ba2f9d45c`: `include/nitro/mi/wram.h`, `libraries/mi/src/mi_wram.c`, `include/nitro/hw/ARM9/mmap_global.h` e `include/nitro/hw/ARM9/ioreg_GX.h`. A janela guest de 32 KiB é `0x037F8000..0x03800000`; WRAMCNT fica em `0x04000247`.

- Mode 0 (`MI_WRAM_ARM9_ALL`): ARM9 vê os 32 KiB; ARM7 não tem essa janela mapeada.
- Mode 1 (`MI_WRAM_1616_1`): ARM9 vê a metade física superior de 16 KiB e ARM7 a inferior.
- Mode 2 (`MI_WRAM_1616_2`): ARM9 vê a metade física inferior e ARM7 a superior.
- Mode 3 (`MI_WRAM_ARM7_ALL`): ARM7 vê os 32 KiB; ARM9 não tem a janela mapeada.

Os dois modos divididos espelham a metade de 16 KiB na janela de 32 KiB de cada processador. A tabela também foi comparada com o mapeamento de `MapSharedWRAM` do melonDS no commit `7a2b31790f2d42010a21953e2d8762e9dbbf8f14`; esta foi uma verificação independente do comportamento, não código reutilizado.

### Implementação

- `arkeon-ds-services::wram_memory::DsSharedWram` mantém um único backing físico alinhado de 32 KiB e resolve cada acesso ARM9/ARM7 conforme os dois bits do WRAMCNT.
- `GuestMemorySession` encaminha leitura, escrita e resolução de ponteiros da janela `0x037F8000..0x03800000` para esse mesmo backing físico; os dois processadores não mantêm cópias divergentes.
- `MI_SetWramBank` e `MI_GetWramBank` foram exportadas pela ABI C e usam o WRAMCNT da própria sessão. A fixture C passa pelos quatro modos, consulta o modo atual e, em seguida, chama `MI_Init`.
- `OS_InitThread` e `OS_IsThreadAvailable` foram exportados com binding por sessão; launcher usa ID 0 e idle ID 1, deixando o ID 2 para a primeira thread de usuário. Após o `InitSystem`, o `GameRuntime` vincula temporariamente a identidade que possui o run-token às chamadas C síncronas posteriores.
- Acesso de leitura por uma CPU sem a WRAM retorna zero e escrita é descartada; em modos divididos, as regiões espelhadas usam a máscara de 16 KiB.
- `resolve_host_pointer` rejeita acessos que atravessam a descontinuidade do espelho e também deixa de resolver a janela do ARM9 depois que toda a WRAM é atribuída ao ARM7.
- O teste de `MI_Init` escreve um byte na WRAM via ARM9 antes da troca e comprova que, depois de `MI_Init`, ARM7 lê esse mesmo byte enquanto ARM9 deixa de enxergá-lo.

### Limites e validação

Esta etapa implementa a janela de Shared WRAM e sua mudança de proprietário, não todas as regiões de WRAM privada do ARM7, os buffers reservados do firmware, nem todo o mapa de memória DS. O backing de DMA continua sendo apenas o estado necessário para parar DMA0 no bootstrap; transferências DMA, arbitração e IRQ de conclusão ainda precisam de implementação.

Os testes da camada cobrem os quatro modos, divisão/inversão das metades, espelhamento e ponteiros contíguos; a integração de `MI_Init` cobre a transferência real de visibilidade entre ARM9 e ARM7. A CI do commit de código 7f746ecc70ac passou em Linux, Windows, SDL3/OpenGL e Android ARM64 no run 48145208671.
## 18.26 Prefixo host OS_InitThread e identidades launcher/idle (08/12/2026)

### Referência e contrato

A ordem ARM9 foi conferida em `libraries/os/src/os_init.c`, e o contrato de thread em `include/nitro/os/common/thread.h` e `libraries/os/src/os_thread.c` do NitroSDK fixado `eaae40f199c0a8827947afbc33227b6ba2f9d45c`. O `OS_InitThread` original é one-shot: inicializa `OSi_ThreadInfo`, associa a launcher ao ID 0 e prioridade 16, e cria a idle como a primeira thread adicional. A idle termina com ID 1, prioridade 32 e estado READY. `OS_IsThreadAvailable` consulta o estado de inicialização.

A revisão Platinum fixada `79f40c44924565dc1e88a498db9728f633dabe01` tem um callsite de thread de usuário em `lib/gds/src/ov61_0222D498.c`: `OS_CreateThread` seguido de `OS_WakeupThreadDirect`. O worker entra em `ov61_0222D040` e chama `OS_Sleep` por meio de `ov61_0222DB8C`; portanto, a ABI de criação também depende de sleep temporizado. A busca dessa revisão não encontrou outros callsites diretos de `OS_CreateThread`, `OS_SleepThread`, `OS_JoinThread` ou `OS_DestroyThread`.

A referência Eidos foi reconsultada no HEAD `279f67100a5cc5f2bccd255cd6f02e6a8a8ac4ce`, especialmente `docs/boot.md` e `docs/runtime.md`. Ela confirma o modelo de thread host por thread de jogo com um único run-token. Arkeon usa seu scheduler Rust próprio; nenhum código, estrutura ou implementação do Eidos foi copiado.

### Implementação

- `GuestMemorySession` guarda `Option<OsThreadHostRuntime>`; o runtime pertence à sessão/cartucho, não a um singleton global.
- `arkeon-engine::os_thread_ffi` exporta `OS_InitThread` e `OS_IsThreadAvailable` com binding thread-local, aninhável e fail-closed sem sessão ativa.
- `OS_InitThread` inicializa launcher/idle uma única vez. `OS_IsThreadAvailable` reflete a presença do runtime na sessão.
- `OsThreadScheduler` reserva ID 0 para launcher, ID 1 para idle e ID 2 para a próxima thread de usuário; `OsThreadHostRuntime::thread_count` e snapshots expõem o estado sem revelar o mutex.
- `initialize_platinum_os_thread_host` chama os símbolos pela ABI C e verifica IDs, prioridades e estados antes de retornar o relatório.
- A fixture C em `crates/ffi-probe/src/os_thread_abi_probe.c` verifica FALSE antes da inicialização, TRUE depois e comportamento one-shot.
- `initialize_platinum_post_exception_services` mantém a ordem `MI_Init → OS_InitVAlarm → OSi_InitVramExclusive → OS_InitThread`.

### Limites que permanecem

Este estágio inicializou launcher/idle host por sessão. A fatia C de scheduler agora também exporta `OS_Sleep` temporizado, `OS_YieldThread`, `OS_RescheduleThread`, `OS_DisableScheduler` e `OS_EnableScheduler`, com binding TLS e exigência de posse do run-token. Ainda faltam armazenamento de `OSThreadInfo` em endereço guest reservado, publicação de `OSSystemWork.thread_info_mainp`, ABI host-native C `OSThread`/`OSThreadQueue`, `OS_CreateThread`, `OS_WakeupThreadDirect`, `OS_ExitThread` e a associação do ponteiro C à identidade `OsThreadId`.

O idle host pump já possui um produtor de frame/VBlank e o incremento 18.27 conecta o dispatcher à flag C. O que ainda falta é ligar esse pump à sessão persistente que executa o `NitroMain` original. O `OS_InitThread` deste estágio não significa `OS_Init` completo, não executa `NitroMain` e não comprova uma primeira tela ou gameplay. A validação do commit de código `7f746ecc70ac` passou nos quatro jobs: Linux (formatação, testes, SaveTable, ABI C/Rust, Clippy e ícone), Windows (os mesmos checks), compilação SDL3/OpenGL e compilação cruzada do runtime/ABI Android ARM64. Execução: https://github.com/CarlosCosta07-s/Arkeon/actions/runs/48145208671. Isso valida o prefixo e os testes automatizados, não o boot de Platinum.

## 18.27 Fila IRQ C conectada ao idle pump (08/12/2026)

### Referência e contrato

A referência comportamental Eidos foi reconsultada na revisão `279f67100a5cc5f2bccd255cd6f02e6a8a8ac4ce`, especialmente `docs/boot.md`, `sdk/os_interrupt.c` e `sdk/os_thread.c`. O contrato preservado é: o idle executa o halt hook, o dispatcher toma as solicitações IF depois que o hook retorna, publica as flags esperadas por `OS_WaitIrq` e só então cede o run-token à thread acordada. Nenhum código de `aletheia` ou gameplay de Black/White foi incorporado.

### Implementação

- `GuestMemorySession` agora cria e mantém uma fila de espera host equivalente ao papel de `OSi_IrqThreadQueue` junto ao `OsThreadHostRuntime`, no estágio `OS_InitThread`. A estrutura C `OSThreadQueue` continua pendente; esta fila não se apresenta como sua ABI.
- `bind_os_thread_execution` associa a thread host à sua identidade Nitro e à fila persistente. O guarda deve permanecer vivo enquanto a thread executar código que chama `OS_WaitIrq` ou `OS_WaitVBlankIntr`.
- `GameRuntime::dispatch_pending_platform_irqs` agora publica a máscara efetivamente entregue na fila C usada por `OS_WaitIrq`, além de sinalizar os consumidores Rust. Quando a entrega ocorre dentro do retorno do halt hook, o acordar é deferred na thread idle; a troca de token ocorre quando o pump cede após o dispatcher.
- Falhas na publicação da flag C ou no handoff são contadas pelo diagnóstico `c_irq_check_flag_error_count`.
- Um teste de integração sintético executa a sequência launcher sleep → idle VBlank → dispatcher → publicação da flag C → retomada da launcher. Ele verifica um frame concluído, a flag observada e o retorno do run-token.

### Limites que permanecem

A fila resolve o caminho de espera/retomada IRQ, mas não implementa a ABI host-native C `OSThread`/`OSThreadQueue`, `OS_CreateThread`, `OS_WakeupThreadDirect` ou `OS_ExitThread`. `OS_Sleep` temporizado e yield/reagendamento já estão exportados pelo wrapper host. O worker GDS ainda não pode ser iniciado sem associação C `OSThread*`/`OsThreadId` e lifetime protegido da sessão. O runtime persistente ainda não executa `NitroMain`; não há boot visual ou gameplay demonstrados por esta etapa.


## 18.28 Worker host para threads de usuário do scheduler Nitro (09/12/2026)

### Referência e contrato

A revisão NitroSDK `eaae40f199c0a8827947afbc33227b6ba2f9d45c`, fixada por `subprojects/NitroSDK.wrap` na revisão Platinum `79f40c44924565dc1e88a498db9728f633dabe01`, foi consultada em `include/nitro/os/common/thread.h`. O contrato de `OS_CreateThread` é criar a thread em espera; a execução começa somente depois de `OS_WakeupThreadDirect`. A prioridade de usuário pertence ao intervalo 0–31.

### Implementação

- `OsThreadHostRuntime::spawn_user_task` agora cria uma identidade de usuário Sleeping e um worker host dedicado. O worker aguarda a seleção pelo scheduler, instala o binding TLS da sessão, executa a função e encerra a identidade Nitro ao retornar.
- `OsThreadHostTask::wake` expõe o wakeup explícito, enquanto `is_started`, `is_finished` e `join` permitem observar o ciclo de vida sem bloquear antes do estado Terminated.
- Panics na função de entrada são capturados para que a thread seja marcada como terminada e o run-token seja devolvido ao scheduler.
- Descartar um handle antes do wake remove somente uma identidade ainda Sleeping e nunca iniciada. Uma thread que já foi acordada ou começou não é abortada pelo Drop.
- Testes sintéticos cobrem início suspenso, wakeup, execução única, término, retorno do token, panic capturado e descarte antes do início.

### Limites que permanecem

Este é um worker host gerenciado, não a ABI C `OS_CreateThread`. O wire guest de `OSThread`, `OSThreadInfo`, `OSThreadQueue` e `OSContext` já foi medido e comparado entre C11 e Rust; a stack do host continua distinta do intervalo guest recebido pelo NitroSDK. `OS_Sleep` temporizado e as operações cooperativas de yield/reagendamento já possuem wrappers C. Ainda faltam `OS_CreateThread`, `OS_WakeupThreadDirect`, `OS_ExitThread`, o registro C host-native para `OSThread*`, publicação de `threadinfo_mainp` e vínculo GDS. Não ativar o worker GDS ainda. A integração não executa `NitroMain` nem prova boot visual/gameplay.


## 18.29 OS_Sleep temporizado e prefixo OS_InitAlarm (09/12/2026)

### Referência e comportamento Nitro

A revisão NitroSDK `eaae40f199c0a8827947afbc33227b6ba2f9d45c` foi conferida em `include/nitro/os/common/thread.h`, `include/nitro/os/common/tick.h`, `include/nitro/os/common/alarm.h`, `libraries/os/src/os_thread.c` e `libraries/os/src/os_alarm.c`.

O `OS_Sleep(msec)` ARM9 do SDK exige Tick, Alarm e Thread inicializados. Ele cria um `OSAlarm` local, converte o atraso com a fórmula inteira `((OS_SYSTEM_CLOCK / 1000) * (u64)msec) / 64`, arma o callback e suspende a thread. O callback limpa a referência ao thread e chama `OS_WakeupThreadDirect`. O laço de `OS_Sleep` volta a dormir se um wakeup externo ocorrer antes de o callback do alarme vencer. `OS_InitAlarm` também exige `OS_IsTickAvailable` e reserva o timer de alarme no hardware.

### Implementação host

- `os_tick::milliseconds_to_ds_ticks` reproduz a ordem inteira da macro `OS_MilliSecondsToTicks`, incluindo a divisão de `OS_SYSTEM_CLOCK` por 1000 antes da multiplicação.
- `OS_InitTick` agora preserva a origem monotônica após a primeira inicialização; chamadas repetidas são no-op, como no NitroSDK.
- A nova ABI `OS_InitAlarm` valida `OS_IsTickAvailable` e marca o prefixo host de alarme disponível. `OS_IsAlarmAvailable` expõe o estado em C.
- `OsThreadHostRuntime::sleep_current_for` suspende a identidade corrente, entrega o run-token a outra thread/idle e usa espera monotônica com prazo. Wakeup antecipado faz a thread suspender-se novamente até o deadline. No vencimento, a thread é acordada pelo scheduler e só retorna quando readquire o token.
- `OS_Sleep(u32)` exige Tick, Alarm e binding Nitro da thread atual. O atraso é convertido para ticks e para a duração host correspondente; chamadas sem as pré-condições são contabilizadas e falham de modo fechado.
- A fixture C agora chama `OS_InitTick`, `OS_InitAlarm`, consulta as disponibilidades e executa `OS_Sleep`, verificando a fronteira C/Rust real.
- Testes adicionais cobrem fórmula de conversão, prazo, wakeup antecipado, retomada do token, pré-condições e inicialização one-shot do tick.

### Limites explícitos

Esta é uma implementação host de `OS_Sleep` e do prefixo de disponibilidade de Alarm, não a implementação geral do serviço Nitro Alarm. Ainda não existem o layout guest `OSAlarm`, `OS_CreateAlarm`, `OS_SetAlarm`, `OS_SetPeriodicAlarm`, cancelamento/tag, fila de alarmes C, reserva Timer 2, IRQ do timer nem despacho de callbacks C arbitrários. O prazo temporizado do sleep é gerido pelo relógio monotônico e pela Condvar do scheduler, não por registradores DS. Não declarar o subsistema Alarm completo.

Também continuam pendentes o armazenamento/publicação guest de `OSThreadInfo`, a ABI host-native C `OSThread`/`OSThreadQueue`, `OS_CreateThread`, `OS_WakeupThreadDirect`, `OS_ExitThread`, vínculo do ponteiro C à identidade host, stack guest e integração GDS. `OS_Sleep` existe como espera host cooperativa, não como callback da fila de alarmes Nitro. Esta etapa não inicia o worker GDS, não executa `NitroMain` e não comprova boot visual ou gameplay.


## 18.30 Backing explícito de 4 MiB para Main RAM ARM9 (09/12/2026)

### Referência e intervalo

A revisão NitroSDK `eaae40f199c0a8827947afbc33227b6ba2f9d45c`, fixada em `subprojects/NitroSDK.wrap` da revisão Platinum `79f40c44924565dc1e88a498db9728f633dabe01`, define em `include/nitro/hw/ARM9/mmap_global.h`:

- `HW_MAIN_MEM = 0x02000000`;
- `HW_MAIN_MEM_SIZE = 0x00400000`;
- `HW_MAIN_MEM_END = 0x02400000`;
- `HW_MAIN_MEM_EX_SIZE = 0x00800000`.

O perfil Platinum `SDK_4M/SDK_TS` mantém `PLATINUM_ARM9_MAIN_REGION_SIZE = 0x003E0000` e `PLATINUM_ARM9_MAIN_ARENA_HI = 0x023E0000`. Isso é o limite superior da arena Main, não o tamanho físico total da janela. O backing recém-adicionado cobre a janela física de 4 MiB; a faixa de 128 KiB que fica acima de Main-arena high continua fora da arena de alocação do jogo. O bloco OSSystemWork em `0x027FFC00` permanece um serviço especial e não se sobrepõe a Main RAM.

### Implementação

- `GuestMemorySession::allocate_arm9_main_ram` aloca, explicitamente e uma única vez por mapa, a janela física `0x02000000..0x02400000` no mapa ARM9 da sessão.
- `PlatinumSdkTsMainArenaLayout::materialize_backing` agora cria um backing de 4 MiB zerado, copia a imagem ARM9 estática até `auto_load_start`, aplica somente as entradas copy/autoload cujo destino pertence à arena Main e mantém BSS zerado. A faixa física reservada `0x023E0000..0x02400000` não recebe dados do jogo.
- Destinos fora da arena, sobreposições com imagem/BSS/seções e payloads fora da imagem expandida são rejeitados. Overlays não são pré-carregados por esta operação; permanecem sob demanda.
- `NitroFs::prepare_platinum_bootstrap_memory` devolve agora os dois backings materializados a partir da mesma imagem ARM9: Main RAM e DTCM.
- `PlatinumMainArenaPreparation::install_arm9_memory_backings` escreve o backing inicial real em Main RAM e o autoload em DTCM; a transação preserva rollback caso um dos mapeamentos falhe.
- O backing é instalado apenas por chamada explícita e passa pelos limites total e por-região do `GuestMemorySession::new`; sessões de teste e leitores de metadados não reservam 4 MiB automaticamente.
- Leitura, escrita e resolução de ponteiro usam o mesmo `GuestMemoryMap` da sessão. Sobreposições com regiões previamente mapeadas são rejeitadas sem substituir o backing antigo.
- Testes sintéticos cobrem bytes iniciais/finais, leitura e escrita, isolamento entre duas sessões, limite por-região, limite total e colisões de intervalos.

### Limites e próximos passos

Este incremento fornece o backing físico da Main RAM ARM9; não reserva automaticamente o intervalo da arena Platinum, não carrega imagem ARM9/overlays e não implementa MainEx de 8 MiB. O valor de `SDK_MAIN_ARENA_LO` continua dependendo de metadados/link map resolvidos do build completo, e não deve ser inferido do endereço de load da ROM. Ainda não há alocador de arena/heap completo nem OS exception vectors.

A RAM agora recebe a imagem estática inicial e as seções copy/autoload destinadas à arena Main. Ainda não são copiados overlays, não há carregamento dinâmico de overlays nem inicialização da Main Arena. Nenhum endereço para `OSSystemWork.threadinfo_mainp` foi publicado por esta etapa: primeiro é necessário compor o mapa final e escolher um endereço realmente reservado para a estrutura, sem colidir com imagem, overlays, heap ou stacks. A alteração não implementa a ABI C `OSThread`, `OS_CreateThread`, GDS worker ou `NitroMain`, e não comprova boot visual ou gameplay.


## 18.31 Instalação transacional de Main RAM e DTCM ARM9 (09/12/2026)

### Implementação

- `PlatinumMainArenaPreparation::install_arm9_memory_backings` compõe, antes de `OS_Init`, a reserva explícita da janela física de Main RAM de 4 MiB com a instalação do backing DTCM derivado das seções autoload ARM9.
- O método retorna `PlatinumArm9MemoryBackings`, com os IDs separados das duas regiões guest. A Main RAM é criada zerada; os bytes de imagem/overlays ainda precisam ser copiados pelo loader.
- A Main RAM é reservada primeiro. Se a instalação DTCM falhar, a região Main RAM criada pela operação é removida. Se a reversão falhar, `MainRamRollback` preserva tanto o erro de instalação quanto o erro de rollback.
- `install_dtcm` isolado continua disponível para fluxos que já alocaram Main RAM.
- Testes sintéticos cobrem a instalação conjunta, os bytes iniciais do backing DTCM, rollback após colisão com uma região DTCM preexistente e rejeição de backing DTCM de tamanho incorreto sem deixar Main RAM mapeada.

### Limites

A composição materializa armazenamento, mas não carrega ainda a imagem ARM9 nem os overlays para a Main RAM, não inicializa a Main Arena, não preenche `OSSystemWork.threadinfo_mainp` e não implementa MainEx. O consumidor ainda precisa instalar essas regiões antes de chamar `OS_Init`; esta etapa não executa `InitSystem` ou `NitroMain` e não comprova boot visual ou gameplay.


## 18.32 Integração dos backings ARM9 ao diagnóstico de bootstrap (09/12/2026)

### Referência de comportamento

A referência principal Eidos foi reconsultada em `Project-Holon/eidos`, HEAD `279f67100a5cc5f2bccd255cd6f02e6a8a8ac4ce`, especialmente `docs/boot.md` e `docs/runtime.md`. O comportamento relevante é manter um único espaço de endereçamento DS associado à sessão do jogo e executar o fluxo de inicialização original, com NitroMain e o scheduler do jogo; um driver de demonstração ou callback de frame não substitui esse caminho. O Arkeon usa isso como referência de integração, sem copiar código ou estruturas do Eidos.

### Implementação no Arkeon

- A preparação ARM9 produz o backing físico de 4 MiB de Main RAM com a imagem estática e as seções copy/autoload destinadas à arena Main, e o backing separado de DTCM com suas seções autoload. BSS permanece zerado; a faixa física reservada acima de Main Arena high permanece zerada; overlays continuam fora desta materialização.
- O aplicativo agora dimensiona uma `GuestMemorySession` para Main RAM + DTCM, permitindo uma região de até 4 MiB e orçamento total para ambas.
- Os comandos `--prepare-main-arena` e `--prepare-os-init` usam `PlatinumMainArenaPreparation::install_arm9_memory_backings`, instalando as duas regiões no mesmo mapa guest. A instalação continua transacional: falha ao instalar DTCM provoca rollback da Main RAM criada pela operação.
- `--prepare-main-arena` lê as extremidades de Main RAM e DTCM depois da instalação e reporta os identificadores distintos das regiões.
- `--prepare-os-init` executa o prefixo host de OS_Init sobre a mesma sessão que contém os dois backings, em vez de configurar a Main Arena e mapear somente DTCM.

### Limites e verificação

A sessão criada pelos comandos de diagnóstico ainda é local e de curta duração; ela não é um proprietário persistente do ciclo de vida de uma partida. O prefixo executado por `initialize_platinum_os_init_foundation` não equivale a toda a função NitroSDK `OS_Init`. ABI C completa de threads, estruturas guest de thread/contexto, exceções, serviços de alarme/IRQ/VBlank restantes, overlays dinâmicos, `InitSystem`, `NitroMain` e primeiro frame real continuam pendentes. Portanto, esta integração não comprova boot visual nem gameplay.

Os testes de `platinum_bootstrap` já cobrem instalação conjunta, leitura de bytes das duas regiões e rollback quando DTCM falha. A revisão do aplicativo também mantém probes de leitura nas duas extremidades de ambas as regiões. A validação final multiplataforma deste incremento deve ser confirmada pela CI da revisão publicada; testes sintéticos não substituem a execução de Platinum com os dados locais do usuário.

### Próximo passo obrigatório

Criar o proprietário de sessão persistente usado pelo aplicativo/runtime real, manter o mesmo `GuestMemorySession` desde a preparação do cartucho até o encerramento do jogo e ligar nele a execução das unidades C autorizadas de Platinum: `OS_Init` → `InitSystem` → `NitroMain`. O scheduler e o evento VBlank devem servir a esse fluxo original, sem um segundo loop de gameplay controlado pelo host.


## 18.33 Proprietário de sessão guest ARM9 para o runtime (09/12/2026)

### Implementação

- `PlatinumMainArenaPreparation::install_into_guest_session` consome a preparação e retorna `PlatinumArm9GuestSession`, que mantém um único `GuestMemorySession` com Main RAM e DTCM instaladas.
- O engine centraliza os limites da sessão: orçamento total igual à janela física Main RAM + DTCM, com limite individual de região igual aos 4 MiB de Main RAM. O teste de instalação conjunta usa o mesmo construtor.
- O proprietário retém os handles das duas regiões, os layouts medidos, o alinhamento e o orçamento de boot. Os vetores temporários da preparação são descartados depois da cópia para o mapa guest; não ficam duplicados durante a sessão.
- `memory()` e `memory_mut()` expõem o mesmo mapa para probes, serviços Nitro e futuras chamadas do código original. `backings()` preserva os IDs distintos de Main RAM e DTCM.
- Os comandos de diagnóstico usam agora esse proprietário, em vez de montar a sessão manualmente no aplicativo.

### Limite atual

O objeto tem o ciclo de vida necessário para ser guardado pelo runtime, mas os comandos CLI ainda o mantêm somente durante a operação de diagnóstico e encerram o processo em seguida. `GameRuntime` ainda não é o proprietário dessa sessão, e nenhuma unidade `NitroMain` é chamada por ela. Portanto, a API estabelece a fronteira de ownership, mas não significa que o runtime real do jogo esteja conectado ou persistindo entre frames.

A referência Eidos consultada permanece no HEAD `279f67100a5cc5f2bccd255cd6f02e6a8a8ac4ce`, em `docs/boot.md` e `docs/runtime.md`: o boot real mantém um espaço de endereçamento e um scheduler de jogo, e deixa o NitroMain original conduzir a inicialização e o loop. A próxima integração do Arkeon deve armazenar `PlatinumArm9GuestSession` no proprietário de sessão do aplicativo e ligar a execução original a esse mesmo mapa, sem introduzir um segundo loop de lógica host.


## 18.34 GameRuntime como proprietário da sessão guest ARM9 (09/12/2026)

### Implementação

- `GameRuntime` mantém `Option<PlatinumArm9GuestSession>` como parte do ciclo de vida da sessão, em vez de depender de uma variável local do CLI ou do chamador.
- `attach_platinum_guest_session` só aceita a sessão durante `LoadingGameData`, depois de `CartridgeValidated` e antes de `Ready`/execução. A sessão é one-shot: uma segunda instalação é recusada.
- `platinum_guest_session` e `platinum_guest_session_mut` dão acesso ao mesmo mapa guest, incluindo Main RAM e DTCM; não criam cópias nem recriam os backings.
- `take_platinum_guest_session` só transfere o proprietário depois de `EnginePhase::Stopped`, evitando retirar a memória enquanto o runtime ainda está ativo.
- O tipo proprietário implementa `Debug` expondo somente layouts, IDs de regiões e tamanhos; não expõe ponteiros ou o conteúdo da memória.
- `--prepare-main-arena` e `--prepare-os-init` agora percorrem a mesma fronteira de propriedade de `GameRuntime` usada pelo futuro host de execução.

### Testes e limites

Um teste sintético constrói uma imagem ARM9 mínima com marcadores de module params, mede Main RAM/DTCM, materializa os dois backings e verifica: rejeição de instalação antes de LoadingGameData, leitura do payload pela sessão retida, recusa de instalação duplicada e bloqueio de retirada antes de Stopped. O mesmo teste percorre as transições até Stopped e confirma a transferência de propriedade para o teardown.

Esta alteração fecha a propriedade do mapa guest no coordenador de sessão, mas não torna a sessão jogável por si só. O CLI ainda encerra após cada diagnóstico; o aplicativo interativo ainda precisa manter o GameRuntime durante o loop da janela. O serviço global de OS arenas, os heaps C/NNS, os quatro SysTaskManagers e as unidades originais de `InitSystem` ainda não foram compostos num único contexto de sessão. `OS_Init`, `InitSystem`, `NitroMain`, VBlank real, primeiro título e gameplay continuam sem demonstração nesta revisão.

### Próxima integração

O host interativo deve construir um único `GameRuntime`, anexar `PlatinumArm9GuestSession` durante o carregamento e mantê-lo até a transição para Stopped. Em seguida, o launcher deve configurar os serviços de OS/heap no mesmo ciclo de vida e executar a ordem original `OS_Init → InitSystem → NitroMain`, com ABI guest e dispatch de IRQ/VBlank ligados ao mesmo mapa. Nenhum callback artificial deve substituir o loop de Platinum.


## 18.35 Exclusividade do mapa ARM9 e lacuna de backing da Main Arena (09/12/2026)

### Propriedade e concorrência

- `GameRuntime` agora mantém `PlatinumArm9GuestSession` em `Mutex<Option<_>>`. O tipo de backing é `Send`, mas não deve ser compartilhado diretamente entre threads: o acesso de leitura/escrita ao mapa continua exigindo `&mut GameRuntime` e o thread que detém o run-token.
- Os métodos de acesso ao mapa guest usam `Mutex::get_mut`; eles não retornam um guard compartilhável nem liberam acesso concorrente à sessão para o worker de VBlank.
- Nenhum `unsafe impl Sync` foi acrescentado a `GuestMemorySession`, `GuestMemoryStorage` ou `PlatinumArm9GuestSession`. O worker pode compartilhar o coordenador `GameRuntime` sem ganhar uma referência concorrente ao mapa ARM9.

### Diferença de backing que ainda precisa ser eliminada

A Main RAM materializada pelo loader está no `GuestMemoryStorage` pertencente a `GuestMemorySession`. Em separado, `os_arena_ffi::OsArenaHostState` mantém um `OsArenaManager` global que cria seu próprio `AlignedStorage` quando `Arkeon_ConfigurePlatinumMainArena` é chamado. Consequentemente, os ponteiros host devolvidos por `OS_AllocFromMainArenaLo` ainda apontam para o backing do serviço de arena, não para os mesmos bytes que o mapa guest lê em `0x02000000`. A igualdade de capacidade e de intervalo lógico não torna esses armazenamentos aliases.

O mesmo cuidado vale para `PlatinumTaskManagerArena`: ele aceita um `OsArenaManager` fornecido pelo chamador e conserva as reservas/views, mas isso não prova por si só que a origem do manager seja a Main RAM da sessão do cartucho.

### Próxima etapa obrigatória

Unificar o armazenamento físico e os cursores, com um único proprietário de backing por sessão. O loader deve materializar a imagem ARM9 uma única vez; `GuestMemorySession`, `OS_Get/SetArenaLo/Hi`, `OS_AllocFromMainArenaLo/Hi`, `Heap_InitSystem` e os quatro `SysTaskManager` devem operar sobre os mesmos bytes e respeitar o mesmo ciclo de vida/run-token. A solução precisa preservar alinhamento nativo, rollback, limites de região, lifetime dos ponteiros C e teardown após `Stopped`; não basta copiar a imagem duas vezes nem criar arenas host independentes com o mesmo tamanho.

Até essa unificação, o prefixo de OS_Init é uma composição parcial de serviços host, não a execução real e integral de `OS_Init`/ `InitSystem`/ `NitroMain`. O Eidos continua sendo referência de comportamento e ciclo de vida, sem transplantar código para resolver essa lacuna.


## 18.36 Backing físico único entre GuestMemorySession e Nitro Main Arena (09/12/2026)

### Implementação

- Foi introduzido `SharedMemoryBacking`, um handle alinhado e clonável em torno de uma única alocação estável. Clones e subfaixas referenciam exatamente os mesmos bytes; não criam outra RAM nem apenas repetem os endereços guest.
- `GuestMemoryStorage` agora encapsula esse handle. As operações seguras de leitura/escrita são closures serializadas pelo lock do backing; ponteiros nativos permanecem sujeitos ao contrato exclusivo do guest run-token.
- `GuestMemoryMap::shared_backing` e `GuestMemorySession::shared_backing` devolvem handles somente para regiões próprias. Regiões emprestadas não podem escapar do lifetime original.
- `OsArenaManager::replace_arena_backing` permite substituir o backing temporário de uma arena ainda sem reservas/views, exigindo capacidade exata e alinhamento suficiente.
- `bind_platinum_main_arena_backing` transfere uma subfaixa do handle Main RAM para o serviço global Nitro, antes de `OS_InitArena`. O offset é `SDK_MAIN_ARENA_LO - 0x02000000`; o comprimento é `arena_high - SDK_MAIN_ARENA_LO`.
- `PlatinumMainArenaPreparation::install_into_guest_session` instala Main RAM/DTCM e então liga a subfaixa da Main Arena ao handle da mesma região guest. A Main Arena não possui mais uma segunda alocação física separada.

### Testes e validação

- `shared_memory::tests::cloned_backings_alias_the_same_bytes` e `subrange_shares_storage_and_preserves_alignment` verificam a identidade física entre clones/subfaixas.
- `guest_memory::tests::shared_backing_handle_aliases_the_guest_main_ram_region` escreve por uma vista compartilhada e lê o mesmo byte pela API guest.
- `os_arena_ffi::tests::nitro_main_arena_pointer_aliases_the_guest_memory_backing` chama `OS_AllocFromMainArenaLo`, escreve pelo ponteiro retornado e verifica o byte no backing pai que representa a RAM guest. Isso comprova o alias entre o alocador Nitro e a região guest em teste.
- Na execução CI `48214428256`, Linux passou: formatação, compilação do binário de janela, workspace tests, medição SaveTable, ABI C/Rust, Clippy e geração do ícone. SDL3/OpenGL também compilou. Windows já passou por formatação e compilação do binário de janela; os testes ainda estavam em andamento no momento deste registro.

### Limites remanescentes

A unificação do backing fecha a divergência de armazenamento da Main RAM, mas não é equivalente ao boot completo. O estado global `OsArenaHostState` retém um clone do backing e ainda precisa participar de um teardown coordenado, depois que heaps, SysTaskManagers, callbacks IRQ/VBlank e threads deixarem de guardar ponteiros. Não se deve chamar `Arkeon_ResetHostArenas` enquanto qualquer ponteiro C puder permanecer em uso.

Os quatro `SysTaskManager` e `Heap_InitSystem` agora podem reservar memória na mesma região física via `OS_AllocFromMainArenaLo`; a composição deles com o `System` Platinum original e o ciclo de vida persistente da sessão ainda não foi demonstrada. `OS_Init`, `InitSystem`, `NitroMain`, primeiro VBlank real, primeiro frame e gameplay continuam pendentes. A auditoria 18.35 deve ser lida como o diagnóstico anterior à correção desta seção, não como o estado atual do backing.


## 18.37 Heaps raiz e SysTaskManagers ligados à Main RAM guest (09/12/2026)

### Composição implementada

- `Arkeon_InitializePlatinumHeapSystem(pre_size)` inicializa o metadata block e os quatro root heaps do perfil original (System `0xD200`, Save `0x20E00`, Debug `0x10`, Application `0x10D800`) usando `OS_AllocFromMainArenaLo`. Os tamanhos e `HEAP_ID_MAX = 128` vêm das constantes canônicas de `platinum_heap_profile.rs`.
- `Arkeon_InitializePlatinumSystemTaskManagers(system)` aloca, inicializa e vincula os quatro managers no mesmo Main arena backing, na ordem Main/VBlank/PostVBlank/Print e capacidades 160/32/32/4. A operação captura o cursor inicial e tenta restaurá-lo se reserva, inicialização ou binding falhar.
- `Arkeon_ResetHostArenas` faz unbind dos wrappers globais, invalida as tabelas Platinum/NNS e só depois descarta o estado host da arena. O objeto `System` fornecido deve continuar vivo até o unbind.
- `PlatinumSystemTaskManagerPrefixWire` expõe um construtor vazio e os ponteiros dos quatro managers. Ele representa o prefixo necessário para os campos de task manager, não substitui a estrutura `System` completa do jogo.
- `initialize_platinum_os_init_heap_and_task_managers` compõe a fundação host de OS_Init, os heaps raiz e os quatro managers numa única operação ordenada.
- O diagnóstico CLI `--prepare-os-init` usa essa composição com o prefixo `System` boxed e persistente dentro de `PlatinumArm9GuestSession`; o guard limpa os bindings antes que o proprietário/runtime e a Main RAM sejam liberados. O diagnóstico ainda não inicia tarefas, IRQs ou callbacks.

### Testes

- `os_arena_ffi::tests::platinum_heap_and_system_managers_share_the_guest_main_ram_backing` prepara Main RAM guest e Main Arena como aliases, inicializa os heaps, aloca os quatro managers, verifica seus ponteiros dentro do mesmo intervalo físico, executa e remove uma tarefa e confirma que teardown limpa os campos do prefixo `System`.
- A CI desktop `48215669484` passou em Linux/Windows e SDL3/OpenGL; o teste integrado acima passou no workspace test run de Linux e Windows.
- A execução Android arm64 associada à revisão intermediária falhou no lint `unsafe_code` do novo wrapper de engine. A permissão foi limitada à função FFI de composição em `platinum_os_init.rs`; a revisão posterior `48216356717` está em validação para confirmar o cross-compile Android com essa correção.

### O que ainda não é boot completo

- O diagnóstico usa `pre_size = 0` explicitamente porque a coleta de oito palavras por `OS_GetLowEntropyData` ainda não foi conectada ao serviço host. `calculate_original_platinum_pre_size_from_entropy_words` agora serializa as oito palavras little-endian, calcula MD5 em Rust e aplica soma dos 16 bytes, modulo 256 e alinhamento a quatro. Um vetor conhecido de 32 bytes verifica a digest e o resultado `preSize=240`; zero continua sendo apenas um valor de diagnóstico, não um resultado autêntico de coleta.
- A sequência ainda não executa `FX_Init`, `GX_SetPower/GX_Init`, `OS_InitTick`, `FS_Init/FS_LoadTable`, `CheckForMemoryTampering`, `InitVRAM`, `InitKeypadAndTouchpad`, `InitApplication` nem `NitroMain`.
- O código original `NitroMain` contém o loop principal, atualização de input, aplicações, tarefas, espera por VBlank e `SoundSystem_Tick`. O Arkeon ainda não demonstrou esse loop original em execução persistente, primeiro frame real, abertura de título ou gameplay.
- O serviço OS arena permanece global no host. O guard atual é adequado ao diagnóstico sem tarefas ativas; uma sessão de jogo persistente precisa possuir explicitamente o ciclo de vida de arenas, heaps, `System`, IRQ/VBlank e worker, e só fazer teardown após `EnginePhase::Stopped` e quiescência de todos os callbacks.


## 18.38 Prefixo System persistente e verificação independente da ABI (09/12/2026)

### Integração de ownership

- PlatinumArm9GuestSession agora possui o prefixo PlatinumSystemTaskManagerPrefixWire em uma alocação Box. Seu endereço não muda quando a sessão é movida para GameRuntime; os quatro ponteiros C continuam apontando para um objeto vivo enquanto os managers estiverem vinculados.
- A composição de heaps e managers foi retirada da API pública que aceitava um ponteiro void arbitrário. O caminho público passa pelo método do proprietário da sessão, que usa o prefixo retido e o mesmo GuestMemorySession.
- O diagnóstico CLI deixou de criar um System na pilha. O guard de teardown desfaz os bindings enquanto GameRuntime ainda mantém o prefixo e o backing Main RAM.
- O teste de ownership compara o endereço do prefixo antes/depois de mover a sessão para GameRuntime.

### Verificação ABI

- system_prefix_abi_probe.c mede tamanho, alinhamento e offsets dos dez campos iniciais do prefixo usando C11 (sizeof, _Alignof, offsetof).
- system_prefix_abi_tests compara esses valores com size_of, align_of e offset_of do tipo Rust em cada toolchain da CI.
- A sequência dos seis primeiros campos e dos quatro ponteiros foi conferida com pret/pokeplatinum/include/system.h: os managers seguem imediatamente os dois pares callback/dados e os dois callbacks sem argumento.
- O probe confirma o contrato C/Rust host-native do prefixo; não substitui uma build completa de src/system.c nem prova o layout de todos os campos restantes de System.

### Regra de ordem que continua bloqueando o boot

O OS_Init ARM9 do NitroSDK consultado executa, nesta ordem: OS_InitArena, PXI_Init, OS_InitLock, OS_InitArenaEx, OS_InitIrqTable, OS_SetIrqStackChecker, OS_InitException, MI_Init, OS_InitVAlarm, OSi_InitVramExclusive, OS_InitThread, OS_InitReset, CTRDG_Init, CARD_Init, PM_Init e OSi_WaitVCount0. Só depois src/system.c::InitSystem avança por FX_Init, GX, tick, heaps, managers, VBlank e NitroFS.

O Arkeon ainda não implementa o handler/instalação de OS_InitException, nem conectou todos os serviços que vêm depois dele. Por isso, --prepare-os-init permanece explicitamente um diagnóstico parcial dos backings, da fundação já coberta e dos heaps/managers isolados. Ele não deve ser usado como runner real de OS_Init ou como prova de que InitSystem pode iniciar com segurança. A próxima integração precisa fechar OS_InitException e a sequência pós-exceção, depois os serviços restantes de OS_Init, antes de ligar o InitSystem real.

A referência de ciclo de vida Eidos continua sendo aplicada como contrato: um único run-token para código do jogo, frame/VBlank/IRQ no ponto de halt e reset somente depois de cessar e recolher as threads que usam a RAM. O Arkeon ainda não deve iniciar worker de frame ou NitroMain nesta etapa.

## 18.39 ABI wire Nitro v4 ARM9 para OSThread e OSThreadInfo (10/12/2026; corrigida em 20/12/2026)

### Fonte e variante ativa

A referência é o NitroSDK do subprojeto upstream de Platinum: ntrtwl/NitroSDK, revisão `eaae40f199c0a8827947afbc33227b6ba2f9d45c`. Em `include/nitro/version.h`, `SDK_VERSION_MAJOR = 4`; em `include/nitro/os/common/thread.h`, `SDK_THREAD_INFINITY` está ativo. A variante ARM9 inclui o CPContext e usa endereços guest de 32 bits nos campos pointer-like.

### Layout wire guest corrigido

A medição inicial usava campos `u64` e `align(8)` no processo x64, o que transportava indevidamente o alinhamento host para a estrutura guest. A comparação C11/Rust revelou o deslocamento: `OSThread.state` aparecia em 0x68 em vez de 0x64. O wire foi corrigido para pares de `u32` nos três registradores de 64 bits do CPContext e alinhamento de palavra de 4 bytes:

| Tipo | Tamanho | Alinhamento |
|---|---:|---:|
| CPContext | 28 (0x1C) | 4 |
| OSContext | 100 (0x64) | 4 |
| OSThreadLink | 8 | 4 |
| OSThreadQueue | 8 | 4 |
| OSMutexQueue | 8 | 4 |
| OSThread | 192 (0xC0) | 4 |
| OSThreadInfo | 16 (0x10) | 4 |

Offsets principais do `OSThread`: `state=0x64`, `next=0x68`, `id=0x6C`, `priority=0x70`, `queue=0x78`, `link=0x7C`, `mutex=0x84`, `mutexQueue=0x88`, `stackTop=0x90`, `stackBottom=0x94`, `stackWarningOffset=0x98`, `joinQueue=0x9C`, `specific=0xA4`, `alarmForSleep=0xB0`, `destructor=0xB4`, `userParameter=0xB8`, `systemErrno=0xBC`. `OSThreadInfo`: `isNeedRescheduling=0`, `irqDepth=2`, `current=4`, `list=8`, `switchCallback=12`.

### Implementação no Arkeon

- `arkeon-ds-services::os_thread` define tipos wire explícitos para CPContext, OSContext, OSThread, OSThreadInfo, listas e filas; os endereços armazenados são `u32` guest.
- A fixture C11 compara 56 valores `sizeof`, `_Alignof` e `offsetof` contra os tipos Rust, tanto em Linux quanto Windows pela CI.
- O wire é somente contrato de armazenamento guest. Não é um `OSThread*` C host-native para o processo x64; não executa OSContext nem restaura registradores ARM.
- O runtime exporta `OS_Sleep`, `OS_YieldThread`, `OS_RescheduleThread`, `OS_DisableScheduler` e `OS_EnableScheduler` com validação da binding TLS e da posse do run-token.

### Bloqueios para o worker GDS

O callsite Platinum observado em `lib/gds/src/ov61_0222D498.c::ov61_0222D54C` cria uma thread com stack guest de 0x800 bytes e em seguida a acorda diretamente. A função de entrada chama `ov61_0222D040`; o worker usa `OS_Sleep(1)`. O Arkeon já tem `OsThreadHostRuntime::spawn_user_task` e os wrappers cooperativos de scheduler, mas ainda precisa:

1. reservar `OSThreadInfoWire` numa região guest não sobreposta e publicar seu endereço em `OSSystemWork.thread_info_mainp`;
2. criar uma estrutura C host-native para `OSThread*` e uma tabela de lifetime/identidade que mapeie esse ponteiro a `OsThreadId`;
3. validar o ponteiro de thread e a stack guest usando a tradução inversa host→guest, sem confundir a stack guest com a stack nativa;
4. implementar `OS_CreateThread`, `OS_WakeupThreadDirect` e `OS_ExitThread`, mantendo a chamada de entrada e o argumento válidos apenas durante a vida útil da sessão;
5. exercitar o worker GDS numa sessão persistente com VBlank/IRQ antes de ativar esse caminho em NitroMain.

A fixture de layout comprova o wire guest, não a ABI nativa de ponteiros do host nem a execução do GDS. O worker GDS permanece desabilitado.

## 18.40 Tradução reversa host → guest para argumentos pointer-like do Nitro C (10/12/2026)

### Contrato

As rotinas C originais recebem ponteiros host produzidos por Arkeon_DsPtr, mas APIs Nitro precisam validar os intervalos no espaço ARM9/ARM7 antes de escrever os campos wire. Uma simples conversão ptr as u32 seria inválida: o ponteiro nativo do processo não é um endereço DS.

### Implementação

- GuestMemoryBacking::base_pointer obtém o início numérico do backing sem dereferenciar o argumento recebido.
- GuestMemoryMap::resolve_guest_address localiza um ponteiro host dentro de uma região registrada, exige que o intervalo completo caiba na região e confirma alinhamento host e guest.
- GuestMemorySession::resolve_guest_address mantém separados os domínios ARM9 e ARM7.
- Ponteiros nulos, endereços externos, intervalos que ultrapassam a região e alinhamentos inválidos são recusados.
- Testes cobrem round-trip guest→host→guest, região própria, região emprestada e falhas de limite.

### Limites

A operação não dereferencia nem mantém o ponteiro. Ela não oferece lease, não impede unmap/replace concorrente, não fornece ownership do backing e não vincula o worker à sessão. O consumidor deve manter o run-token e a sessão ativos durante todo o uso do endereço. A ABI OS_CreateThread/OS_WakeupThreadDirect e o worker GDS continuam pendentes.


## 18.41 Orquestração host de OS_Init conectada ao InitSystem original (10/12/2026)

### Sequência agora conectada

O símbolo C ABI `OS_Init` exportado por `crates/engine/src/platinum_boot_ffi.rs` não é mais apenas um prefixo de arena/PXI. Ele chama, na ordem do NitroSDK fixado:

1. `initialize_platinum_os_init_foundation`: Main Arena, PXI, handshake de `OS_InitLock`, ArenaEx, IRQ table, checker da pilha IRQ e `OS_InitException`;
2. `initialize_platinum_post_exception_services`: `MI_Init`, `OS_InitVAlarm`, `OSi_InitVramExclusive` e o prefixo host `OS_InitThread` (launcher/idle);
3. `OS_InitReset`, `CTRDG_Init`, `CARD_Init` e `PM_Init` com validação de seus peers/serviços host;
4. `OSi_WaitVCount0`, atualmente no-op deliberado porque o display ainda não está sendo varrido; o produtor de VBlank será conectado ao loop persistente.

As falhas de serviço são contabilizadas e as etapas Reset/CTRDG/CARD/PM ficam registradas na máscara de etapas pendentes. O runner `run_platinum_init_system` chama depois o `InitSystem` original compilado de `src/system.c`, com os bindings de memória guest e NitroFS ativos. Ele valida FX/GX, tabelas NitroFS, heaps Platinum e os quatro task managers do `gSystem`. O diagnóstico continua executando também as rotinas originais `InitVRAM`, `InitKeypadAndTouchpad`, estado de cena e `InitRTC`.

### Evidência e limites

- A CI atual executa formatação, testes do workspace, SaveTable, ABI C/Rust, Clippy, verificação do ícone e build SDL3/OpenGL; a compilação Android arm64 está separada e depende dos checks desktop.
- A sequência é host-backed: PXI/ARM7, cartão/PM, IRQ, VAlarm e reset são serviços do Arkeon, não firmware ARM7 executado. `OSi_WaitVCount0` ainda não produz VBlank e não deve ser confundido com o frame pump.
- O comando `--run-init-system` é diagnóstico de curta duração. Ele ainda não mantém um runtime interativo entre frames, não chama `InitApplication` nem `SaveData_Init`, não carrega a aplicação/overlay inicial e não executa `NitroMain`.
- Não há evidência nesta etapa de uma ROM real chegando à tela de título ou de um primeiro frame de gameplay. O próximo gate é ownership persistente da sessão + produtor VBlank/IRQ + SaveData/ApplicationManager, antes de habilitar `NitroMain`.

Esta seção supersede as afirmações de estado das seções 18.38 e anteriores sobre a composição de `OS_Init`; os registros históricos foram preservados para rastrear a evolução do trabalho.


## 18.42 Cobertura adicional de inicializador original da SaveTable

- A lista de inicializadores originais executáveis em testes host passou de 12 para 14 de 38, incluindo o ID 11 FieldOverworldSave_Init e o ID 36 WiFiPlazaQuestion_Init. A implementação C original é extraída da revisão Platinum fixada; WiFiPlazaQuestion_SaveSize reutiliza o símbolo original que já é compilado pelo agregador de tamanhos, evitando uma segunda definição.
- O shim Nitro declara MI_CpuFill32, já fornecido pelo serviço de compatibilidade MI. O teste verifica o tamanho múltiplo de quatro, o campo questionNumber = 0xFFFFFFFF, a inicialização em zero dos demais campos e a proteção dos bytes além da página.
- Os outros 24 inicializadores continuam indisponíveis no dispatcher. Esta cobertura parcial não implementa SaveTable_Clear e não habilita SaveData_Init.
- O backend de backup flash continua ausente: CARD_Init atual valida somente o peer do cartão-ROM/NitroFS. Ainda são necessários identificação 4/2 Mbit, lock/ownership, leitura síncrona e assíncrona, escrita verificada, callbacks/resultados e integração com o arquivo .sav.
- Nenhuma ROM foi iniciada por esta alteração; o diagnóstico continua parando antes de SaveData_Init, aplicação inicial, overlay e NitroMain.


## 18.43 Base determinística do dispositivo backup flash

- Foi adicionada ao crate ds-services uma representação host dos chips Nitro backup flash de 2 Mbit (256 KiB) e 4 Mbit (512 KiB), separados do cartão-ROM usado por NitroFS.
- Um chip recém-criado começa apagado (0xFF); uma imagem existente só é aceita quando tem exatamente a capacidade física do tipo declarado.
- As operações exigem bloqueio por proprietário: lock concorrente é recusado, apenas o proprietário atual pode identificar/ler/gravar/desbloquear, e faixas inválidas são rejeitadas antes de modificar bytes. write_and_verify relê e confere os bytes gravados; snapshots completos também exigem ownership.
- Testes cobrem capacidades, estado apagado, identificação, exclusão de lock, owner mismatch, leitura/gravação/verify, limite de faixa, imagem incompleta e acesso vazio no limite final.
- Esta etapa ainda é somente a memória do dispositivo. Não implementa comandos físicos de flash, scheduler assíncrono, callbacks CARD, persistência em .sav, nem exports CARD_*; CARD_Init continua validando cartão-ROM/NitroFS. SaveData_Init permanece bloqueado até esses contratos e as 38 initFuncs serem integrados.



## 18.44 Persistência atômica do dispositivo backup flash

- SaveFileStore agora oferece write_atomic_if_absent: a ausência do arquivo é validada sob o mesmo lock exclusivo e o arquivo é criado por substituição atômica. Um destino já existente, inclusive symlink, é recusado.
- BackupFlashFileSession conecta o chip de 2/4 Mbit a um caminho .sav. Arquivo ausente produz chip 0xFF em memória sem criar arquivo; o primeiro persist cria a imagem física completa. Arquivos existentes exigem tamanho exatamente igual à capacidade selecionada.
- A persistência usa compare-and-swap por snapshot: sessões antigas não podem sobrescrever uma versão mais nova, e o snapshot interno só avança após sucesso. A API separa mutação em memória, lock e persist explícita.
- Testes cobrem criação inicial sob CAS, reabertura e readback, conflito entre duas sessões existentes, conflito de duas sessões iniciais e recusa de arquivo com tamanho incorreto.
- Ainda não há exports C CARD_*, callback/worker assíncrono, resultados CARD nem execução de SaveData_CardBackupType/SaveData_CardLoad. O código C original de savedata.c continua fora do build e SaveData_Init permanece desligado.


## 18.46 API CARD host ligada ao arquivo selecionado

- Foi criada a binding C ABI explícita bind_platinum_card_backup_api para um BackupFlashFileSession. O guard é thread-bound, preserva bindings aninhadas e mantém a sessão exclusiva viva durante todas as chamadas C.
- A ABI cobre os símbolos usados pelo fluxo de save: CARD_LockBackup, CARD_UnlockBackup, CARD_IdentifyBackup, metadados de tipo/tamanho, resultado/wait, CARD_ReadFlash/Async e CARD_WriteAndVerifyFlash/Async.
- O ownership reproduz a reentrância Nitro: mesma ID incrementa a referência, outra ID é recusada, e o lock do chip só é adquirido/liberado na primeira/última referência. IDs inválidos fora de 0x40..0x6F falham.
- Leitura e gravação validam a faixa do dispositivo antes de acessar ponteiros C. A gravação realiza readback no dispositivo host e persiste o arquivo .sav atomicamente antes de invocar callback.
- Os wrappers Async completam inline no host e invocam callbacks depois de liberar o empréstimo mutável da binding; não há worker CARD nem latência de hardware. O teste exercita lock reentrante, identificação 2/4 Mbit, read/write, callbacks, persistência e recusa de faixa inválida sem desreferenciar ponteiros.
- O host precisa criar BackupFlashFileSession para o arquivo escolhido e manter o guard enquanto executa C. Essa binding ainda não está incorporada a um GameRuntime persistente, e savedata.c não foi compilado/chamado. Não declarar SaveData_Init como funcional antes de concluir essas etapas.


## 18.47 GameRuntime passa a ser proprietário do arquivo de backup flash

- GameRuntime agora retém BackupFlashFileSession junto de PlatinumArm9GuestSession. O arquivo só pode ser anexado em LoadingGameData e só pode ser retirado após Stopped.
- with_platinum_save_bindings cria, no mesmo escopo síncrono, a binding de OS_GetLockID/OS_ReleaseLockID sobre o OSSystemWork da sessão ARM9 e a binding CARD_* sobre o chip do .sav. As duas são restauradas mesmo durante unwind.
- O método falha fechado se guest session, backup session ou fase ativa estiverem ausentes. O handshake OS_InitLock precisa estar concluído antes de a closure solicitar um lock ID.
- Um teste liga a sessão ARM9 sintética, o ID dinâmico, CARD_LockBackup, identificação e gravação verificada ao arquivo .sav do runtime, e valida que os dois recursos só saem no teardown após Stopped.
- Isto estabelece ownership/lifetime da camada de save no runtime, mas ainda não chama SaveData_Init nem compila savedata.c. O código de jogo original continua aguardando cobertura das 38 initFuncs e serviços auxiliares.



## 18.48 Execução da função original SaveData_CardBackupType por C

- O build extrai o corpo original de SaveData_CardBackupType diretamente de pret/pokeplatinum na revisão fixada e o compila em uma unidade C host pequena, sem copiar/reimplementar a lógica em Rust.
- O teste do GameRuntime chama essa função C enquanto as bindings OS e CARD do runtime estão ativas. O caminho original aloca OS_GetLockID, trava o backup, identifica 4 Mbit, desbloqueia e devolve o ID ao pool.
- A chamada retorna sucesso antes do teste continuar para a gravação verificada e persistência do arquivo .sav. Isto valida a compatibilidade cruzada ABI Rust/C para essa função original específica.
- Ainda não é SaveData_Init: a unidade extraída contém somente SaveData_CardBackupType. Savedata_CardLoad, SaveData_CardSave_Init, SaveTable_Clear e o restante de savedata.c ainda não foram ligados ao runtime. As 24 initFuncs restantes seguem pendentes.


## 18.49 Execução da função original SaveData_CardLoad por C

- O build agora extrai também SaveData_CardLoad da revisão upstream fixada e a compila na mesma unidade C dos probes CARD. O caminho de sucesso é mantido original: aloca OS_GetLockID, bloqueia CARD, chama CARD_ReadFlashAsync, espera CARD_WaitBackupAsync, desbloqueia e libera o ID.
- O wrapper Arkeon_SaveData_CardLoadProbe expõe essa função C para o teste de integração. Depois de gravar PLATINUM por CARD, o teste pede a leitura C original para um buffer host e compara os oito bytes lidos; também verifica que o lock ID voltou ao pool.
- A única transformação na função extraída é a ramificação de erro fatal: a tela original sub_0209A74C depende de gráficos/VBlank e nunca retorna; no probe headless ela chama abort() para falhar fechado. O teste cobre somente a leitura bem-sucedida. Nenhum stub retorna sucesso de leitura.
- Este probe testa a rotina de leitura de backup original isoladamente; ainda não compila savedata.c por inteiro, não chama SaveData_Init nem integra SaveTable_Clear. As outras funções de save e 24 initFuncs seguem pendentes.


## 18.50 Execução da gravação original SaveData_CardSave por C

- O build extrai da revisão upstream fixada CB_SaveComplete, SaveData_CardSave_Init, SaveData_CardSave_Main, SaveData_CardSave_Error e SaveData_CardSave; a função pública recebe um nome de probe para evitar colisões com símbolos futuros.
- O probe preserva o caminho de sucesso original: SaveData_CardSave_Init aloca OS_GetLockID, adquire CARD_LockBackup, faz a leitura inicial com CARD_ReadFlash, limpa sSaveComplete e solicita CARD_WriteAndVerifyFlashAsync com CB_SaveComplete. O callback original marca sSaveComplete; SaveData_CardSave_Main libera CARD e o ID e consulta CARD_GetResultCode depois do unlock.
- O backend host completa a transferência e a persistência inline antes de invocar o callback. Isso permite que o while original de SaveData_CardSave observe conclusão imediatamente; não reproduz latência, DMA ou worker assíncrono de hardware.
- CARD_LockBackup/CARD_UnlockBackup agora preservam o último CARD_GetResultCode. O resultado da leitura/gravação não pode ser substituído por sucesso de lock/unlock, pois o código original consulta o resultado depois de liberar o backup.
- O teste do GameRuntime grava ORIGINAL pela função C original, verifica CARD_RESULT_SUCCESS após o unlock, confirma que o lock ID retornou ao pool e lê os mesmos oito bytes com SaveData_CardLoad original.
- Apenas caminhos de erro fatais foram adaptados no probe headless: abort() substitui telas/asserções que dependem de gráficos e VBlank. A função de sucesso, a callback e a máquina de estados não são simuladas por uma implementação Rust.
- Isso valida o caminho individual de leitura/gravação CARD; não é SaveData_Init. savedata.c completo ainda não é compilado, SaveTable_Clear não está ligado e 24 das 38 initFuncs continuam fora da cobertura host.

## 18.51 Cobertura host de Pokedex_Init e RecordMixedRNG_Init (10/12/2026)

- A cobertura de inicializadores originais de gSaveTable executáveis em testes host aumentou de 14 para 16 de 38. A ordenação dos IDs no teste acompanha a ordem real da tabela, não a ordem de declaração do conjunto de funções host-safe.
- Pokedex_Init é extraído da revisão Platinum fixada junto de seus helpers originais WriteBit_Deoxys, UpdateFormArray_Deoxys e InitDeoxys. O teste valida o magic original 0xBEEFCAFE e os quatro slots Deoxys nas matrizes caught/seen.
- RecordMixedRNG_Init também é extraído e compilado como C original. O teste valida registros de 44 bytes, os terminadores CHAR_EOS do nome do grupo e do jogador e o estado zerado dos demais campos, usando chunks de tamanho fixo.
- Na CI #48461798847, o job Linux passou, incluindo o teste dos inicializadores, testes do workspace, medição da SaveTable, ABI C/Rust e Clippy. O job Windows ainda estava em andamento no momento deste registro; esta seção não afirma sucesso Windows ou Android.
- Os outros 22 inicializadores continuam fora do dispatcher. As 16 rotinas cobertas são testes isolados de páginas, não substituem SaveTable_Clear, não cobrem os 38 casos e não habilitam SaveData_Init.
- Nenhuma ROM ou save real é usado nesses testes; ainda não há evidência de NitroMain, abertura, título ou gameplay executado.

## 18.52 Cobertura host de Poketch_Init (10/12/2026)

- A cobertura host de inicializadores originais de gSaveTable aumentou de 16 para 17 de 38, incorporando o ID 5 Poketch_Init.
- O build extrai Poketch_Init, o helper original Poketch_RegisterApp e a declaração estática sDefaultMapMarkers da revisão Platinum fixada; não reimplementa os valores da tabela no shim.
- O teste reproduz a pré-condição de SaveTable_Clear (página zerada antes da initFunc) e valida o tamanho C/Rust contra Poketch_SaveSize, flags, appCount, appIndex, registro inicial do Digital Watch, contador de passos, alarme, dot art, mês inicial, seis marcadores originais e histórico Pokémon vazio.
- Na CI #48462981719, Linux passou em toda a matriz do job, incluindo testes, SaveTable, ABI C/Rust e Clippy. Windows passou por formatação, compilação do host, testes e medição da SaveTable; ABI C/Rust e Clippy ainda estavam em execução no momento deste registro. SDL3/OpenGL passou; Android arm64 ainda não foi validado nesta execução.
- Os outros 21 inicializadores continuam fora do dispatcher. O teste Poketch é isolado em página delimitada e não substitui SaveTable_Clear, não implementa SaveData_Init e não habilita NitroMain.
- Nenhuma ROM, save real ou dado extraído foi usado; ainda não há evidência de abertura, título ou gameplay executado.

## 18.53 InitSystem original sob o GameRuntime persistente (10/12/2026)

- **Referência Eidos:** `Project-Holon/eidos` main `279f67100a5cc5f2bccd255cd6f02e6a8a8ac4ce` (08/12/2026), `docs/boot.md` ("Threads, interrupts and the frame", "Restarting a running game") e `docs/runtime.md` ("The frame skeleton"). No Eidos o código de boot roda uma vez sobre um espaço de endereços DS que o port mantém vivo; os frames seguintes usam o mesmo estado, e reset/teardown só ocorrem depois de parar as threads do jogo.
- **Comportamento esperado:** InitSystem, InitVRAM e InitKeypadAndTouchpad executam sobre objetos de propriedade do runtime, que continuam válidos depois do retorno; chamadas C posteriores reabrem as mesmas bindings; uma falha não pode ser repetida sobre heaps/gSystem parcialmente escritos; nada é liberado antes de `Stopped`.
- **Implementação (código próprio do Arkeon):**
  - `NitroFsRuntime` aceita leitor emprestado (`new`) ou possuído (`new_owned`, via `NitroFsReader`). A forma possuída permite guardar o NitroFS no runtime sem autorreferência nem `'static` artificial.
  - `GameRuntime::attach_platinum_nitro_fs` aceita o NitroFS somente em LoadingGameData e ainda não inicializado, porque `FS_Init`/`FS_LoadTable` pertencem ao InitSystem original. `take_platinum_nitro_fs` só devolve depois de `Stopped`.
  - `GameRuntime::run_platinum_init_system` executa as três rotinas originais sobre a sessão ARM9 e o NitroFS retidos, guarda `PlatinumSystemBootReport` e registra `PlatinumSystemBootState`. Recusas de pré-condição (entry point ausente, NitroFS/heap/gSystem já inicializados) mantêm `NotStarted`; qualquer falha depois da chamada C marca `Failed` e impede nova tentativa na mesma sessão.
  - `GameRuntime::with_platinum_system_bindings` vincula, na thread atual, memória guest/OS/MI, `FS_*` e, se houver `.sav`, `CARD_*` aos mesmos objetos. Exige boot concluído e fase ativa; as bindings são desfeitas ao sair, inclusive em unwind.
  - O diagnóstico `--run-init-system` agora usa esse caminho: anexa sessão e NitroFS ao runtime, executa o boot pelo runtime e roda PM_GetBackLight, o estado de cena e InitRTC dentro de `with_platinum_system_bindings`.
- **Verificação:** `platinum_bootstrap::tests::game_runtime_owns_nitro_fs_and_guards_the_original_init_system` cobre recusas por fase, NitroFS já inicializado, duplicidade, sessão/NitroFS ausentes sem sujar o estado, bindings antes do boot e após `Stopped`, e retirada somente após `Stopped`. `nitro_fs_runtime::tests::owned_reader_session_outlives_the_constructor_scope` cobre FAT/FNT e leitura de arquivo com leitor possuído. Testes do workspace e Clippy passaram localmente em Linux x64 (Rust 1.97; o lint `needless_range_loop` pré-existente em `renderer/g3d.rs` só aparece nesse toolchain). Windows e Android dependem da CI.
- **Limites:** a execução C real de InitSystem pelo runtime não tem teste automatizado, pois exige ROM local fora do Git; ela foi só compilada e ligada nesta etapa. Heaps Platinum e `gSystem` continuam sendo estado global do processo: o runtime não os reinicia, e uma segunda sessão no mesmo processo é recusada pelas pré-condições existentes. Ainda não há produtor de VBlank/IRQ ligado ao laço da janela, SaveData_Init, ApplicationManager, overlays nem NitroMain. Nenhuma ROM, save ou dado extraído foi adicionado.

## 18.54 Reset de máquina para reiniciar Platinum no mesmo processo (10/12/2026)

- **Referência Eidos:** `Project-Holon/eidos` main `279f67100a5cc5f2bccd255cd6f02e6a8a8ac4ce` (08/12/2026), `docs/boot.md` ("Restarting a running game") e `sdk/os_interrupt.c`. `bw_port_reset` devolve a máquina ao power-on (Main RAM, registro de traduções, hooks de I/O, IE/IF/IME e check flag) e só ocorre depois de parar todas as threads do jogo; `bw_port_restart` reinicia o jogo numa máquina nova.
- **Comportamento esperado:** depois de `Stopped`, nada do boot anterior pode sobreviver: uma segunda sessão no mesmo processo precisa ver heaps não inicializados, `gSystem` zerado, OS_IRQTable vazia, IF/IE/IME desligados, `OS_InitTick`/`OS_InitAlarm`/`RTC_Init` válidos de novo. É também a base do soft reset original de Platinum (`OS_ResetSystem`), ainda não ligado.
- **Adaptação Platinum/Arkeon (código próprio):** a Main RAM guest pertence a `PlatinumArm9GuestSession` e é descartada com ela. O que vive no processo é devolvido explicitamente ao power-on:
  - `arkeon_pokeplatinum::machine_reset` zera as globais BSS das unidades C originais compiladas para o host (`gSystem` e `sCache` de system.c, `sRTCState`, `sPlatinumSceneSwapState`, `sRNGCollection`) por funções de reset dentro de cada unidade. `WRITABLE_UNIT_GLOBALS` classifica toda global gravável; `sSaveComplete` é reinicializada pelo próprio SaveData_CardSave_Init antes do uso e `gSaveTable` nunca é escrita.
  - Teste-guarda (Linux/ELF com `nm`): lista os símbolos `b/B/d/D/C` dos arquivos estáticos gerados pelo build e falha se uma unidade nova introduzir uma global sem classificação, ou se a lista tiver nome obsoleto. Foi confirmado que o teste falha ao remover `sCache` da lista.
  - `platinum_machine_reset::reset_platinum_machine_globals` executa, nesta ordem: `Arkeon_ResetHostArenas` (desvincula task managers, heaps Platinum, NNS e arenas), reset das globais C, IRQ (handlers, IF, IE, IME, check flags, contador de VBlank e diagnósticos), Timer 3, OS Tick (one-shot: sem reset o jogo reiniciado herdaria a origem anterior), alarmes, RTC, contadores PXI e sinais OS/GX/CARD/PM.
  - `GameRuntime::reset_platinum_machine` exige `Stopped`, retira sessão ARM9, NitroFS e `.sav`, reseta os globais enquanto essas memórias ainda estão vivas e só depois as libera. Recusa com `PlatinumMachineOwnedByAnotherSession` quando este runtime não executou InitSystem mas heaps Platinum estão inicializados por outra sessão.
- **Verificação:** `platinum_machine_reset::tests::machine_reset_returns_irq_tick_alarm_and_system_to_power_on`, `platinum_bootstrap::tests::game_runtime_machine_reset_releases_the_session_only_after_stop` (recusa antes de Stopped sem liberar nada; liberação; segundo runtime na mesma execução), `machine_reset::tests::*` na crate pokeplatinum. Testes antigos que usam tick/alarme/Timer 3 globais passaram a tomar `IRQ_CONTROL_TEST_LOCK`. Suíte do workspace e Clippy locais em Linux x64; engine repetido seis vezes sem intermitência.
- **Limites:** o reset com InitSystem real executado antes não tem teste automatizado (exige ROM local). Threads de jogo do scheduler Nitro e o laço de frames da janela ainda não existem no caminho de boot; quando existirem, a parada das threads precisa preceder este reset, como em `bw_port_restart`. O soft reset (`OS_ResetSystem`, preservando `OS_GetResetParameter`) não está ligado.


## 18.55 Compilação isolada do entrypoint original NitroMain (10/12/2026)

- **Referência Eidos:** `Project-Holon/eidos` main `46abe5c92c5fead1fb72ef4d89281097b7d1ce85` (10/12/2026), `docs/boot.md` e `docs/runtime.md`. A referência separa o código original do jogo compilado para host, o espaço de endereços DS, os shims do OS/hardware e o idle/halt pump. O NitroMain original continua sendo o dono do loop de gameplay; o host só produz os eventos de hardware quando as threads aguardam IRQ. Esta revisão foi usada como referência arquitetural, sem copiar gameplay ou dados de Black/White.
- **Origem Platinum:** `pret/pokeplatinum` revisão fixa `79f40c44924565dc1e88a498db9728f633dabe01`, `src/main.c`, com créditos e atribuição preservados conforme `docs/UPSTREAM_ATTRIBUTION.md`.
- **Implementação do Arkeon:** `crates/pokeplatinum/src/main_upstream.c` inclui a unidade original `main.c`; `build.rs` adiciona essa unidade à biblioteca estática `arkeon-pokeplatinum`. `main_upstream_abi.h`, `nnsys.h` e os shims Nitro fornecem declarações/valores de contrato apenas para que o compilador processe os tipos e símbolos declarados pela unidade. `generated/fade_types.h` é produzido pelo gerador existente a partir de `generated/fade_types.txt` da revisão upstream fixada.
- **Entrada e estado BSS:** o wrapper renomeia o corpo upstream para `Arkeon_Pokeplatinum_NitroMainOriginal` e exporta o nome `NitroMain`. Antes de entrar no corpo original, restaura `gIgnoreCartridgeForWake = FALSE`, reproduzindo a limpeza de BSS que o `crt0` do DS faria antes da chamada; isso é necessário porque o caminho sem backup pode chamar `HandleConsoleFold` antes da atribuição tardia dentro do corpo original. O fluxo de gameplay e o loop de Platinum não foram reescritos.
- **Estado das globais:** o guarda ELF/Linux que enumera as globais C graváveis detectou `sApplication`, `sSavedBacklightState` e `gIgnoreCartridgeForWake` introduzidas por `main.c`. As duas primeiras são classificadas como reestabelecidas pelo fluxo original antes de leitura e a flag de tampa é zerada no wrapper de entrada. O teste-guarda de reset voltou a passar sem enfraquecer sua checagem.
- **Verificação:** CI [#48610411051](https://github.com/CarlosCosta07-s/Arkeon/actions/runs/48610411051), commit `84aef451db6363771a2cc6fc9a944709365833ad65d6d0b7f13f95a7b9c100b0`: Linux e Windows passaram formatação, compilação do host, testes do workspace, SaveTable, ABI C/Rust, Clippy e ícone; SDL3/OpenGL passou a compilação. Isso valida a compilação e os contratos automatizados do objeto isolado.
- **Limites explícitos:** o objeto permanece sem chamada pelo aplicativo; `NitroMain` não foi ligado à aplicação nem executado com ROM. Não há evidência de SaveData_Init, abertura, tela de título ou gameplay. O relatório dos símbolos indefinidos e a closure transitiva do entrypoint continuam pendentes. A validação Android arm64 não faz parte desta CI concluída.


## 18.56 Rotinas RNG originais de Platinum compiladas no host (10/12/2026)

- **Origem:** `pret/pokeplatinum` revisão `79f40c44924565dc1e88a498db9728f633dabe01`, arquivos `src/math_util.c` e `include/math_util.h`.
- **Implementação do Arkeon:** `build.rs` extrai as macros e declarações globais requeridas e gera `platinum_rng_upstream.c` contendo os corpos originais de `LCRNG_GetSeed`, `LCRNG_SetSeed`, `LCRNG_Next`, `ARNG_Next`, `MTRNG_SetSeed` e `MTRNG_Next`. O arquivo gerado é compilado na biblioteca estática `arkeon-pokeplatinum`; o restante de `math_util.c` não é puxado para esta unidade, pois também contém rotinas de geometria, fixed-point e heap não necessárias ao RNG.
- **Extração de macros:** `extract_c_macro` agora compara o identificador completo da diretiva `#define`, evitando que `MT19937_U` corresponda indevidamente a `MT19937_UMASK`. Também preserva macros de função e continuadas por barra invertida.
- **Estado e reset:** o C original mantém `sLCRNGState`, `sMTRNGState`, `sMTRNGIndex` e `sMTRNGXor`. `Arkeon_Pokeplatinum_ResetRngUnitGlobals` restaura o estado BSS do LCRNG, limpa o vetor MT19937 e volta o índice à sentinela inicial; `sMTRNGXor` permanece inalterado por ser dado inicializado que o código original só lê. `machine_reset::WRITABLE_UNIT_GLOBALS` classifica estas quatro globais para o guarda de reset.
- **Semântica LCRNG:** os multiplicadores e incrementos de `math_util.c` (`1103515245` e `24691`) são numericamente iguais às constantes NitroSDK já usadas pelo tipo Rust `Lcrng` (`0x41C64E6D` e `0x6073`). O requisito adicional aqui é preservar o estado global C do upstream, e não criar uma sequência com constantes diferentes.
- **Testes:** `rng_tests::original_platinum_rngs_match_their_upstream_sequences_and_reset` valida a sequência LCRNG para seed conhecida, `ARNG_Next`, os dois primeiros valores MT19937 da seed de referência 5489, a re-semeadura e o retorno ao estado de power-on. O guarda de inventário C também cobre as novas globais graváveis.
- **Verificação:** CI [#48617474002](https://github.com/CarlosCosta07-s/Arkeon/actions/runs/48617474002), commit `880bb316685e1c39027f8053faf2e0f4988ea1c5e52064881dde9be351173633`: Linux e Windows passaram formatação, compilação do host, testes do workspace, SaveTable, ABI C/Rust, Clippy e ícone; SDL3/OpenGL e cross-compile Android arm64 passaram.
- **Limites:** as funções RNG estão disponíveis no arquivo estático, mas ainda não foram exercitadas por uma partida de Platinum. `NitroMain` continua sem ligação ao aplicativo e sem execução. A nova auditoria por grafo de relocações alcançáveis do objeto está em validação na CI [#48618575173](https://github.com/CarlosCosta07-s/Arkeon); ela não segue ponteiros de função indiretos nem dependências transitivas de objetos externos.

## 18.57 Inventário e grafo de primeiro objeto de NitroMain (10/12/2026)

- O inventário direto de `main_upstream.o` encontrou 65 referências indefinidas: 13 são resolvidas por outros membros de `arkeon-pokeplatinum` e 52 são externas à biblioteca. Das 52 externas, 6 têm exports em outros arquivos estáticos/rlibs do workspace e 46 não têm definição no workspace analisado.
- Entre as 46 referências diretas não resolvidas, 3 pertencem ao toolchain/runtime C (`_GLOBAL_OFFSET_TABLE_`, `__stack_chk_fail`, `abort`); as outras 43 são símbolos de serviços ou do jogo. Esses números pertencem ao objeto inteiro e não indicam que todos os símbolos sejam necessários para alcançar a primeira tela.
- `scripts/audit_nitromain_symbols.sh` descobre o nome efetivo do membro do arquivo estático com `ar t`, extrai o objeto e acompanha relocações a partir de `NitroMain`. A normalização distingue símbolos de função de relocações para seções locais como `.text.nome` e `.bss.nome`.
- A closure de primeiro objeto alcança 13 funções internas em `main_upstream.o` e 64 referências externas: 13 resolvidas por outros membros de `arkeon-pokeplatinum`, 6 encontradas nos demais arquivos estáticos/rlibs do workspace e 45 sem definição no workspace. Entre estas 45 estão 2 referências de runtime (`__stack_chk_fail`, `abort`) e 43 dependências de jogo/serviços.
- As funções alcançadas dentro do objeto são `NitroMain`, `Arkeon_Pokeplatinum_NitroMainOriginal`, `InitApplication`, `EnqueueApplication`, `Arkeon_NitroAssertFail`, `InitRNG`, `CheckHeapCanary`, `HandleConsoleFold`, `SoftReset`, `RunApplication`, `HeapCanaryFailed`, `TrySystemReset` e `WaitFrame`.
- **Verificação:** CI [#48624756420](https://github.com/CarlosCosta07-s/Arkeon/actions/runs/48624756420) passou em Linux e Windows (formatação, compilação host, testes, auditoria de símbolos em Linux, SaveTable, ABI C/Rust, Clippy e ícone), SDL3/OpenGL e cross-compile Android arm64.
- **Limites:** é um grafo de relocações do primeiro objeto, não a closure transitiva do executável. Ele não segue ponteiros de função indiretos, templates externos/callbacks ou dependências transitivas dos objetos que implementam essas funções. Nenhuma rotina é ligada ou executada por este relatório. `NitroMain` ainda não é chamado pelo aplicativo, e não há evidência de SaveData_Init, título ou gameplay.

## 18.59 Mailbox_Init original na cobertura host da SaveTable (10/12/2026)

- A cobertura host-safe passou de 22 para 23 dos 38 inicializadores da SaveTable com `Mailbox_Init`, ID 15 (não ID 10). A ordem foi conferida diretamente contra `gSaveTable` da revisão upstream fixada.
- O gerador compila o corpo C original de `Mailbox_Init` e extrai `Mail_Reset`, `CharCode_FillWith`, `CharCode_FillWithEOS` e `EasyChatSentence_Init` da revisão `pret/pokeplatinum@79f40c44924565dc1e88a498db9728f633dabe01`.
- As definições de build Platinum/English vêm das mesmas constantes `GAME_VERSION=VERSION_PLATINUM` e `GAME_LANGUAGE=LANGUAGE_ENGLISH`; os símbolos globais de versão foram substituídos por constantes locais equivalentes apenas na unidade isolada.
- O teste zera a página antes de chamar a initFunc (pré-condição de `SaveTable_Clear`) e valida os 20 slots: IDs, gênero, idioma, versão, sentinel de tipo, nomes terminados em `CHAR_EOS`, ícones vazios e sentenças Easy Chat vazias. O canário verifica que a função não escreve além da página.
- Para compilar sob `-Werror`, o gerador torna explícitos dois comportamentos já implícitos no C: índice unsigned em `CharCode_FillWith` e conversão do sentinel `MAIL_TYPE_NONE` ao campo `u8`. O valor armazenado continua sendo `0xFF`.
- **Verificação:** CI [#48628668764](https://github.com/CarlosCosta07-s/Arkeon/actions/runs/48628668764) passou em Linux e Windows (formatação, compilação, testes, SaveTable, ABI C/Rust, Clippy e ícone), SDL3/OpenGL e cross-compile Android arm64.
- **Limites:** a rotina foi testada isoladamente com sua página zerada; isso não executa `SaveTable_Clear` nas 38 entradas nem `SaveData_Init`. Ainda faltam 15 inicializadores. O ID 0, `SystemData_Clear`, depende do cache RTC estar inicializado e da conversão Nitro `RTC_ConvertDateToDay`; esse contrato precisa ser ligado ao relógio de sessão antes de habilitar a rotina. Nenhuma tela ou gameplay foi executada.

## 18.58 Player_Init original na cobertura host da SaveTable (10/12/2026)

- A cobertura de inicializadores originais host-safe da SaveTable aumentou de 21 para 22 de 38 com o ID 1, `Player_Init`, alinhamento de 4 bytes.
- O build extrai da revisão fixa `pret/pokeplatinum@79f40c44924565dc1e88a498db9728f633dabe01` o corpo original de `Player_Init` e os corpos auxiliares `Options_Init`, `TrainerInfo_SetGameCode`, `TrainerInfo_Init`, `Coins_Init` e `PlayTime_Init`. Os auxiliares são renomeados localmente para evitar colisões; a lógica dos inicializadores permanece C original.
- A compilação preserva as definições upstream `GAME_VERSION=VERSION_PLATINUM` e `GAME_LANGUAGE=LANGUAGE_ENGLISH`. O sparse checkout agora inclui `game_options.c`, `trainer_info.c` e `play_time.c`, que são fontes requeridas pela extração.
- O teste da SaveTable executa o inicializador original em uma página com limites e valida os padrões originais: opções, idioma e código do jogo, moedas e tempo de jogo zerados e padding esperado.
- **Verificação:** CI [#48624756420](https://github.com/CarlosCosta07-s/Arkeon/actions/runs/48624756420): Linux e Windows passaram formatação, compilação host, testes, relatório SaveTable, ABI C/Rust e Clippy; SDL3/OpenGL e cross-compile Android arm64 passaram.
- **Limites:** isto testa `Player_Init` isoladamente sob as pré-condições de página zerada usadas pela SaveTable. Ainda faltam 16 inicializadores host-safe, `SaveTable_Clear` completo e a execução de `SaveData_Init` original. Não demonstra boot de ROM, tela de abertura ou gameplay.
## 18.60 SystemData_Clear original com conversão de dia RTC (10/12/2026)

- A ABI Nitro RTC_ConvertDateToDay foi implementada em arkeon-engine::platinum_rtc_ffi segundo o NitroSDK fixado pelo subprojects/NitroSDK.wrap: época 2000, leap-year baseado em year % 4 e validação das faixas dos campos RTC.
- SystemData_Clear (ID 0) e GameTime_Clear agora são extraídos diretamente de src/system_data.c da revisão pret/pokeplatinum@79f40c44924565dc1e88a498db9728f633dabe01 e compilados numa unidade host isolada.
- O teste standalone de arkeon-pokeplatinum usa RTC determinístico; a ponte de produção resolve os símbolos para o cache RTC original e o responder PXI da sessão do engine. A suíte RTC cobre a conversão de dia e seus limites.
- A cobertura host-safe passa de 23 para 24 dos 38 inicializadores originais. SystemData_Clear exige alinhamento host de 8 bytes nesta configuração x64.
- **Limite:** isto comprova a unidade C isolada sob ABI host e a semântica RTC implementada, não o layout serializado ARM32 do Nintendo DS. A validação de offsets/tamanhos persistidos ARM32 continua obrigatória antes de usar o tamanho host de SystemData em saves retail; SaveData_Clear/SaveData_Init continuam desligados.
## 18.70 SpecialEncounter_Init original e MT19937 compartilhado (10/12/2026)

- A unidade de SpecialEncounter_Init (ID 25) é compilada diretamente de pret/pokeplatinum na revisão pinada. A implementação chama MTRNG_Next do objeto RNG original já extraído de math_util.c; nenhum gerador alternativo foi introduzido.
- O probe verifica as duas saídas determinísticas do MT19937 original, os slots Trophy Garden, as 21 Honey Trees, RadarChainRecords, roamers, rotas recentes e demais flags zeradas.
- Os testes do initializer e do RNG ABI compartilham um Mutex de teste para não disputar o estado global do MT19937; o teste restaura os globals ao estado de power-on após a verificação.
- **Validação confirmada:** CI Linux, Windows e Android arm64 passou; testes da SaveTable, Clippy, ABI C/Rust e host SDL3/OpenGL estão verdes. A cobertura host-safe é 25/38; o layout persistido ARM32 e a ativação de SaveData_Init permanecem fora deste marco.
## 18.80 Underground_Init original com RTC e VBlank do System (10/12/2026)

- A initFunc original Underground_Init (ID 12) foi adicionada à unidade host-safe sem reescrever sua fórmula. O corpo compilado continua lendo GetCurrentDateTime e gSystem.vblankCounter originais.
- A fixture usa RTC determinístico e altera o contador do gSystem real para 0x42 sob lock compartilhado; uma guarda restaura o valor anterior ao sair do escopo.
- O probe C compara a estrutura inteira com um objeto zerado que contém somente randomSeed calculado e shouldSpawnNewBuriedObjects = TRUE, verificando também padding e ausência de escritas extras.
- **Validação confirmada:** CI Linux e Windows passou por formatação, compilação host, testes da SaveTable, ABI C/Rust e Clippy; SDL3/OpenGL compilou; Android arm64 cross-compile passou. Cobertura confirmada 26/38. O storage de `gSystem` foi isolado num objeto C sem rotinas Nitro para evitar puxar `system.c` e suas dependências ainda não ligadas no MSVC.
## 18.90 PalParkTransfer_Init original e inicialização criptografada dos seis Pokémon (10/12/2026)

- A initFunc original PalParkTransfer_Init (ID 32) é extraída de `pal_park_transfers.c`; o corpo continua zerando o bloco e chamando o Pokemon_Init original em cada slot.
- A unidade host extrai da revisão pinada os helpers LCRNG_NextFrom, EncodeData, Pokemon_EncryptData e Pokemon_Init, com símbolos locais para evitar dependência do restante pesado de pokemon.c.
- O assert de diagnóstico Pokemon_GetValue foi removido apenas da unidade isolada; o probe C compara a página MigratedPokemon inteira com uma estrutura de referência inicializada pelo Pokemon_Init original, cobrindo seis slots, metadata, padding e limite de escrita.
- **Validação confirmada:** CI Linux e Windows passou por formatação, compilação host, testes da SaveTable, ABI C/Rust e Clippy; SDL3/OpenGL compilou; Android arm64 cross-compile passou. Cobertura confirmada 27/38. O assert que dependia do amplo `Pokemon_GetValue` é omitido apenas na unidade host isolada; o probe compara a estrutura completa com seis slots inicializados pelo `Pokemon_Init` original.

## 18.61 narc.c original e FS_SeekFile sobre o NitroFS do cartucho (10/12/2026)

- **Referência Eidos:** `Project-Holon/eidos` main `279f67100a5cc5f2bccd255cd6f02e6a8a8ac4ce` (08/12/2026), `docs/files.md` ("How every reader sees it") e `docs/architecture.md` (`sdk/narc.c`). No Eidos os leitores de NARC do próprio jogo continuam sendo os originais: leem cabeçalho, BTAF e GMIF por `FS_SeekFile`/`FS_ReadFile`, e a camada FS serve os bytes do cartucho (ou o NARC mesclado de mods, montado em memória com o mesmo layout).
- **Comportamento esperado:** qualquer `NARC_*` original de Platinum lê os membros exatos do arquivo do cartucho pelo `NarcID`; seek segue o NitroSDK (destino limitado a `[0, comprimento]`; origem desconhecida, handle não aberto ou chamada sem runtime retornam FALSE e contam falha); nenhum byte vem de outro arquivo.
- **Adaptação Platinum/Arkeon:**
  - `src/narc.c` do pret na revisão fixada `79f40c44924565dc1e88a498db9728f633dabe01` passa a ser sincronizado (`scripts/sync_pokeplatinum.sh`) e compilado sem alterações por `crates/pokeplatinum/src/narc_upstream.c`; a tabela `sNarcPaths` e o enum `NarcID` são os originais. O guarda de globais do reset de máquina detectou `sNarcPaths` (array de ponteiros em seção de dados relocada) e ela foi classificada como `NeverWrittenInitializedData` (somente indexada para leitura).
  - Código próprio do Arkeon: `FS_SeekFile` exportado em `nitro_fs_ffi.rs`, ligado ao `NitroFsFileRuntime::seek_file` já existente (clamp do NitroSDK na camada `NitroFsApi`).
  - Divergência corrigida: o `FS_InitFile` do NitroSDK sobrescreve o FSFile sem checar se ele ainda representa um arquivo aberto, e o original depende disso — `NARC_GetMemberSizeByIndexPair` retorna sem `FS_CloseFile` (marcado como bug no pret) e a chamada seguinte reutiliza o mesmo endereço de pilha. O registro do Arkeon recusava esse `FS_InitFile` e o `FS_OpenFile` seguinte, de modo que leituras continuariam no handle esquecido (outro arquivo). Agora `NitroFsFileRegistry::init_file` fecha o handle órfão na sessão e o contabiliza em `reclaimed_orphan_count`. `FS_OpenFile` sobre um FSFile ainda aberto continua recusado.
  - Contador de falhas FS_* por thread (`nitro_fs_api_thread_failure_count`) para asserções independentes de testes paralelos; o contador global continua.
- **Proveniência e dados:** nenhum código do Eidos copiado. Nenhum NARC, ROM ou dado de jogo no repositório: os testes montam uma ROM sintética com `graphic/pl_font.narc` e `graphic/poketch.narc` contendo membros inventados.
- **Verificação:** `nitro_fs_ffi::tests::original_platinum_narc_reads_archive_members_from_the_bound_cartridge` (o `narc.c` original lê membros inteiros, fatias e tamanhos de dois NARCs, alternando arquivos depois do `GetMemberSize` sem close; zero falhas FS_* na thread; handles órfãos liberados), `c_fs_seek_file_clamps_like_the_nitro_sdk_and_rejects_unknown_origins`, `nitro_fs_file_registry::tests::init_over_an_unclosed_file_releases_the_orphan_handle`, guarda `every_writable_c_global_has_a_machine_reset_classification`. Suíte do workspace e Clippy em Linux x64.
- **Limites:** as variantes que alocam (`NARC_AllocAndRead*`, `NARC_ctor`/`NARC_AllocAndReadWholeMember`/`NARC_GetFileCount`) estão compiladas, mas só serão exercitadas com os heaps originais depois do InitSystem real, no incremento de fontes (`Fonts_Init`/`Font_InitManager`). Substituição de membros individuais por mods (equivalente a `sdk/vfs_narc.c` do Eidos) não existe ainda: mods hoje substituem o arquivo NARC inteiro.

## 18.62 Fontes originais: Fonts_Init e Font_InitManager sobre heaps reais (10/12/2026)

- **Referência Eidos:** `Project-Holon/eidos` main `279f67100a5cc5f2bccd255cd6f02e6a8a8ac4ce` (08/12/2026), `docs/mod-services.md` e `docs/mod-ui-text.md` ("The font"): o texto do jogo e da interface usa a fonte do próprio jogo, lida pelo acessor original; um caractere ausente aparece como `?`; mods podem substituir o arquivo de fonte.
- **Comportamento esperado:** a sequência de `NitroMain` (`Fonts_Init`; `Font_InitManager` para FONT_SYSTEM, FONT_MESSAGE e FONT_UNOWN em `HEAP_ID_APPLICATION`, acesso preguiçoso) carrega cabeçalho e larguras de `graphic/pl_font.narc` do cartucho; glifos 2bpp são expandidos para 4bpp com as cores do texto; acesso imediato e preguiçoso dão o mesmo glifo; larguras ignoram argumentos de formatação; `Font_Free` devolve toda a memória e fecha o NARC. Código fora do intervalo de glifos cai no glifo de `CHAR_QUESTION`, como no original.
- **Adaptação Platinum (pret, revisão `79f40c44924565dc1e88a498db9728f633dabe01`):**
  - `charcode.c` e `font_manager.c` compilados inteiros e sem alterações (`charcode_upstream.c`, `font_manager_upstream.c`). Os avisos do próprio código (descarte de `const`, parâmetros não usados, cobertura de `switch`, sinal) são silenciados só nessas unidades.
  - `font.c` e `text.c` inteiros puxariam TextPrinter, janelas BG, paletas e String, que ainda estão fora da fronteira. O `build.rs` gera `platinum_font_upstream.c` extraindo verbatim do upstream: o estado `FontWork`/`sFontArchiveData`/`sFontAttributes`/`work`/`sFontWork`; `Fonts_Init`, `Font_InitManager`, `Font_UseImmediateGlyphAccess`, `Font_UseLazyGlyphAccess`, `Font_Free`, `Font_TryLoadGlyph`, `Font_CalcCharArrayWidth` e `Font_GetAttribute`; de `text.c`, `sFontAttributesPtr`, a tabela de meia-linha, as cores, `Text_SetFontAttributesPtr`, `Text_GenerateFontHalfRowLookupTable` e `Text_DecompressGlyph`. Funções de `font.c` que dependem de String, paleta ou renderização entram quando essas unidades entrarem.
  - `res/fonts/pl_font.naix` é gerado de `res/fonts/pl_font.order` (somente nomes de membros, sincronizado pelo script) do mesmo modo que o `nitroarc --index` upstream. PNGs e demais assets de fonte não são sincronizados.
  - Reset de máquina: o guarda de globais detectou as 9 globais novas. `work`, `sFontWork`, `sFontAttributesPtr`, `sFontHalfRowLookupTable` e as três cores são zeradas por `Arkeon_Pokeplatinum_ResetFontUnitGlobals`; `sLoadGlyphFuncs`/`sFreeGlyphFuncs` são tabelas const de ponteiros de função, nunca escritas.
- **Origem:** nenhum código do Eidos copiado; código C original do pret; geradores, wrappers e testes próprios do Arkeon.
- **Verificação:** `platinum_font_tests::original_fonts_init_like_nitro_main_and_render_glyphs_from_the_cartridge` executa, sobre Main Arena e heaps Platinum reais e um NitroFS sintético com quatro fontes inventadas: a sequência de `NitroMain`, atributos originais, glifos lazy e imediatos comparados com a expansão 2bpp→4bpp esperada, larguras com e sem argumento de formatação, `Font_Free` com heap de aplicação de volta ao valor inicial, zero falhas FS_* na thread e nenhum arquivo aberto ao final. Mutações (largura errada, cor de sombra errada) fazem o teste falhar. Suíte do workspace (engine repetido cinco vezes) e Clippy em Linux x64.
- **Limites:** `Font_RenderText`, larguras por `String`, validação de caracteres e paletas de texto (`Font_LoadTextPalette`) dependem de `render_text.c`, `string_gf.c` e `graphics.c`, ainda não integrados. A substituição de fonte por mod funciona hoje trocando o NARC inteiro; a troca por membro (equivalente a `sdk/vfs_narc.c` do Eidos) continua pendente.

## 18.63 Closure de NitroMain: overlays e serviços de energia/reset (11/12/2026)

- **Referência Eidos:** `Project-Holon/eidos` main `c2624cf264163c4746adf4f370f443485cc692a9` (10/12/2026). Overlays seguem o contrato de `sdk/overlay.c` (detalhes em `docs/OVERLAY_RUNTIME.md`); dobra da tampa, backlight e reset são estado de plataforma controlado pelo host.
- **Comportamento implementado (código próprio do Arkeon; nenhum código do Eidos copiado):**
  - `OS_ResetSystem(p)` registra o parâmetro e solicita o reinício ao runtime (`take_platinum_reset_request`); `OS_GetResetParameter` o devolve. O `OS_InitReset` do boot seguinte preserva o parâmetro uma única vez (como a área de reset da RAM do DS); em boot frio vale 0.
  - `PM_SetBackLight` envia os utilitários 4–9 do PM pela FIFO PXI ao responder ARM7 (4/5 inferior, 6/7 superior, 8/9 ambos); alvo ou estado inválido retorna erro.
  - `PM_GoSleepMode` espera na thread do jogo até a tampa abrir, o cartão (`PM_TRIGGER_CARD`) ou o Slot-2 (`PM_TRIGGER_CARTRIDGE`) ser removido, `request_platinum_wake` ou o desligamento. O host deve publicar os snapshots de entrada em outra thread.
  - `PM_ForceToPowerOff` envia o utilitário 0x0E ao PM e marca `platinum_power_off_requested`. `CARD_IsPulledOut`/`CTRDG_IsPulledOut` refletem `publish_platinum_cartridge_removal` (padrão: presentes).
- **Verificação:** 5 testes em `platinum_power_ffi` (round-trip do parâmetro de reset e consumo único do pedido, remoção de cartão/Slot-2, espera e despertar pela tampa com thread, despertar por cartão/wake/desligamento, backlight pelo responder PM com leitura de volta). Engine 600/601; a falha `nitro_fs_ffi::original_platinum_narc_and_message_bank_decode_from_the_bound_rom_path` (`InvalidDirectoryCount(0)` na ROM sintética) já ocorre no `main` sem estas mudanças.
- **Closure:** referências diretas de `main_upstream.o` sem definição caíram de 35 para 28 (3 de runtime C: `_GLOBAL_OFFSET_TABLE_`, `__stack_chk_fail`, `abort`). Faltam: `AfterSleep`, `BeforeSleep`, `BrightnessController_*`, `ExecScreenFade`, `SetScreenColorBrightness`, `CommManager_*`, `CommSys_Update`, `NetworkError_DisplayNetworkError`, `PlayTime_*`, `SaveData_*` (6), `SoundSystem_Init/Tick`, `gOpeningCutsceneAppTemplate`, `sub_02038FFC`, `sub_02039A64`, `sub_0209A74C`.
- **Limites:** nenhuma dessas rotinas é executada por `NitroMain` ainda; `SaveData_Init` continua bloqueado pelos inicializadores `WiFiList_Init` e `PCBoxes_Init` e pela superfície de headers NitroSDK/NitroSystem exigida pelas unidades de save completas.

## 18.64 Unidades de save originais compiláveis inteiras (11/12/2026)

- **Referência Eidos:** `Project-Holon/eidos` `main` @ `c2624cf264163c4746adf4f370f443485cc692a9` (10/12/2026); o Eidos não tem headers GX genéricos nem código DWC de user data utilizáveis, portanto nada foi importado dele neste incremento.
- **Origem:** código próprio do Arkeon (shims `nitro/gx_types.h`, `nitro/wm.h`, `MATHRandContext32`, `NNSG2dPaletteData`, `NNSFndAllocator` com layout de host) + geradores em `build.rs` a partir de dados de `pret/pokeplatinum` (`game_records.txt`, `player_transitions.txt` e IDs de `res/text/*.json`; apenas nomes simbólicos, sem texto).
- **Não importado:** headers do NitroSDK/NitroSystem/DWC hospedados em repositórios de terceiros (`ntrtwl/*`), por risco de licença.
- **Verificado:** `savedata.c`, `pc_boxes.c`, `rankings.c`, `savedata_misc.c` e `wifi_list.c` passam em `cc -fsyntax-only` com a configuração acima; `cargo test -p arkeon-pokeplatinum` 149/149.
- **Não verificado / pendente:** essas unidades ainda NÃO são linkadas nem executadas; `WiFiList_Init` depende do formato proprietário de user data do DWC (`DWC_CreateUserData`/checksum), que não será inventado; `PCBoxes_Init` exige MessageLoader via NARC do cartucho.


## 18.65 Estado atualizado do primeiro boot, SaveData e overlay 77 (18/12/2026)

Esta seção substitui como estado atual os limites históricos anotados nas seções 18.63–18.64; aquelas seções continuam úteis como registro cronológico, mas não descrevem mais o HEAD.

### O que foi fechado desde os registros anteriores

- O caminho original \`SaveData_Init\` agora é executado em uma fixture host de backup flash apagado de 4 Mbit. O teste valida os descritores das 38 páginas da SaveTable, a classificação do estado de save vazio, a página DWC offline de \`WiFiList\` e a inicialização original das caixas do PC com os nomes carregados por NitroFS. Isso **não** implementa autenticação DWC/WFC ou conectividade Nintendo.
- \`WiFiList_Init\` e \`PCBoxes_Init\` não são mais bloqueios em aberto: os caminhos suportados têm bindings e probes. Não reabrir essas tarefas sem uma falha reproduzível.
- O adaptador NNS G3D já inclui parsing de modelo/draws, vínculo de materiais/recursos, upload síncrono de textura/paleta, \`SendDL\`, matrizes base SRT e execução de \`BB\`/\`BBY\` antes de submeter a matriz do node. O probe C/Rust cobre \`BB\`, \`BBY\`, base global SRT não uniforme e rejeição de base singular.
- O leitor de NSBCA \`arkeon-renderer::nsbca\` já decodifica \`BCA0/JNT0\`, expõe amostragem TRS fx32 e aplica quadros a uma cena NSBMD independente. A interpolação atual é linear entre amostras e está documentada como política do adaptador, não como prova de equivalência bit a bit com NitroSystem. Esse leitor ainda **não** alimenta \`NNSG3dAnmObj\` nem anima o sidecar usado por \`NNS_G3dDraw\`.

### Estado medido da closure de \`game_opening\`

Na auditoria Linux do CI para o commit \`4f245bc15f098b94390343ea39dff856357cf47ade93604ba125da664ef3d8dc\`:

- O partial-link dos objetos C do conjunto \`title_screen.c\` + quatro unidades \`ov77\` ainda deixa 380 símbolos indefinidos depois de resolver fontes C locais. Esse número é uma contagem do partial-link, não a closure final do processo.
- A classificação separada inspecionou 17 archives/rlibs do workspace: 213 símbolos tinham provider nominal por nome; 167 não tinham provider nominal encontrado.
- Encontrar o mesmo nome em outro archive não prova assinatura C, layout, ownership, pré-condições de heap, binding à mesma \`GameRuntime\`, nem dependências indiretas. Os 213 candidatos precisam de validação ABI e integração antes de serem considerados resolvidos.
- Os grupos sem provider incluem animação NNS/Easy3D, pipeline G3D adicional, sprites/transferências, partículas, helpers gráficos, áudio de jogo e serviços auxiliares do título. Não substituir esses providers por stubs de sucesso.

### Próximo bloqueio e critério de saída

O bloqueio imediato deixa de ser \`SaveData_Init\` e passa a ser a execução coerente da aplicação inicial:

1. Implementar/validar o caminho real de animação NNS (\`NNS_G3dAllocAnmObj\`, \`NNS_G3dAnmObjInit\`, associação ao \`NNSG3dRenderObj\`, atualização de frame e aplicação de trilhas aos nodes) usando o ABI host declarado no shim e sem tratar o parser NSBCA existente como implementação Nitro pronta.
2. Fechar os serviços gráficos usados por \`title_screen\` e \`game_opening\` apenas com implementações funcionais e contratos/fixtures por API.
3. Provar reset, ownership e unload/reload do estado das cinco unidades do overlay 77 antes de registrá-lo no loader de produção.
4. Integrar \`InitApplication\`/fila \`EnqueueApplication\`/\`RunApplication\`/\`ApplicationManager\` ao \`GameRuntime\` persistente. \`NitroMain\` segue compilado, mas ainda não é chamado pelo frontend.
5. Só então buscar o primeiro frame real; a compilação Windows/Linux/Android e as fixtures sintéticas não são evidência de tela de título.

### Verificação de plataforma

Para o commit auditado, SDL3/OpenGL, suíte de testes, ABI C/Rust e Clippy passaram em Linux e Windows. O job Android arm64 ainda estava em execução no momento desta atualização; ele é cross-compile e montagem de APK diagnóstico, não teste em dispositivo.


## 18.42 Wrappers cooperativos do scheduler Nitro e handoff C/Rust (20/12/2026)

- `OS_YieldThread` cede o run-token à próxima identidade pronta e aguarda a retomada.
- `OS_RescheduleThread` reavalia as filas; uma thread Ready de prioridade numericamente menor pode preemptar a atual.
- `OS_DisableScheduler` e `OS_EnableScheduler` implementam a profundidade aninhada e retornam a profundidade anterior; uma chamada enable em profundidade zero retorna zero, sem underflow.
- `OS_Sleep` converte o atraso em ticks DS e suspende a thread pelo scheduler/Condvar monotônica, devolvendo o token durante a espera. Não é o serviço geral `OSAlarm` nem implementa Timer 2.
- `GameRuntime::with_platinum_system_bindings` instala a binding TLS temporária da identidade que possui o token durante operações C síncronas posteriores ao InitSystem.
- A fixture C/Rust verifica a sequência aninhada do scheduler. Uma fixture adicional prepara um worker de prioridade 0 em Sleeping, marca-o Ready sem preempção, chama `OS_RescheduleThread` pelo C ABI e verifica que o worker recebe o token, conclui e devolve a execução ao launcher.

### Limites de integração contínua

O teste sintético de preempção não ativa `OS_CreateThread` nem o worker GDS: ele usa `OsThreadHostRuntime::spawn_user_task` diretamente e a ABI C apenas para chamar `OS_RescheduleThread`. O registry C host-native de `OSThread*`, a publicação guest de `OSThreadInfo`, a stack guest e as APIs de criação/wakeup/saída continuam pendentes.

`NitroMain` chama `InitSystem`, `InitVRAM`, `InitKeypadAndTouchpad`, `sub_0202419C` e `InitRTC` por conta própria. Não executar `--run-init-system` como pré-etapa na mesma máquina antes de chamar NitroMain, pois isso repetiria a inicialização global. O runner interativo deve iniciar uma sessão limpa, instalar bindings e chamar o entrypoint original uma única vez.

A closure `with_platinum_system_bindings` não é adequada para executar o loop infinito de NitroMain: manteria a sessão guest emprestada enquanto o compositor e o worker de frame precisam ler a memória. A execução contínua exige acesso da sessão em fronteiras curtas protegidas pelo run-token, com snapshots/frame buffers publicados para a janela fora do worker de jogo. Nenhuma execução real de ROM ou primeiro frame visual foi comprovada nesta etapa.

## 18.43 ABI C host-native de OSThread e publicação inicial de OSi_ThreadInfo (21/12/2026)

- Os shims C host-native agora modelam o perfil NitroSDK v4 ARM9 para `CPContext`, `OSContext`, `OSThread`, `OSThreadInfo`, `OSThreadQueue`, `OSThreadLink` e `OSMutexQueue`. O layout é medido no build pela fixture C compilada junto das unidades Platinum; no host x64, ela valida `OSContext=104`, `OSThread=272`, `OSThreadInfo=32`, e filas com dois ponteiros host. Os campos de stack que no SDK são valores `u32` continuam com largura fixa; os campos pointer/callback são ponteiros nativos. Isso é diferente do wire guest de 32 bits.
- `OS_InitThread` inicializa os registros C estáticos da launcher/idle e preenche `OSi_ThreadInfo.current`/`list` com a launcher. Os valores iniciais verificados são launcher ID 0/prioridade 16/Ready e idle ID 1/prioridade 32/Ready. O scheduler Rust mantém a launcher como Running; a enumeração C mantém o estado compatível com `OSThreadState` disponível no shim.
- O reset de máquina agora limpa `OSi_ThreadInfo` e os dois registros estáticos C; os três símbolos são classificados em `WRITABLE_UNIT_GLOBALS`. A próxima inicialização `OS_InitThread` reconstrói esses registros para a nova sessão.
- A CI #5209, SHA `ad7c533594660a459ab2f5f1ffe983734e336fffb08b1ef43d3f77b41d8fc6b5`, passou Linux, Windows e SDL3/OpenGL, além do job Android arm64 e montagem do APK diagnóstico. Ela cobre a separação wire guest/NitroFS e as medições host-native iniciais, antes da publicação de `OSi_ThreadInfo`.
- A revisão com `OSi_ThreadInfo` inicial e reset foi enviada na CI #5212, após corrigir a formatação; a validação completa dessa revisão ainda deve ser consultada no run associado ao HEAD documentado, antes de declarar o incremento fechado.

### Limites que permanecem

A publicação atual expõe somente os dois registros estáticos launcher/idle. Ainda não há registry para `OSThread*` de usuário, atualização de `OSi_ThreadInfo.current` quando o run-token muda, ABI C de `OS_CreateThread`/`OS_WakeupThreadDirect`/`OS_ExitThread`, filas/join/destrutores, nem `OSThreadInfoWire` alocado em guest e publicado em `OSSystemWork.threadinfo_mainp`. Não foi implementada troca de contexto ARM nem associação entre a stack Nitro guest e a stack nativa do worker. O worker GDS de rede continua fora do caminho PC offline. NitroMain não foi chamado e nenhum primeiro frame visual foi produzido.

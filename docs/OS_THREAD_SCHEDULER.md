# Núcleo de scheduler de threads host

## Referência de comportamento

A implementação foi iniciada depois de revisar:

- Eidos \`main\`, HEAD \`f24aabffc38dd254894c0b0685ad17bbb1b7d467\`, especialmente \`docs/boot.md\` e \`docs/runtime.md\`.
- Contrato público NitroSDK para \`OS_InitThread\`, \`OS_CreateThread\`, \`OS_WakeupThread\`, \`OS_SleepThread\`, \`OS_YieldThread\`, \`OS_DisableScheduler\` e \`OS_EnableScheduler\`.
- Código de Platinum fixado pelo Arkeon em \`79f40c44924565dc1e88a498db9728f633dabe01\`.

A referência comportamental do Eidos confirma que o loop de \`NitroMain\` precisa continuar sendo o fluxo do jogo e que a espera por IRQ/VBlank deve permitir que o host avance o sistema quando o jogo estiver bloqueado. A implementação Arkeon é própria; nenhum scheduler, código, estrutura, fixture ou ferramenta Eidos foi copiado.

## Primeira fatia implementada

O módulo \`arkeon_ds_services::os_thread\` fornece um núcleo determinístico em Rust:

- cria a thread launcher com prioridade 16 e a idle com prioridade 32;
- inicia a launcher como corrente e deixa a idle pronta;
- cria threads de usuário em \`Sleeping\`, exigindo wakeup explícito;
- mantém filas de prontidão separadas por prioridade;
- seleciona primeiro a menor prioridade numérica;
- permite wakeup, preempção por prioridade superior, sleep, yield e encerramento de threads de usuário;
- preserva launcher/idle como threads do sistema;
- implementa o contador aninhado de desabilitação do scheduler;
- usa IDs monotônicos e snapshots sem expor ponteiros host.

A seleção de threads de mesma prioridade nesta primeira fatia usa a ordem de entrada na fila pronta e o yield move a corrente para o fim. A regra exata de inserção da lista interna Nitro para todas as combinações de criação, wakeup, sleep e prioridade ainda precisa de confirmação antes de declarar paridade integral. Os testes atuais verificam a política do modelo Arkeon e as transições explícitas, não comparam com o driver Nitro em execução.

## Limites intencionais desta etapa

Este núcleo **não**:

- cria \`std::thread\`, stacks ou contextos hospedeiros;
- O núcleo determinístico isolado não transfere o token entre threads reais; essa responsabilidade é do coordenador host descrito abaixo.
- executa a thread idle nem liga o Halt ao produtor VBlank;
- define o layout C de \`OSThread\`/ \`OSThreadQueue\`;
- ainda não exporta `OS_CreateThread`, `OS_WakeupThreadDirect`, `OS_ExitThread`, `OS_SetThreadPriority` por ponteiro nem as filas C de sleep/wakeup/join. `OS_Sleep` temporizado, `OS_YieldThread`, `OS_RescheduleThread`, `OS_DisableScheduler` e `OS_EnableScheduler` já possuem wrappers host; o prefixo `OS_InitThread`/`OS_IsThreadAvailable` é descrito na seção final deste documento;
- Não substitui a ABI C completa de OS_WaitIrq; a integração cooperativa da espera IRQ para threads vinculadas está descrita abaixo.
- declara \`OS_Init\` operacional.

A integração real deve manter uma única thread do jogo executando por vez, entregar interrupções em pontos permitidos e acordar as threads corretas por prioridade. O próximo incremento é o registro host-native de `OSThread*` e a ABI C de criação/wakeup/saída/fila, preservando a estrutura wire guest de 32 bits. O idle pump e o produtor de VBlank/IRQ precisam então ser ligados ao loop de jogo.

## Validação CI da primeira fatia

A revisão que contém o núcleo do scheduler foi validada no run 2015:

- Linux: formatação, testes do workspace, SaveTable, ABI C/Rust, Clippy e SVG passaram.
- Windows: os mesmos passos passaram.
- Android arm64: compilação cruzada do runtime e das crates de compatibilidade passou.

Execução: https://github.com/CarlosCosta07-s/Arkeon/actions/runs/47480864714

Isso confirma compilação e testes automatizados nas configurações listadas; não significa que o scheduler esteja conectado ao loop de Platinum, nem que o jogo tenha sido executado em aparelho Android.

## Filas de espera

A revisão seguinte acrescenta \`OsThreadQueueId\` e filas de espera identificadas por sessão:

- \`create_wait_queue\` cria uma fila vazia após a inicialização do núcleo.
- \`sleep_current_on_queue\` põe a thread corrente em Sleeping e registra a associação à fila.
- \`wake_queue\` remove todos os waiters da fila, passa os válidos para Ready e executa uma única seleção por prioridade.
- \`wake_thread\` continua sendo o caminho de wakeup direto; se a thread aguardava numa fila, remove a identidade dessa fila antes de torná-la Ready.
- Snapshots expõem a fila de espera sem compartilhar ponteiros ou objetos mutáveis.

Isso modela a semântica central de OS_SleepThread/OS_WakeupThread e OS_WakeupThreadDirect; não implementa os layouts ou a ABI C Nitro. As filas ainda são estruturas Rust. O coordenador host acrescenta um run token cooperativo entre threads Rust, mas não cria as threads/stacks nem fornece ainda a ABI C OSThread.

Referências comportamentais consultadas antes desta subetapa: Eidos \`docs/boot.md\` e \`docs/runtime.md\`, HEAD \`f24aabffc38dd254894c0b0685ad17bbb1b7d467\`. A implementação das filas e do scheduler foi escrita independentemente em Rust. Os detalhes de empate de prioridade e as regras de filas Nitro mais específicas ainda devem ser validados contra o SDK fixado antes de declarar paridade integral.

## Handoff cooperativo entre threads host

A subetapa seguinte acrescenta \`OsThreadHostRuntime\`, que coloca o núcleo de scheduler atrás de \`Arc<Mutex<_>>\` e \`Condvar\`. O host cria uma thread Rust por thread de jogo, chama \`wait_for_turn\` antes de executar sua rotina e entrega o token nos pontos explícitos de sleep, wakeup, yield ou término.

O coordenador:
- mantém o ID corrente como único proprietário do token;
- exige que operações de scheduler sejam chamadas pela identidade corrente;
- acorda o host thread selecionado e bloqueia a thread que cedeu o token até ela voltar a ser selecionada;
- usa \`wake_queue\` para acordar waiters e permitir que a prioridade selecione quem recebe o token;
- rejeita operações por threads sem token e tentativas de retomar uma identidade terminada.

Testes concorrentes criam uma thread host real de Rust, entregam o token a ela, fazem-na dormir numa fila, acordam-na novamente e verificam seu término e o retorno do token à launcher.

**Limites importantes:** o coordenador não cria as threads ou suas stacks; o chamador ainda deve criá-las e associá-las aos IDs. Ele não interrompe código arbitrário de forma assíncrona, não implementa layouts/ABI OSThread e não fornece o idle/Halt event pump. A ponte OS_WaitIrq/OS_WaitVBlankIntr já usa o handoff em threads vinculadas; ainda falta associar automaticamente as threads ao bootstrap do jogo e fornecer o produtor de VBlank/Timer. Portanto, não exporta ainda OS_Init nem declara o boot completo.

A referência Eidos foi revisada novamente antes da implementação: \`docs/boot.md\` e \`docs/runtime.md\`, HEAD \`f24aabffc38dd254894c0b0685ad17bbb1b7d467\`. Ela descreve um único token entre threads host e handoff nos limites de \`OS_SleepThread\`, \`OS_WakeupThread\`, \`OS_YieldThread\` e fim de interrupção. O Arkeon implementa um coordenador Rust próprio, sem copiar código, estruturas ou mecanismos internos do Eidos.

## Validação CI do handoff cooperativo

Run 2021: https://github.com/CarlosCosta07-s/Arkeon/actions/runs/47481687747

- Linux: formatação, testes do workspace, SaveTable, ABI C/Rust, Clippy e SVG passaram.
- Windows: os mesmos passos passaram.
- Android arm64: compilação cruzada do runtime e das crates de compatibilidade passou.

A CI valida o coordenador host e a ponte cooperativa OS_WaitIrq em threads explicitamente vinculadas; ainda não conecta essas threads ao bootstrap/callsites de NitroMain, nem fornece o event pump de VBlank/Timer.


## Integração inicial de IRQ com o token de execução

As threads host podem ser associadas a uma identidade Nitro e à fila IRQ da sessão. OS_WaitIrq e OS_WaitVBlankIntr em threads vinculadas passam a dormir na fila Nitro e liberar o token. Quando uma thread vinculada publica uma flag, o scheduler acorda os waiters e entrega o token conforme a prioridade.

A checagem do latch e a transição para Sleeping são sincronizadas pelo lock do scheduler. O produtor publica a flag e libera o lock do latch antes de acordar a fila. O fallback Condvar continua para chamadas host sem binding.

O produtor de eventos ainda deve possuir o token como thread vinculada. Não existe event/idle-Halt pump, produtor automático de VBlank, ABI OSThread nem associação automática de NitroMain.


## Validação CI da integração IRQ/run token

Run 2025: https://github.com/CarlosCosta07-s/Arkeon/actions/runs/47482454787

Linux e Windows passaram por formatação, workspace tests, SaveTable, ABI C/Rust, Clippy e SVG. O teste concorrente de handoff IRQ foi executado nas duas plataformas. Android arm64 passou na compilação cruzada do runtime e das crates de compatibilidade. Não houve execução em dispositivo Android nem boot de Platinum.


## Thread host Idle e halt hook

A revisão atual reconsultada do Eidos (`f24aabffc38dd254894c0b0685ad17bbb1b7d467`) confirma que o host precisa de um contexto idle capaz de executar o halt hook enquanto as threads do jogo estão em espera. O Arkeon acrescenta `OsThreadHostRuntime::spawn_idle_halt_hook`, que cria a thread host dedicada à identidade `Idle` e só chama a callback enquanto o scheduler lhe entrega o run token.

Quando um IRQ publicado pelo Idle acorda threads de jogo, `wake_queue_deferred` permite selecionar o waiter sem bloquear o produtor idle até a identidade Idle voltar a ser selecionada. Depois de concluir o hook, o host idle aguarda novamente o token. `OsThreadIdlePump` é o handle RAII que encerra essa thread.

Isso completa o participante host idle e o mecanismo de hook em Rust, mas não equivale a uma implementação C de `OS_Halt`, não integra automaticamente NitroMain e não substitui a ABI/layout de OSThread/OSThreadQueue. Ver também [docs/IDLE_FRAME_PUMP.md](IDLE_FRAME_PUMP.md).
## Prefixo Nitro OS_InitThread (08/12/2026)

O Arkeon exporta `OS_InitThread` e `OS_IsThreadAvailable` pela ABI C com binding por sessão. A sessão mantém o `OsThreadHostRuntime` e inicializa o scheduler uma única vez. IDs estão alinhados ao NitroSDK: launcher ID 0 (prioridade 16, Running), idle ID 1 (prioridade 32, Ready) e primeiro ID de usuário 2. A fixture C verifica indisponibilidade inicial, disponibilidade posterior e idempotência.

A composição pós-exceção foi estendida para `MI_Init → OS_InitVAlarm → OSi_InitVramExclusive → OS_InitThread`. Isso inicializa somente launcher/idle host; não publica a estrutura `OSThreadInfo` C nem os campos de ponteiro em `OSSystemWork`, e não cria automaticamente a thread host idle de halt.

A auditoria da revisão Platinum fixada encontrou um único callsite de `OS_CreateThread`/`OS_WakeupThreadDirect` em `lib/gds/src/ov61_0222D498.c`. O worker (`ov61_0222D540` → `ov61_0222D040`) usa `OS_Sleep` por meio de `ov61_0222DB8C`. Portanto, a próxima ABI precisa associar o ponteiro C `OSThread*` à identidade Rust, criar a thread host com run-token e implementar `OS_Sleep` temporizado para liberar a launcher durante a espera. Não ativar o worker somente com `OS_CreateThread`/`OS_WakeupThreadDirect`: sem o sleep correto ele pode reter o token e travar o jogo.

Continuam pendentes: layout C `OSThread`/`OSThreadQueue`/`OSThreadInfo`, publicação de `OSSystemWork.threadinfo_mainp`, `OS_CreateThread`, `OS_WakeupThreadDirect`, `OS_ExitThread`, `OS_Sleep`, produtor VBlank/IRQ para o idle pump e integração persistente ao `NitroMain`. Nenhum boot jogável foi demonstrado.

## Validação CI do prefixo OS_InitThread

O commit de código `7f746ecc70ac` passou em Linux e Windows (formatação, testes do workspace, SaveTable, ABI C/Rust e Clippy), SDL3/OpenGL host e compilação cruzada Android ARM64. Execução: https://github.com/CarlosCosta07-s/Arkeon/actions/runs/48145208671. Essa aprovação valida o prefixo host e a prova C/Rust; não valida OS_CreateThread, OS_Sleep, o idle pump nem o boot do jogo.


## Incremento de 20/12/2026 — ABI de yield, prioridade e bloqueio aninhado

O binding host exporta agora `OS_YieldThread`, `OS_DisableScheduler` e `OS_EnableScheduler` e `OS_RescheduleThread`. As três operações consultam a identidade Nitro vinculada por TLS e recusam chamadas sem token/identidade válidos. O yield cede o token e aguarda a retomada; o disable/enable mantêm a profundidade de bloqueio no scheduler da sessão. As funções C de enable/disable retornam a profundidade anterior, incluindo o caso de `OS_EnableScheduler` sem bloqueio ativo, que retorna zero sem underflow. A fixture C verifica a sequência de profundidades `0 → 1 → 2 → 1 → 0` e uma chamada adicional no estado zero.

A operação host `set_thread_priority` também passou a validar o chamador, atualizar a fila e aguardar a retomada se a nova prioridade causar preempção. O worker idle continua protegido contra mudança de prioridade.

## Layout wire de OSThread

O wire guest da revisão Nitro v4 agora usa alinhamento de palavra de 4 bytes. O `CPContext` é representado por pares `u32` para os três valores de 64 bits, mantendo tamanho `0x1C`; `OSContext` mede `0x64`; `OSThread` mede `0xC0`; e `OSThreadInfo` mede `0x10`. Asserções Rust e a fixture C compartilham a verificação dos offsets conhecidos, incluindo `state=0x64`, `link=0x7C`, `joinQueue=0x9C` e `systemErrno=0xBC`.

Esse tipo é exclusivamente o wire de endereços guest de 32 bits. O shim C host-native separado agora descreve `OSThread`, `OSThreadQueue`, `OSThreadLink`, `OSMutexQueue` e `OSThreadInfo` com ponteiros nativos; a fixture medida no host x64 confirma `OSContext=104`, `OSThread=272` e `OSThreadInfo=32`. Não passe um `OsThreadWire*` de 32 bits como `OSThread*` host-native.

## Próximo limite real

O único callsite atual encontrado para `OS_CreateThread`/`OS_WakeupThreadDirect` em Platinum está no worker de rede GDS (`ov61_0222D54C`); o fluxo inicial PC usa o adaptador offline e não deve ativar esse worker de rede. O callsite continua sem ABI host: não é suficiente criar um `std::thread`, pois a função C deve receber as bindings guest/NitroFS/IRQ e o token de execução da sessão correta. `OS_ExitThread`, filas/join/destrutores e o lifetime do objeto C precisam ser integrados juntos antes de liberar essa chamada.

A barreira maior para executar `NitroMain` permanece a posse da memória guest: a closure atual de bindings de sistema mantém uma referência mutável exclusiva durante a chamada C, enquanto o worker de display e o compositor Winit precisam acessar a mesma sessão em fronteiras curtas. A próxima arquitetura precisa permitir bindings TLS por thread apoiados em acesso exclusivo de curta duração, sincronizado com o run-token, sem manter um empréstimo de `GuestMemorySession` pelo tempo de vida do loop infinito. Até isso existir, o `NitroMain` não deve ser chamado dentro do host window.


## Incremento de 20/12/2026 — layout guest e wrappers de scheduler

O `OS_Init` original inicializa o scheduler host através de `OS_InitThread`; o `GameRuntime` vincula a identidade corrente por TLS para chamadas C síncronas posteriores sob `with_platinum_system_bindings`. O runtime exporta agora:

- `OS_YieldThread`: cede o token e aguarda que a thread seja selecionada novamente.
- `OS_RescheduleThread`: reavalia a fila e só troca quando há uma thread pronta de prioridade superior.
- `OS_DisableScheduler`/`OS_EnableScheduler`: contador aninhado; a ABI retorna a profundidade anterior, e um enable adicional no estado zero retorna zero sem underflow.
- `OS_Sleep`: espera temporizada e devolve o token durante a suspensão.

A fixture C exercita as profundidades `0 → 1 → 2 → 1 → 0` e chama `OS_RescheduleThread` sem waiter de prioridade superior. Essas funções recusam operação sem TLS/thread Nitro vinculada válida.

O wire guest foi corrigido para usar alinhamento de 4 bytes em host x64: `OsCpContextWire=0x1C`, `OsContextWire=0x64`, `OsThreadWire=0xC0` e `OsThreadInfoWire=0x10`. A fixture C e os tipos Rust comparam também os offsets de campos como `state=0x64`, `link=0x7C`, `joinQueue=0x9C` e `systemErrno=0xBC`.

**Separação obrigatória:** `OsThreadWire` guarda endereços guest de 32 bits e serve para validar o mapa DS. Ele não é um `OSThread*` nativo no host x64. A estrutura C host-native já existe e sua ABI é medida pelo compilador C; ainda faltam a tabela de lifetime/identidade para `OSThread*` de usuário, a sincronização de `OSi_ThreadInfo.current` com o run-token e as APIs C de criação/wakeup/saída. Não se deve exportar uma implementação superficial de `OS_CreateThread`/`OS_WakeupThreadDirect`.

O `GameRuntime` também instala o binding TLS da identidade que possui o token durante operações C síncronas posteriores a InitSystem. Isso não resolve a execução de `NitroMain`: uma closure longa manteria a memória guest emprestada enquanto o compositor e o worker de frame precisam acessá-la. A futura execução contínua exige fronteiras de acesso protegidas pelo run-token, com snapshots de display publicados quando a thread de jogo cede a execução.

## Incremento de 21/12/2026 — ABI C host-native e OSi_ThreadInfo inicial

Os shims C agora descrevem separadamente o layout host-native do NitroSDK v4: `CPContext`, `OSContext`, `OSThread`, `OSThreadInfo`, `OSThreadQueue`, `OSThreadLink` e `OSMutexQueue`. Uma fixture C compilada pelo mesmo compilador das unidades Platinum mede `sizeof`, `_Alignof` e offsets; em x64, confirma `OSContext=104`, `OSThread=272`, `OSThreadInfo=32` e filas nativas com dois ponteiros. Esses valores não substituem o wire guest de 32 bits, que continua com `OSThread=0xC0` e `OSThreadInfo=0x10`.

`OS_InitThread` agora inicializa também os objetos C estáticos launcher e idle e publica a cabeça/current inicial em `OSi_ThreadInfo`. A launcher tem ID 0/prioridade 16 e a idle ID 1/prioridade 32. O reset de máquina limpa `OSi_ThreadInfo` e ambos os registros C para que a próxima sessão comece do estado de power-on. O teste C/Rust verifica os ponteiros, estados, IDs, prioridades e tamanhos.

**Limite atual:** os objetos C estáticos cobrem apenas o prefixo inicial. Ainda não existe registry dos `OSThread*` de usuário, a atualização de `OSi_ThreadInfo.current` nos handoffs, a publicação guest via `OSSystemWork.threadinfo_mainp`, nem `OS_CreateThread`/`OS_WakeupThreadDirect`/`OS_ExitThread` e filas C. A thread host e sua stack continuam distintas da stack guest; o primeiro boot de Platinum não está concluído.

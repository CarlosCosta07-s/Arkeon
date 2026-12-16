# Idle/Halt frame pump do Arkeon

## Referência comportamental

A revisão consultada do Eidos é `c2624cf264163c4746adf4f370f443485cc692a9`, em particular:

- `docs/boot.md`
- `docs/runtime.md`
- `sdk/os_interrupt.c`
- `sdk/os_thread.c`
- `demo/eidos_boot.c`
- `engine/frame/frame.c`

O comportamento importante para o Arkeon é que o loop de gameplay continua no `NitroMain`. Quando as threads do jogo esperam por IRQ, o contexto idle executa o halt hook: o host faz passar um frame, atualiza os periféricos, prepara/commita VBlank e renderiza; quando o hook retorna, o OS trata a IRQ e seleciona a thread acordada. Não existe um segundo loop que avance a lógica do jogo.

## Implementação Rust

### Thread idle

`OsThreadHostRuntime::spawn_idle_halt_hook` cria uma thread host dedicada à identidade Nitro `Idle`. Ela espera até receber o run token e executa a callback somente enquanto o scheduler identifica o Idle como corrente.

A callback deve retornar depois de um ciclo de Halt. Se um IRQ acordar uma thread de jogo, `wake_queue_deferred` deixa o scheduler selecionar essa thread sem bloquear o produtor idle à espera de recuperar o token. Ao fim do hook, a thread idle volta a aguardar sua próxima seleção.

O handle `OsThreadIdlePump` controla o encerramento da thread host.

### Frames, IF e tomada de IRQ

`IdleFramePump` usa `ScanlineClock` e a razão exata do clock DS. Depois de inicializar DISPSTAT/VCOUNT na linha 0, percorre alternadamente o deadline HBlank e o início da scanline seguinte. A ordem do boot segue o fluxo observado no Eidos (`docs/boot.md` e `docs/runtime.md`, HEAD `c2624cf264163c4746adf4f370f443485cc692a9`):

1. aguardar o prazo absoluto da próxima borda HBlank ou início de scanline;
2. amostrar Timer 3 e levantar o pedido IF caso um overflow esteja pendente, sem executar o handler;
3. publicar DISPSTAT/VCOUNT para a borda física; os enables guest determinam quais pedidos IF são gerados;
4. na linha 192, atualizar os serviços da plataforma, confirmar o vídeo e renderizar o frame;
5. retornar da callback de halt;
6. só então o dispatcher toma os pedidos IF habilitados por IE/IME, chama os handlers registrados e acorda waiters;
7. depois que o dispatcher termina, Idle cede o run token às threads prontas por prioridade.

`GameRuntime::prepare_vblank_after_render` prepara o quadro e levanta o pedido IF; `dispatch_pending_platform_irqs` toma os pedidos depois do retorno do halt. Os handlers C, como `VBlankIntr`, publicam as flags que acordam as threads do jogo. O scheduler usa wakeup diferido durante o dispatcher para que NitroMain não execute no meio do handler. `signal_vblank_after_render` e `FrameDriver` permanecem como caminhos imediatos/headless controlados e não substituem o fluxo de boot.

### Estado temporal dos registradores de vídeo

`DsDisplayMemory::update_scanline_timing` atualiza o DISPSTAT/VCOUNT do engine principal a partir de uma posição validada. `GuestMemorySession::update_display_timing` expõe esse estado pela sessão e `GameRuntime::update_platinum_display_timing` transforma as bordas com enable ativo em pedidos IF. A função de runtime não chama handlers: o dispatcher continua responsável por tomar os pedidos depois do retorno do halt hook.

Esse caminho agora é chamado pelo `IdleFramePump` em cada deadline enquanto a thread Nitro Idle possui o run token. O relógio percorre HBlank e início de linha em ordem, recupera bordas em atraso e reancora depois de pausas longas. Isso significa que o produtor temporal ainda fica parado quando uma thread de jogo conserva o token sem ceder ao Idle; um produtor independente é necessário para modelar o display continuamente enquanto NitroMain executa. Ainda não foi validado com NitroMain real; não se deve declarar HBlank/VCOUNT funcionais no boot até conferir os enables DISPSTAT e medir as IRQs em execução.

### Timer 3

O pump chama `request_host_timer3_irq` enquanto Idle possui o token. O overflow gera um pedido IF latched, não uma chamada direta ao handler. Se IE/IME bloquearem a tomada, o pedido permanece pendente. Quando o dispatcher efetivamente entrega Timer 3, `mark_host_timer3_irq_delivered` limpa o estado pendente do tracker.

A amostragem agora ocorre em cada borda sub-frame do display. Isso permite detectar overflow enquanto o host processa o tempo de scanline, mas não simula registradores TM3 físicos. Antes de `Timer_Start`, `NotStarted` é esperado e ignorado.

## Limites atuais

- O pump continua sendo uma API do engine e ainda não está ligado ao caminho de inicialização da aplicação.
- A callback de plataforma ainda precisa fornecer entrada, amostragem touch, trabalho ARM7/IPC, composição/renderização e demais periféricos.
- O produtor de scanlines está ligado ao idle pump; a validação restante é com NitroMain real, medição de jitter/CPU e confirmação de starvation/ordem de IRQ.
- A cadeia real de `OS_Halt`, `OS_WaitIrq`, `VBlankIntr` e `NitroMain` ainda não está conectada de ponta a ponta.
- A ABI C/layout de `OSThread` e `OSThreadQueue` ainda está pendente.
- Os quatro `SysTaskManager` já têm modelo Rust, ABI C host-native, probe C/Rust, alocação na arena Main e guard de binding; a conexão aos campos `gSystem` e aos callsites originais ainda não foi feita.
- Não existe ainda primeiro boot reproduzível de Platinum nem janela de jogo operacional.

O objetivo desta etapa é estabelecer o caminho de execução do host de forma testável, não declarar o boot terminado.


### Waiter de plataforma

No Windows, `IdleFramePump::start` seleciona `WindowsHighResolutionFrameWaiter`. O waiter cria um waitable timer uma vez, reutiliza o mesmo HANDLE em cada deadline e o fecha no teardown. Se a API high-resolution não existir, tenta um waitable timer comum; se a criação/configuração falhar, usa `thread::sleep`.

No Linux e Android, `IdleFramePump::start` seleciona `PosixMonotonicFrameWaiter`. Ele usa `clock_gettime(CLOCK_MONOTONIC)` e `clock_nanosleep` com `TIMER_ABSTIME`, repetindo `EINTR` com o mesmo deadline; `thread::sleep` é fallback em erro. Os testes unitários cobrem a aritmética de deadline, mas não medem jitter, precisão ou consumo do sistema.

Esses waiters melhoram a espera por deadline dentro do pump; não fazem o pump rodar enquanto o scheduler mantém uma thread guest diferente de Idle como corrente. A temporização sub-frame também não equivale à precisão do hardware DS até haver medições em cada plataforma.

### Snapshot VAlarm

Depois que `OS_InitVAlarm` inicializa o subsistema de uma sessão, cada chamada válida de `GuestMemorySession::update_display_timing` também publica o índice de frame e o VCOUNT no snapshot VAlarm dessa mesma sessão. Antes da inicialização, as atualizações do display não alteram o estado VAlarm. Isso prepara a referência de tempo para um agendador futuro, mas ainda não há fila de callbacks VAlarm nem implementação de `OS_SetVAlarm`/cancelamento; portanto não se deve tratar a sincronização do snapshot como alarmes verticais funcionais.


### Entrega IRQ nos pontos seguros do guest

Os pedidos IF produzidos pelo pump podem agora ser tomados também quando o guest sai de uma seção com IRQs mascaradas ou habilita uma fonte: `OS_RestoreInterrupts`, `OS_EnableInterrupts`, `OS_EnableIrq`, `OS_RestoreIrq`, `OS_EnableIrqMask` e `OS_SetIrqMask` chamam o dispatcher de ponto seguro. O dispatcher exige CPSR IRQ desmascarado, IME habilitado e IE da fonte; executa os handlers C registrados e só depois publica as flags C/acorda waiters. Um guard TLS impede reentrada durante um handler. Se IRQ18 ainda usa o handler vazio default, ela permanece pendente para o fallback PXI do `GameRuntime`.

Esse caminho só entrega pedidos que já estejam latched. Não cria bordas temporais novas enquanto NitroMain está executando. O produtor scanline independente do token Idle ainda é trabalho pendente.

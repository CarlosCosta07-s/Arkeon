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

`IdleFramePump` usa `FramePacer` e a razão exata do clock DS, sem arredondar um período e acumulá-lo a cada frame. A ordem do boot segue o fluxo observado no Eidos (`docs/boot.md` e `docs/runtime.md`, HEAD `c2624cf264163c4746adf4f370f443485cc692a9`):

1. esperar o prazo absoluto do próximo frame;
2. consultar Timer 3 e, se houver overflow, levantar o pedido IF sem executar o handler;
3. atualizar serviços/periféricos da plataforma por `begin_frame`;
4. confirmar o estado visual do VBlank e renderizar;
5. retornar da callback de halt;
6. só então o dispatcher toma os pedidos IF habilitados por IE/IME, chama os handlers registrados e acorda waiters;
7. depois que o dispatcher termina, Idle cede o run token às threads prontas por prioridade.

`GameRuntime::prepare_vblank_after_render` prepara o quadro e levanta o pedido IF; `dispatch_pending_platform_irqs` toma os pedidos depois do retorno do halt. Os handlers C, como `VBlankIntr`, publicam as flags que acordam as threads do jogo. O scheduler usa wakeup diferido durante o dispatcher para que NitroMain não execute no meio do handler. `signal_vblank_after_render` e `FrameDriver` permanecem como caminhos imediatos/headless controlados e não substituem o fluxo de boot.

### Estado temporal dos registradores de vídeo

`DsDisplayMemory::update_scanline_timing` atualiza o DISPSTAT/VCOUNT do engine principal a partir de uma posição validada. `GuestMemorySession::update_display_timing` expõe esse estado pela sessão e `GameRuntime::update_platinum_display_timing` transforma as bordas com enable ativo em pedidos IF. A função de runtime não chama handlers: o dispatcher continua responsável por tomar os pedidos depois do retorno do halt hook.

Esse caminho ainda é uma API explícita, não um produtor automático. O `IdleFramePump` continua esperando o prazo de frame, e ainda não percorre os deadlines de HBlank/início de scanline. Logo, não se deve declarar HBlank/VCount funcionais no boot até conectar o relógio sub-frame e testar atrasos/recuperação de bordas.

### Timer 3

O pump chama `request_host_timer3_irq` enquanto Idle possui o token. O overflow gera um pedido IF latched, não uma chamada direta ao handler. Se IE/IME bloquearem a tomada, o pedido permanece pendente. Quando o dispatcher efetivamente entrega Timer 3, `mark_host_timer3_irq_delivered` limpa o estado pendente do tracker.

A amostragem atual ocorre uma vez por ciclo idle/frame; isso não afirma precisão sub-frame nem simula os registradores TM3 físicos. Antes de `Timer_Start`, `NotStarted` é esperado e ignorado.

## Limites atuais

- O pump é uma API do engine, ainda não está ligado ao caminho de inicialização da aplicação.
- A callback de plataforma ainda precisa fornecer entrada, amostragem touch, trabalho ARM7/IPC, composição/renderização e demais periféricos.
- O produtor de scanlines ainda não está ligado ao idle pump; os providers DISPSTAT/VCOUNT e o enfileiramento de IF precisam ser acionados pelo host.
- A cadeia real de `OS_Halt`, `OS_WaitIrq`, `VBlankIntr` e `NitroMain` ainda não está conectada de ponta a ponta.
- A ABI C/layout de `OSThread` e `OSThreadQueue` ainda está pendente.
- Os quatro `SysTaskManager` já têm modelo Rust, ABI C host-native, probe C/Rust, alocação na arena Main e guard de binding; a conexão aos campos `gSystem` e aos callsites originais ainda não foi feita.
- Não existe ainda primeiro boot reproduzível de Platinum nem janela de jogo operacional.

O objetivo desta etapa é estabelecer o caminho de execução do host de forma testável, não declarar o boot terminado.

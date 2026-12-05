# Idle/Halt frame pump do Arkeon

## Referência comportamental

A revisão atual consultada do Eidos é `f24aabffc38dd254894c0b0685ad17bbb1b7d467`, em particular:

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

### Frames e VBlank

`IdleFramePump` usa `FramePacer` e a razão exata do clock DS, sem arredondar um período e acumulá-lo a cada frame. Sua ordem é:

1. esperar o prazo absoluto do próximo frame;
2. consultar o Timer 3;
3. se a IRQ do Timer 3 acordar uma thread de jogo, devolver o token e preservar o prazo do VBlank ainda não concluído;
4. atualizar os serviços/periféricos da plataforma por `begin_frame`;
5. avançar o contador de frame, confirmar VBlank, renderizar e só então sinalizar/despachar a IRQ.

`GameRuntime::signal_vblank_after_render` é o caminho usado pelo pump. `signal_vblank_with_commit` e `FrameDriver` permanecem disponíveis para fluxos host/headless controlados, mas o `FrameDriver` não substitui o loop original de Platinum.

### Timer 3

O pump chama `poll_host_timer3_irq` enquanto o Idle possui o token. Antes de `Timer_Start`, `NotStarted` é esperado e ignorado. Se o overflow for despachado e o scheduler selecionar outra thread, o pump retorna sem consumir o VBlank daquele ciclo. Erros de polling diferentes de `NotStarted` ficam disponíveis em `last_timer_error`.

A consulta é feita uma vez por ciclo idle/frame; isso não afirma precisão sub-frame nem simula o registrador TM3 físico.

## Limites atuais

- O pump é uma API do engine, ainda não está ligado ao caminho de inicialização da aplicação.
- A callback de plataforma ainda precisa fornecer entrada, amostragem touch, trabalho ARM7/IPC, composição/renderização e demais periféricos.
- A cadeia real de `OS_Halt`, `OS_WaitIrq`, `VBlankIntr` e `NitroMain` ainda não está conectada de ponta a ponta.
- A ABI C/layout de `OSThread` e `OSThreadQueue` ainda está pendente.
- Os quatro `SysTaskManager` de Platinum possuem agora um modelo Rust separado; seus callsites e ABI C ainda não foram conectados.
- Não existe ainda primeiro boot reproduzível de Platinum nem janela de jogo operacional.

O objetivo desta etapa é estabelecer o caminho de execução do host de forma testável, não declarar o boot terminado.

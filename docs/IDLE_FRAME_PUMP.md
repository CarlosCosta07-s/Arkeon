# Relógio de display e despacho IRQ do Arkeon

## Referência comportamental

A revisão consultada do Eidos é `c2624cf264163c4746adf4f370f443485cc692a9`, em particular:

- `docs/boot.md`
- `docs/runtime.md`
- `sdk/os_interrupt.c`
- `sdk/os_thread.c`
- `demo/eidos_boot.c`
- `engine/frame/frame.c`

O contrato principal continua sendo: NitroMain é o único loop de gameplay; o host não pode avançar a lógica do jogo em um segundo loop paralelo. O Arkeon separa agora a passagem do tempo da identidade Nitro Idle, porque o scheduler pode manter uma thread guest executando enquanto o display físico continua avançando.

## Implementação host

### Worker independente de display

`IdleFramePump::start` cria dois workers com responsabilidades distintas:

1. `arkeon-display-clock` é uma thread host independente do token Nitro. Ela usa `ScanlineClock` e os deadlines absolutos DS para percorrer as bordas de início de scanline e HBlank. Em cada borda, chama `GameRuntime::update_platinum_display_timing`, que atualiza DISPSTAT/VCOUNT da sessão e apenas levanta os pedidos IF habilitados pelos bits reais de DISPSTAT.
2. O hook da identidade Nitro `Idle` não avança relógio nem renderiza. Ele espera por `IdleWakeSignal`, um sinal latched entre o worker temporal e o scheduler. Quando Idle recebe o token e há sinal, o hook retorna; o callback de retorno despacha os pedidos IF e Idle cede o token depois que os handlers terminam.

O sinal é latched para não perder uma IRQ caso o worker temporal a publique enquanto uma thread guest que não seja Idle possui o token. Eventos repetidos podem se agrupar no sinal de wake, mas os pedidos IF permanecem armazenados no latch do dispatcher. O worker também sinaliza Idle em cada VBlank para que fontes independentes do display, como PXI, possam ser drenadas mesmo sem uma IRQ de display habilitada.

### Frames e composição

O worker temporal não executa callbacks de IRQ C. Na entrada da linha 192 ele chama `IdleFrameCallbacks::begin_frame`, confirma o VBlank e chama `commit_vblank`/ `render`. Com uma sessão Platinum anexada, usa `GameRuntime::complete_display_frame_after_render`, que avança o relógio de frame e publica VBlank sem sintetizar um segundo pedido IF; o bit de DISPSTAT permanece a fonte da IRQ guest. Sem sessão guest, o caminho headless de fallback usa `prepare_vblank_after_render`.

As callbacks de composição/renderização são host-side e precisam trabalhar sobre snapshots/estado protegido da sessão. Elas não podem chamar gameplay nem executar handlers Nitro. Ainda é necessário validar essa composição em uma execução real de Platinum; o teste atual comprova avanço de frames enquanto o launcher mantém o token, não comprova pixels reais do jogo.

### Estado temporal dos registradores de vídeo

`DsDisplayMemory::update_scanline_timing` atualiza DISPSTAT/VCOUNT do engine principal a partir de uma posição validada. `GuestMemorySession::update_display_timing` expõe esse estado à sessão e `GameRuntime::update_platinum_display_timing` converte somente as bordas com enable ativo em pedidos IF HBlank/VBlank/VCount.

Depois de `OS_InitVAlarm`, cada atualização válida também publica frame e VCOUNT no snapshot VAlarm da mesma sessão. Antes dessa inicialização, o snapshot permanece no estado de power-on. Ainda não há fila real de callbacks VAlarm, `OS_SetVAlarm` ou cancelamento; o snapshot não deve ser tratado como suporte a alarmes verticais completos.

### Timer 3

O worker de display amostra `request_host_timer3_irq` em cada borda sub-frame. Um overflow levanta um pedido IF latched; não chama o handler no worker. O pedido só é tomado quando CPSR/IE/IME permitem e o dispatcher alcança um ponto seguro. Quando Timer 3 é efetivamente entregue, `mark_host_timer3_irq_delivered` limpa o estado pendente do tracker. Antes de `Timer_Start`, `NotStarted` é esperado e ignorado.

## Despacho de IRQ

### Pontos seguros do guest

Pedidos IF já gerados podem ser tomados em pontos seguros de restauração/habilitação do estado de interrupção: `OS_EnableInterrupts`, `OS_RestoreInterrupts`, `OS_EnableIrq`, `OS_RestoreIrq`, `OS_EnableIrqMask` e `OS_SetIrqMask`. O dispatcher exige CPSR IRQ desmascarado, IME habilitado e IE contendo a fonte.

O dispatcher retira os bits IF elegíveis, executa handlers C registrados e só depois publica as flags C/acorda waiters. `HostIrqDispatchGuard` impede reentrada e acumula pedidos de handoff; ao sair do guard, faz um único handoff. Assim, um handler que chama `OS_SetIrqCheckFlag` não pode preemptar a thread corrente no meio da própria rotina de interrupção.

IRQ18 recebe um tratamento especial: se a entrada C ainda usa o handler vazio default, o safe point não consome o pedido. Ele fica disponível para o fallback Rust da FIFO PXI em `GameRuntime::dispatch_pending_platform_irqs`. Quando o jogo registra um handler C real, o caminho normal de IRQ pode assumir a fonte.

### Retorno de Idle

Quando Nitro está parado em uma espera que seleciona a identidade Idle, o worker de display notifica `IdleWakeSignal`. Idle recebe o token, sai do hook de espera e então o callback de retorno chama `GameRuntime::dispatch_pending_platform_irqs`. O scheduler só libera as threads guest despertadas depois que todos os handlers terminam e Idle cede o token.

## Waiters de plataforma

- Windows: `WindowsHighResolutionFrameWaiter` cria um waitable timer uma vez, reutiliza o HANDLE em cada deadline e o fecha no teardown. Se a variante de alta resolução não estiver disponível, tenta um waitable timer comum; se houver erro, usa `thread::sleep`.
- Linux/Android: `PosixMonotonicFrameWaiter` usa `clock_gettime(CLOCK_MONOTONIC)` e `clock_nanosleep(TIMER_ABSTIME)`, repetindo `EINTR` com o mesmo deadline absoluto. `thread::sleep` é fallback em erro.
- Outras plataformas: `ThreadSleepFrameWaiter` permanece como fallback portátil.

Os waiters reduzem deriva de espera, mas não transformam o escalonador do host em um relógio de scanline de hardware DS. Jitter, precisão e consumo precisam de medições em execução por plataforma.

## Limites atuais

- O worker independente e o hook Idle estão implementados e cobertos por testes de avanço de frame sem token Idle e de handoff IRQ diferido.
- O diagnóstico `--run-init-system` inicia o `IdleFramePump` na sessão ARM9 persistente, aguarda dois frames e lê DISPSTAT/VCOUNT; seus callbacks de frame são vazios. Isso não integra o pump ao event loop da janela nem a uma sessão de jogo interativa.
- O app ainda não mantém uma sessão `GameRuntime`/guest/NitroFS viva enquanto chama `NitroMain`; `InitApplication`, os overlays necessários e o loop original ainda não foram executados.
- Callbacks VAlarm reais, `OS_SetVAlarm`/cancelamento e a integração de alarmes por scanline permanecem pendentes.
- A ABI C/layout de `OSThread` e `OSThreadQueue` ainda precisa ser completada.
- Os quatro `SysTaskManager` têm modelo Rust, ABI C host-native, probe C/Rust, alocação na arena Main e guard de binding; a conexão aos campos `gSystem` e aos callsites originais ainda não foi feita.
- O primeiro boot reproduzível de Platinum e uma janela de jogo operacional ainda não existem.

A finalidade desta etapa é estabelecer e testar a separação entre relógio de hardware host e tomada cooperativa de IRQ. Não representa boot visual nem confirma a tela de título.


## Adaptador de apresentação Platinum

`GameRuntime::with_platinum_guest_memory_mut` permite a um consumidor host usar a mesma `GuestMemorySession` retida pelo runtime dentro de uma closure exclusiva. O lock cobre a leitura de snapshots, drenagem da FIFO GX e composição do frame; a closure não deve reentrar em métodos do runtime que adquiram o mesmo lock nem reter referências após retornar.

`PlatinumIdleFrameCallbacks` usa essa API para conectar `IdleFramePump` a `PlatinumFrameHostSession`. Em cada VBlank, ele drena GX, compõe 2D/3D e, quando recebe um `HostRenderHandle`, envia o canvas RGBA ao WGPU. `PlatinumFrameHostRequest` e `ApplicationSettings` são fornecidos explicitamente pelo frontend; o adaptador não infere automaticamente a cena atual nem executa gameplay. Sem guest anexado ou se a composição falhar, o último erro fica disponível em `take_last_render_error`; nenhum frame substituto é inventado.

O adaptador está implementado no `arkeon-platform-host`, mas ainda não foi instanciado pelo `window_host`/frontend. O loop Nitro que atualiza a cena, escolhe a requisição e avança gameplay continua pendente; portanto não há ainda apresentação real do jogo.

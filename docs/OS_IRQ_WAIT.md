# Compatibilidade hospedeira de OS_WaitIrq e flags de IRQ

## Escopo

`arkeon_engine::os_irq_ffi` exporta dezesseis símbolos C dos serviços de flags/espera, controle lógico e tabela de IRQ do NitroSDK:

| Símbolo | Assinatura C | Contrato no host |
| --- | --- | --- |
| `OS_GetIrqCheckFlag` | `OSIrqMask OS_GetIrqCheckFlag(void)` | Retorna o conjunto global de flags pendentes |
| `OS_ClearIrqCheckFlag` | `void OS_ClearIrqCheckFlag(OSIrqMask intr)` | Limpa os bits selecionados |
| `OS_SetIrqCheckFlag` | `void OS_SetIrqCheckFlag(OSIrqMask intr)` | Marca os bits informados e acorda os waiters compatíveis |
| `OS_WaitIrq` | `void OS_WaitIrq(BOOL clear, OSIrqMask irqFlags)` | Aguarda qualquer bit da máscara ficar marcado |
| `OS_WaitVBlankIntr` | `void OS_WaitVBlankIntr(void)` | Aguarda uma nova flag VBlank, limpando a anterior |
| `OS_GetVBlankCount` | `u32 OS_GetVBlankCount(void)` | Retorna o contador global de VBlank do host |
| `OS_GetIrqMask` | `OSIrqMask OS_GetIrqMask(void)` | Consulta a máscara IE configurada no host |
| `OS_SetIrqMask` | `OSIrqMask OS_SetIrqMask(OSIrqMask intr)` | Substitui a máscara IE e retorna a anterior |
| `OS_EnableIrqMask` | `OSIrqMask OS_EnableIrqMask(OSIrqMask intr)` | Habilita os bits indicados e retorna a máscara anterior |
| `OS_DisableIrqMask` | `OSIrqMask OS_DisableIrqMask(OSIrqMask intr)` | Desabilita os bits indicados e retorna a máscara anterior |
| `OS_EnableIrq` | `BOOL OS_EnableIrq(void)` | Habilita IME e retorna o estado anterior |
| `OS_DisableIrq` | `BOOL OS_DisableIrq(void)` | Desabilita IME e retorna o estado anterior |
| `OS_RestoreIrq` | `BOOL OS_RestoreIrq(BOOL enable)` | Define IME e retorna o estado anterior |
| `OS_InitIrqTable` | `void OS_InitIrqTable(void)` | Reinicia a tabela host e o contador VBlank |
| `OS_SetIrqFunction` | `void OS_SetIrqFunction(OSIrqMask intrBit, OSIrqFunction function)` | Armazena o callback para cada bit selecionado |
| `OS_GetIrqFunction` | `OSIrqFunction OS_GetIrqFunction(OSIrqMask intr)` | Consulta o callback de uma única fonte |

A ponte usa `i32` para BOOL e `u32` para OSIrqMask. A referência do header NitroSDK define OSIrqMask como `u32`. As constantes de fonte confirmadas nesta etapa são `OS_IE_V_BLANK = 1 << 0` e `OS_IE_TIMER3 = 1 << 6`; as demais máscaras continuam opacas e não são validadas como fontes físicas.

## Semântica implementada

`OS_GetIrqCheckFlag()` lê a máscara global pendente sem consumi-la. `OS_ClearIrqCheckFlag(intr)` apaga apenas os bits selecionados. `OS_SetIrqCheckFlag(intr)` combina os bits recebidos com as flags já pendentes e notifica a Condvar global do processo.

`OS_WaitIrq(clear, irqFlags)` aceita múltiplas fontes e retorna quando qualquer bit selecionado estiver pendente. `OS_WaitVBlankIntr()` usa a máscara VBlank e limpa a flag anterior antes de bloquear. Diferentemente de `OS_WaitIrq`, a flag que libera o waiter é consumida atomicamente ao retornar: com dois threads aguardando, um VBlank libera somente um deles; o outro aguarda o próximo VBlank. `OS_GetVBlankCount()` lê um contador global `u32` que avança em `GameRuntime::signal_vblank`, antes de os waiters C serem acordados:

- Com `clear != 0`, apaga os bits selecionados **antes** de suspender a thread. Uma sinalização nova entre a limpeza e a suspensão não é perdida.
- Com `clear == 0`, uma flag correspondente já pendente libera a chamada imediatamente.
- A flag que libera a espera permanece marcada depois do retorno; a limpeza é uma operação separada ou ocorre na próxima espera com `clear != 0`.

Essa ordem corresponde ao contrato documentado do NitroSDK. Ela é diferente da API Rust local `GameRuntime::wait_irq`, que mantém sua semântica anterior de consumo opcional para os consumidores Rust.

Uma chamada `OS_WaitIrq` com máscara vazia retorna imediatamente e incrementa `invalid_host_irq_call_count()`; o contrato NitroSDK não define esse fallback, que existe para evitar bloqueio indefinido. Para `OS_SetIrqCheckFlag(0)` e `OS_ClearIrqCheckFlag(0)`, a ponte trata a máscara vazia como no-op.

## Integração com o runtime

`GameRuntime::signal_irq_check_flag` publica o mesmo evento na fila isolada da sessão Rust e na fila global usada pelos símbolos C. Assim, quando o adaptador hospedeiro entregar VBlank ou outro evento pelo runtime, o sinal também pode acordar chamadas C de `OS_WaitIrq`.

A fila global é um latch de flags de processo e usa `Mutex` + `Condvar`. Para `OS_WaitIrq`, a flag nova permanece latched após o retorno; `OS_WaitVBlankIntr` consome a flag que o acordou, evitando que o mesmo VBlank libere todos os waiters concorrentes. O dispatcher host só entrega fontes cujo bit está ativo na máscara IE e quando IME está habilitado. Os registros Timer0–Timer3 são restaurados para no-op antes de invocar o callback, de modo que a configuração é one-shot como no contrato NitroSDK. A máscara IE e o estado mestre IME são armazenados como estado lógico global atômico: enable/disable/set retornam exatamente o estado anterior; `OS_RestoreIrq` restaura o BOOL informado. A tabela de handlers hospedeira contém 32 entradas de ponteiro C. `OS_SetIrqFunction` armazena o mesmo callback em cada bit da máscara fornecida; `OS_GetIrqFunction` aceita uma única fonte e retorna null para máscara vazia ou múltipla. `OS_InitIrqTable` restaura todas as entradas para um callback no-op e zera `OS_GetVBlankCount`. `GameRuntime::signal_vblank` consulta IE/IME, incrementa o contador e despacha o callback VBlank quando habilitado; o callback pode marcar a flag C por `OS_SetIrqCheckFlag`. O serviço `arkeon_engine::timer3_ffi` exporta a ABI Platinum `Timer_Start`/timestamp/conversões, registra uma callback Timer 3 e re-registra após o dispatcher consumir a entrada one-shot. A ABI C agora oferece `poll_host_timer3_irq`, que calcula os overflows pela mesma origem monotônica de `Timer_GetCurrentTimestamp` e os entrega a `dispatch_host_irq(OS_IE_TIMER3)`. `GameRuntime::poll_host_timer3_irq` também publica a entrega na fila Rust da sessão. O método precisa ser chamado pelo futuro loop de eventos da plataforma; ainda não existe janela nem thread de timer em background. Os callbacks são executados pelo dispatcher hospedeiro fora do lock da tabela. O contador `host_irq_clear_wait_call_count(mask)` registra esperas com limpeza prévia por fonte para instrumentação/testes; não representa o número de IRQs recebidas.

As esperas `GameRuntime::wait_irq` e `try_wait_irq` consultam a fila isolada da sessão e não consomem a cópia global, para que um waiter Rust não apague um evento antes de um waiter C observá-lo. `GameRuntime::clear_irq_check_flags` limpa as duas filas explicitamente.

## Limites conhecidos

Esta entrega **não** implementa:

- O dispatcher físico/OS e os handlers internos de DMA/Timer instalados pelo NitroSDK. O host possui despacho lógico para eventos entregues pelo runtime e modela a configuração one-shot de Timer0–Timer3, mas não contém os handlers internos de DMA/Timer nem uma origem de hardware.
- Leitura/escrita dos registradores físicos IE/IME, arbitragem por hardware ou filtragem do despacho de eventos pela configuração host. As funções IE/IME exportadas modelam somente o estado observável da configuração no processo.
- Um produtor automático em background ou eventos físicos VBlank/Timer 3, interrupções físicas, DMA, IPC ou sinais reais do DS. O Timer 3 possui ABI host e polling temporizado, mas depende de chamadas do loop de eventos da plataforma.
- As regras completas de escalonamento e arbitragem do scheduler Nitro. A Condvar bloqueia a thread hospedeira; `notify_all` pode acordar vários waiters para reavaliar a condição, mas a limpeza atômica em `OS_WaitVBlankIntr` permite que apenas um consuma cada flag VBlank. Em `OS_WaitIrq`, a flag de retorno permanece latched e pode ser observada por mais de um waiter.

Portanto, os símbolos C estão disponíveis para ligação, registro de callbacks e despacho de eventos hospedeiros, mas isso não significa que a cadeia real de IRQ de Platinum esteja operacional nem que o jogo faça boot.

## Auditoria e validação

Na revisão fixada de `pret/pokeplatinum` (`79f40c44924565dc1e88a498db9728f633dabe01`), `src/main.c` espera por VBlank com `OS_WaitIrq(TRUE, OS_IE_V_BLANK)` e `src/applications/pc_boxes/cursor_graphics.c` usa `OS_WaitVBlankIntr()`. Os handlers observados em `src/system.c` e outros módulos sinalizam as flags com `OS_SetIrqCheckFlag(OS_IE_V_BLANK)`. A máscara VBlank é o bit 0 da IE/IF do DS.

A fixture em `crates/ffi-probe` chama os dezesseis símbolos a partir de C e valida a ligação com as exportações Rust, as larguras BOOL/OSIrqMask, a consulta/limpeza de flags, a semântica de `clear=TRUE`, a espera por VBlank, a leitura/reset do contador, os retornos anteriores das operações IE/IME e o round-trip de ponteiro de função. O contador é incrementado pelo evento hospedeiro entregue em `GameRuntime`, não por leitura de relógio ou contagem de chamadas. O bit passado pela fixture é um valor opaco de teste, não uma definição de `OS_IE_V_BLANK`. Os testes Rust verificam a limpeza antes da espera, a preservação da flag após acordar, a ausência de perda de sinal entre limpeza e bloqueio, o consumo de exatamente uma flag por waiter VBlank e o round-trip de ponteiros C.

Referências do contrato NitroSDK e do registrador:
- [OS_InitIrqTable](https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/os/irq/OS_InitIrqTable.html)
- [OS_SetIrqFunction](https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/os/irq/OS_SetIrqFunction.html)
- [OS_GetIrqFunction](https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/os/irq/OS_GetIrqFunction.html)
- [OS_GetIrqMask](https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/os/irq/OS_GetIrqMask.html)
- [OS_SetIrqMask](https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/os/irq/OS_SetIrqMask.html)
- [OS_EnableIrqMask](https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/os/irq/OS_EnableIrqMask.html)
- [OS_DisableIrqMask](https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/os/irq/OS_DisableIrqMask.html)
- [OS_EnableIrq](https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/os/irq/OS_EnableIrq.html)
- [OS_DisableIrq](https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/os/irq/OS_DisableIrq.html)
- [OS_RestoreIrq](https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/os/irq/OS_RestoreIrq.html)
- [OS_GetVBlankCount](https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/os/irq/OS_GetVBlankCount.html)
- [OS_WaitVBlankIntr](https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/os/system/OS_WaitVBlankIntr.html)
- [Mapa dos registradores IRQ do DS (VBlank no bit 0)](https://gbadev.net/gbadoc/registers.html)
- [OS_GetIrqCheckFlag](https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/os/irq/OS_GetIrqCheckFlag.html)
- [OS_ClearIrqCheckFlag](https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/os/irq/OS_ClearIrqCheckFlag.html)
- [OS_WaitIrq](https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/os/irq/OS_WaitIrq.html)
- [OS_SetIrqCheckFlag](https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/os/irq/OS_SetIrqCheckFlag.html)
- [Header histórico NitroSDK: typedef OSIrqMask u32](https://git.randommeaningless.com/rvtr/twl_wrapsdk/commit/b3e43b27d966eca6e394e9ff7ed2c8a583187812)


## Handoff com o scheduler Nitro do host

Threads host vinculadas por sessão usam a fila Nitro compartilhada. A chamada C OS_WaitIrq/OS_WaitVBlankIntr dorme nessa fila e libera o run token. O produtor publica a flag e, se também estiver vinculado e possuir o token, acorda a fila.

A checagem do latch e o registro de Sleeping são executados sob o lock do scheduler. O produtor publica a IRQ e libera o lock da fila antes de solicitar o wakeup, evitando a janela entre checagem e suspensão. Chamadas fora de uma sessão vinculada continuam usando a Condvar de fallback.

O event pump de plataforma ainda precisa participar do scheduler para entregar VBlank/Timer com o token. Não há produtor automático de IRQ, idle/Halt pump nem ligação automática com NitroMain. O teste concorrente scheduler_bound_irq_wait_releases_and_regains_the_run_token comprova apenas o handoff cooperativo entre duas threads host Rust.

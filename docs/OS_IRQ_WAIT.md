# Compatibilidade hospedeira de OS_WaitIrq e flags de IRQ

## Escopo

`arkeon_engine::os_irq_ffi` exporta seis símbolos C do serviço de flags/espera IRQ do NitroSDK:

| Símbolo | Assinatura C | Contrato no host |
| --- | --- | --- |
| `OS_GetIrqCheckFlag` | `OSIrqMask OS_GetIrqCheckFlag(void)` | Retorna o conjunto global de flags pendentes |
| `OS_ClearIrqCheckFlag` | `void OS_ClearIrqCheckFlag(OSIrqMask intr)` | Limpa os bits selecionados |
| `OS_SetIrqCheckFlag` | `void OS_SetIrqCheckFlag(OSIrqMask intr)` | Marca os bits informados e acorda os waiters compatíveis |
| `OS_WaitIrq` | `void OS_WaitIrq(BOOL clear, OSIrqMask irqFlags)` | Aguarda qualquer bit da máscara ficar marcado |
| `OS_WaitVBlankIntr` | `void OS_WaitVBlankIntr(void)` | Aguarda uma nova flag VBlank, limpando a anterior |
| `OS_GetVBlankCount` | `u32 OS_GetVBlankCount(void)` | Retorna o contador global de VBlank do host |

A ponte usa `i32` para BOOL e `u32` para OSIrqMask. A referência do header NitroSDK define OSIrqMask como `u32`. As máscaras de IRQ genéricas permanecem opacas; a única constante fixa nesta etapa é `OS_IE_V_BLANK = 1 << 0`, confirmada pelo bit 0 do registrador IE do Nintendo DS. O código não valida se outras máscaras correspondem a fontes físicas.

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

A fila global é um latch de flags de processo e usa `Mutex` + `Condvar`. Para `OS_WaitIrq`, a flag nova permanece latched após o retorno; `OS_WaitVBlankIntr` consome a flag que o acordou, evitando que o mesmo VBlank libere todos os waiters concorrentes. O contador `host_irq_clear_wait_call_count(mask)` registra esperas com limpeza prévia por fonte para instrumentação/testes; não representa o número de IRQs recebidas.

As esperas `GameRuntime::wait_irq` e `try_wait_irq` consultam a fila isolada da sessão e não consomem a cópia global, para que um waiter Rust não apague um evento antes de um waiter C observá-lo. `GameRuntime::clear_irq_check_flags` limpa as duas filas explicitamente.

## Limites conhecidos

Esta entrega **não** implementa:

- Registro de handlers por `OS_SetIrqFunction`, consulta por `OS_GetIrqFunction` ou inicialização da tabela por `OS_InitIrqTable`. O contador host inicia em zero por processo; o reset específico executado por `OS_InitIrqTable` ainda não foi mapeado.
- Habilitação/desabilitação de fontes em registradores IE/IME ou leitura do hardware.
- Um produtor físico de VBlank, interrupções de Timer 3, DMA, IPC ou sinais reais do DS.
- As regras completas de escalonamento e arbitragem do scheduler Nitro. A Condvar bloqueia a thread hospedeira; `notify_all` pode acordar vários waiters para reavaliar a condição, mas a limpeza atômica em `OS_WaitVBlankIntr` permite que apenas um consuma cada flag VBlank. Em `OS_WaitIrq`, a flag de retorno permanece latched e pode ser observada por mais de um waiter.

Portanto, os símbolos C estão disponíveis para ligação e sincronização em host, mas isso não significa que a cadeia real de IRQ de Platinum esteja operacional nem que o jogo faça boot.

## Auditoria e validação

Na revisão fixada de `pret/pokeplatinum` (`79f40c44924565dc1e88a498db9728f633dabe01`), `src/main.c` espera por VBlank com `OS_WaitIrq(TRUE, OS_IE_V_BLANK)` e `src/applications/pc_boxes/cursor_graphics.c` usa `OS_WaitVBlankIntr()`. Os handlers observados em `src/system.c` e outros módulos sinalizam as flags com `OS_SetIrqCheckFlag(OS_IE_V_BLANK)`. A máscara VBlank é o bit 0 da IE/IF do DS.

A fixture em `crates/ffi-probe` chama os seis símbolos a partir de C e valida a ligação com as exportações Rust, as larguras BOOL/OSIrqMask, a consulta de bits pendentes, a limpeza seletiva, a semântica de `clear=TRUE`, a espera por VBlank e a leitura do contador. O contador é incrementado pelo evento hospedeiro entregue em `GameRuntime`, não por leitura de relógio ou contagem de chamadas. O bit passado pela fixture é um valor opaco de teste, não uma definição de `OS_IE_V_BLANK`. Os testes Rust verificam a limpeza antes da espera, a preservação da flag após acordar e a ausência de perda de sinal entre limpeza e bloqueio.

Referências do contrato NitroSDK e do registrador:
- [OS_GetVBlankCount](https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/os/irq/OS_GetVBlankCount.html)
- [OS_WaitVBlankIntr](https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/os/system/OS_WaitVBlankIntr.html)
- [Mapa dos registradores IRQ do DS (VBlank no bit 0)](https://gbadev.net/gbadoc/registers.html)
- [OS_GetIrqCheckFlag](https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/os/irq/OS_GetIrqCheckFlag.html)
- [OS_ClearIrqCheckFlag](https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/os/irq/OS_ClearIrqCheckFlag.html)
- [OS_WaitIrq](https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/os/irq/OS_WaitIrq.html)
- [OS_SetIrqCheckFlag](https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/os/irq/OS_SetIrqCheckFlag.html)
- [Header histórico NitroSDK: typedef OSIrqMask u32](https://git.randommeaningless.com/rvtr/twl_wrapsdk/commit/b3e43b27d966eca6e394e9ff7ed2c8a583187812)

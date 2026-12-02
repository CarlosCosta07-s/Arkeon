# Fila hospedeira de flags e espera de IRQ

## Objetivo

`arkeon_ds_services::irq::IrqWaitQueue` fornece um latch thread-safe de flags de interrupção para serviços hospedeiros. Ele modela a parte de sinalização e espera observada nos usos de `OS_SetIrqCheckFlag` e `OS_WaitIrq` do código de Platinum.

Não é um controlador de interrupções completo, não registra handlers, não habilita interrupções globais/individuais, não manipula registradores e não exporta símbolos C NitroSDK.

## Usos auditados em Platinum

Na revisão fixada `79f40c44924565dc1e88a498db9728f633dabe01`, foram encontrados seis arquivos com espera explícita:

- `src/main.c`: três esperas por `OS_IE_V_BLANK`, no loop principal e em `WaitFrame`;
- `src/error_message_reset.c`: duas esperas por `OS_IE_V_BLANK`;
- `src/unk_0209A74C.c`: duas esperas por `OS_IE_V_BLANK`;
- `src/unk_02039A64.c`: uma espera por `OS_IE_V_BLANK`;
- `src/unk_0209AA74.c`: uma espera por `OS_IE_V_BLANK`;
- `src/game_opening/ov77_021D25B0.c`: uma espera por `OS_IE_V_BLANK`.

As chamadas usam `TRUE` ou `1` como primeiro argumento e a máscara VBlank como segundo. As rotinas `VBlankIntr` de `src/system.c`, `src/error_message_reset.c` e `src/unk_02039814.c` sinalizam o check flag de VBlank com `OS_SetIrqCheckFlag`.

## Contrato atual

- `IrqMask` é um wrapper opaco para uma máscara de bits fornecida pelo adaptador chamador. O crate não fixa valores numéricos de `OS_IE_*`.
- `IrqWaitQueue::signal(mask)` registra os bits como pendentes e acorda os waiters.
- As flags são latched: uma sinalização anterior à espera permanece observável.
- `wait_for_any(mask, clear)` bloqueia até que qualquer bit selecionado esteja pendente.
- `clear=true` consome atomicamente os bits observados pelo waiter que os recebeu.
- `clear=false` preserva a flag; novas esperas podem retornar imediatamente até que ela seja limpa ou consumida.
- `try_wait_for_any` faz a consulta sem bloquear.
- `clear(mask)` remove explicitamente bits pendentes.
- Máscara vazia é rejeitada.
- Mutex e Condvar protegem a transição entre verificar flags e suspender a thread, evitando perder sinalizações entre essas operações.

A espera não executa callbacks sob lock. O produtor sinaliza um evento somente depois que o adaptador hospedeiro decidir que o evento VBlank/IRQ correspondente foi entregue.

## Integração com GameRuntime

O `arkeon-engine::GameRuntime` contém uma instância de `IrqWaitQueue` e expõe:

- `signal_irq_check_flag(mask)`: registra uma flag entregue pelo produtor hospedeiro;
- `pending_irq_check_flags()`: consulta o latch sem consumir;
- `try_wait_irq(mask, clear)`: consulta sem bloquear e opcionalmente consome;
- `wait_irq(mask, clear)`: espera bloqueante por qualquer bit da máscara;
- `clear_irq_check_flags(mask)`: limpa explicitamente os bits selecionados;
- `signal_vblank(mask)`: avança o `FrameClock` e depois sinaliza a flag fornecida;
- `wait_for_vblank(mask, clear)`: espera a flag e retorna o contador de frames já atualizado;
- `completed_frame_count()` e `frame_tick()`: consultam os snapshots do relógio de frames.

`signal_vblank` atualiza o contador sob mutex e libera esse lock antes de sinalizar a Condvar. Assim, um waiter acordado já observa o frame concluído, sem executar handler sob lock. O runtime não embute a máscara numérica de VBlank nem escolhe o produtor. O adaptador de plataforma deverá associar o evento VBlank real ao bit `OS_IE_V_BLANK` medido na fronteira C, e chamar `signal_vblank` após entregar o evento ao scheduler. A espera pode bloquear a thread chamadora; o loop de apresentação e o produtor precisam estar em contextos distintos para que o VBlank continue avançando.

## O que esta etapa não implementa

- Registro/troca de funções de interrupção, como `OS_SetIrqFunction`.
- Habilitação/desabilitação global ou por máscara, como `OS_EnableIrq`, `OS_DisableIrq`, `OS_EnableIrqMask` e `OS_DisableIrqMask`.
- Leitura/escrita de registradores IRQ do Nintendo DS.
- Prioridade, nesting, contexto de IRQ, reentrância e preempção do scheduler.
- Serviço real de VBlank na janela/renderizador.
- Ponte C ABI para `OS_WaitIrq` ou `OS_SetIrqCheckFlag`.

A implementação é uma primitiva de sincronização hospedeira que pode fundamentar uma futura camada de IRQ. Ela não deve ser apresentada como equivalência binária ou comportamental integral do NitroSDK.

## Testes

Testes sintéticos cobrem máscara vazia, sinalização antes da espera, consumo seletivo, preservação da flag, consulta não bloqueante, sinalização concorrente e ausência de despertar por uma máscara não relacionada.

Nenhum dado de cartucho, ROM, save ou firmware é usado.

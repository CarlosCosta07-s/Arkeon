# Relógio monotônico de ticks DS

## Objetivo

`arkeon_engine::os_tick::OsTickClock` converte amostras de um relógio monotônico da plataforma para o contador de ticks esperado pelo Nintendo DS. O serviço é separado de `FrameClock`: o primeiro representa tempo contínuo intra-frame; o segundo conta limites de frame/VBlank.

A camada de engine não consulta diretamente `std::time` nem cria threads. A camada de plataforma deve fornecer amostras monotônicas em nanossegundos. Essa separação permite testar a conversão sem depender do relógio real do computador.

## Base de hardware e cálculo

Na revisão fixada de `pret/pokeplatinum`, `src/system.c` chama `OS_InitTick()` durante a inicialização do sistema. O clock do sistema DS é 33.513.982 Hz e o tick usa o divisor 64.

O Arkeon calcula o tick com a razão inteira exata:

```text
ticks = floor(elapsed_nanoseconds * 33_513_982 / (64 * 1_000_000_000))
```

A implementação não usa a frequência arredondada para 523.655 ticks/s na conversão cumulativa. O valor arredondado continua disponível em `FrameClock::TICKS_PER_SECOND` para as conversões herdadas que seguem o contrato de macros do SDK; ele não substitui a razão exata usada para amostrar tempo.

## API atual

- A primeira amostra de `OsTickClock::sample` define o epoch e retorna zero.
- Amostras seguintes retornam os ticks decorridos desde o epoch.
- Amostras iguais retornam o mesmo tick; a quantidade de chamadas não altera o tempo.
- Uma amostra regressiva retorna `MonotonicTimeWentBackwards` e não modifica o último estado válido.
- `start` inicia uma nova origem; `reset` descarta a origem.
- `elapsed_nanos_to_ds_ticks` e `ds_ticks_to_elapsed_nanos` permitem testes e conversões sem estado.

O serviço é determinístico para uma sequência de amostras. `GameRuntime` agora possui uma instância de `OsTickClock` e expõe `sample_os_tick(monotonic_nanos)` e `os_tick()`; a amostra regressiva é propagada como erro sem alterar o último valor válido.

A fonte `HostMonotonicClock` foi adicionada usando `Instant::now` e `Instant::elapsed`, fornecendo `elapsed_nanos()`. `GameRuntime` expõe `initialize_os_tick_clock`, `sample_host_os_tick` e `poll_due_alarms_from_host` para receber essa fonte. Os testes continuam podendo injetar nanossegundos sintéticos por `sample_os_tick`.

Não há ainda símbolos C `OS_InitTick`/`OS_GetTick` nem ponte ABI integrada ao código de Platinum. O modelo host separado do Timer 3 está documentado em [TIMER3_CLOCK.md](TIMER3_CLOCK.md).

## Separação dos relógios

### OS tick

`OS_GetTick` é usado por código de Platinum que mede duração sub-frame, espera por timeout, calcula sementes e acompanha temporização de áudio/rede. Esse caminho precisa de um contador monotônico que avance mesmo quando nenhuma nova VBlank é processada.

### Frame/VBlank

`FrameClock` avança somente quando o runtime conclui um frame. É o relógio de simulação para cadência DS e contagem de frames. Não deve ser usado dentro de loops de espera ocupada ou timeout sub-frame.

O método legado `FrameClock::read_tick` foi preservado temporariamente como snapshot de frame, marcado deprecated. Ele não inventa incremento por quantidade de leituras. Novas integrações devem usar `OsTickClock` para semântica de `OS_GetTick`.

### Timer iniciado pelo jogo

A revisão fixada de `src/timer.c` mostra que `Timer_Start` zera e configura Timer 3 com prescaler 64, registra a interrupção Timer 3 e monta um timestamp de 64 bits a partir do contador baixo e do contador alto mantido pela rotina de interrupção.

O Arkeon agora possui `arkeon_engine::timer3::Timer3Clock`, com epoch separado, timestamp de 64 bits, observação da parte baixa/contagem de overflows e integração inicial ao `GameRuntime`. O modelo deriva o valor de amostras monotônicas totais, de modo que não precisa simular uma IRQ a cada overflow para manter a contagem. Ele ainda não registra handlers, manipula registradores nem fornece símbolos C. Consulte [TIMER3_CLOCK.md](TIMER3_CLOCK.md) para a auditoria e os limites.

## Chamadas encontradas na revisão de Platinum

Auditoria de código em `pret/pokeplatinum` na revisão `79f40c44924565dc1e88a498db9728f633dabe01`:

| Caminho | Uso observado |
| --- | --- |
| `src/system.c` | `OS_InitTick` durante a inicialização |
| `src/main.c` | `OS_WaitIrq(..., OS_IE_V_BLANK)` no loop principal |
| `src/timer.c` | `Timer_Start` configura Timer 3; leitura composta de timestamp |
| `lib/gds/src/ov61_0222D498.c` | `OS_IsTickAvailable`, `OS_InitTick`, `OS_GetTick` para timeouts de conexão/envio/recebimento |
| `src/nintendo_wfc/voice_chat.c` | `OS_GetTick` e `OS_TicksToMicroSeconds32` para compensação temporal de áudio |
| `src/main_menu/ov97_02233408.c` | `OS_GetTick` combinado com `GX_GetVCount` para produzir um valor variável |
| `src/scrcmd_mystery_gift.c` | `OS_GetTick` como semente de ARNG |

A busca na árvore de código dessa revisão não encontrou chamadas a `OS_CreateAlarm`, `OS_SetAlarm` ou `OS_StartAlarm`. Portanto, a fila genérica `AlarmQueue` é uma primitiva do runtime e de futuros serviços/mods; ela não pode ser apresentada como substituta direta de uma API de alarme já confirmada no código de Platinum.

`OS_WaitIrq` é um caminho distinto: o host precisa bloquear/ceder a execução até que o evento VBlank correspondente seja sinalizado, sem avançar o relógio por contagem de chamadas.

## Testes

A suíte cobre:

- epoch inicial independente do valor absoluto do relógio host;
- amostras repetidas sem avanço artificial;
- avanço intra-frame em 60 e 120 microssegundos;
- conversão de um frame pela razão de hardware;
- frequência fracionária sem deriva ao longo de um e dois segundos;
- equivalência entre amostragem em passos de 1 ms e amostra única;
- rejeição de relógio regressivo sem modificar o estado;
- reset e estabelecimento de novo epoch;
- arredondamento de ida e volta com tolerância de um tick por quantização em nanossegundos.

## Limites e próximos passos

Esta etapa implementa a conversão host e os testes; não fornece ainda os símbolos ABI de NitroSDK.

1. Implementar o adaptador de plataforma que fornece amostras monotônicas.
2. Integrar VBlank/FrameClock ao loop de apresentação sem bloquear o tick sub-frame.
3. Validar por probe C as conversões `OS_TicksToMilliSeconds`/`OS_TicksToSeconds` e os contratos de Timer 3.
4. Auditar atomicidade e reentrância das leituras feitas por callbacks/IRQs antes de expor símbolos C.
5. Implementar `OS_InitTick`, `OS_IsTickAvailable`, `OS_GetTick` e ABI de Timer 3 somente com probes C e testes de contrato confirmados.
6. Mapear `OS_WaitIrq` como serviço de sincronização de eventos, separado do tick.

Nenhuma ROM, firmware, save ou dado extraído é necessário para esses testes.

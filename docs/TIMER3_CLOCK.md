# Timer 3 e timestamp de Platinum

## Referência auditada

O modelo parte de `src/timer.c` e `include/timer.h` de `pret/pokeplatinum`, revisão `79f40c44924565dc1e88a498db9728f633dabe01`.

O fluxo observado em `Timer_Start` é:

1. Zerar `sTimerValue` e `sShouldResetTimer`.
2. Desabilitar o Timer 3 e zerar seu contador de hardware.
3. Configurar Timer 3 com enable, IRQ de overflow e prescaler 64.
4. Registrar `UpdateTimer` e habilitar a máscara de IRQ Timer 3.

A rotina `UpdateTimer` incrementa a parte alta, trata a flag de reinício condicional, sinaliza a flag de IRQ e restaura o handler. `CalculateCurrentTimestamp` desabilita interrupções enquanto lê o registrador baixo e captura a parte alta; se a IRQ de overflow estiver pendente e o contador baixo estiver na metade inferior, ajusta a parte alta para compensar o overflow ainda não contabilizado. Por fim, combina a parte alta e os 16 bits baixos em um valor de 64 bits.

## Modelo host implementado

`arkeon_engine::timer3::Timer3Clock` reproduz o valor temporal observável com uma origem monotônica própria:

- `start(nanos)` representa o zeramento de `Timer_Start` e define um novo epoch.
- `sample(nanos)` calcula o total de ticks desde esse epoch usando a razão exata do clock DS, sem depender da frequência de leitura.
- `timestamp()` retorna o contador lógico de 64 bits.
- `counter_low()` expõe os 16 bits baixos.
- `overflow_count()` expõe a parte alta, equivalente ao número acumulado de passagens pelo limite de 16 bits.
- Uma amostra regressiva é rejeitada sem modificar o estado aceito.
- Amostrar antes de iniciar retorna `NotStarted`; reiniciar zera ambas as partes.

O `GameRuntime` possui uma instância independente desse relógio e expõe `start_timer3`, `sample_timer3_timestamp` e variantes que recebem `HostMonotonicClock`. O epoch do Timer 3 não é compartilhado com o epoch global usado por `OS_GetTick`.

As conversões host `ticks_to_milliseconds` e `ticks_to_seconds` usam aritmética inteira de 128 bits e a razão `33_513_982 / 64`, arredondando para baixo. A equivalência bit a bit com `OS_TicksToMilliSeconds` e `OS_TicksToSeconds` ainda precisa ser confirmada por um probe C; não se declara compatibilidade de ABI nesta etapa.

## Verificação C/Rust

O crate `arkeon-ffi-probe` agora compila uma fixture C independente em `src/timer3_abi_probe.c` e a expõe por `timer3_abi_probe` no lado Rust. Os testes verificam:

- largura dos tipos inteiros fixos usados na chamada (`uint64_t`/`u64` e `uint16_t`/`u16`);
- retorno C de timestamp de 64 bits;
- composição `(high & 0x0000FFFFFFFFFFFF) << 16 | low`;
- extração C da parte alta e da parte baixa;
- ajuste da parte alta quando a flag de IRQ está pendente e o bit 15 do contador baixo está limpo, conforme a condição de `CalculateCurrentTimestamp`;
- igualdade entre a composição C e timestamps amostrados pelo `Timer3Clock`, inclusive depois de cruzar o limite de 16 bits.

A fixture é uma implementação de teste original baseada na expressão visível em `CalculateCurrentTimestamp`; ela não importa headers nem binários do NitroSDK. Ela verifica a lógica booleana da correção para flag pendente, mas não lê o registrador real de IRQ, não bloqueia/restaura interrupções, não instala handlers e não declara o ABI oficial de `Timer_Start`/`Timer_GetCurrentTimestamp`.

As macros do SDK para conversão de ticks são documentadas como macros com cálculo interno de 64 bits nas variantes sem sufixo `32`, mas a fórmula exata/ordem de operações precisa ser confirmada a partir dos headers/compilador de referência antes de substituir as conversões host ou afirmar equivalência binária. Portanto, os métodos host de conversão permanecem aproximações matemáticas documentadas, não um contrato NitroSDK confirmado.

## Testes

A suíte cobre:

- rejeição de leitura antes de `start`;
- epoch zero e leitura repetida sem avanço artificial;
- avanço independente do número de consultas;
- cruzamento do limite de 16 bits e atualização da parte alta;
- reinício que zera low e high;
- rejeição de amostra regressiva sem perder o timestamp anterior;
- reset que exige novo início;
- limites de conversão próximos de um segundo.

## Limites explícitos

O modelo usa tempo monotônico do host para calcular o valor lógico; não cria registradores DS, não programa temporizadores físicos, não registra handlers C, não mascara/restaura interrupções e não emite `OS_SetIrqCheckFlag`. A correção de corrida entre registrador baixo e IRQ no hardware é reproduzida como resultado numérico pelo cálculo de tempo total, não pela execução de uma rotina de interrupção simulada.

Ainda faltam:

1. probe de referência para a fórmula/ordem de operações e arredondamento das macros de conversão do SDK;
2. símbolos ABI C de `Timer_Start`, `Timer_GetCurrentTimestamp`, `Timer_TicksToMilliSeconds` e `Timer_TicksToSeconds`;
3. integração do produtor real de IRQ Timer 3 e comparação com execuções reais/fixtures do hardware;
4. validação da origem e da semântica durante pausa/retomada no ciclo de vida real do jogo.

Nenhuma ROM, firmware, save ou dado extraído é necessário para estes testes.

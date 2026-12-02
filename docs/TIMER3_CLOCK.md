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

`arkeon_engine::timer3::Timer3Clock` reproduz o valor temporal observável com uma origem monotônica própria. A ponte C em `arkeon_engine::timer3_ffi` agora exporta as quatro funções próprias declaradas por `include/timer.h` de Platinum:

- `Timer_Start(void)` / `start(nanos)` representam o zeramento do timer e definem um novo epoch monotônico. A função C registra o handler Timer 3 na tabela host e habilita somente a máscara IE Timer 3; não altera IME global.
- `Timer_GetCurrentTimestamp(void)` / `sample(nanos)` calculam o total de ticks desde esse epoch usando a razão exata do clock DS, sem depender da frequência de leitura. A ABI C retorna `u64`/`uint64_t`.
- `timestamp()` retorna o contador lógico de 64 bits.
- `counter_low()` expõe os 16 bits baixos.
- `overflow_count()` expõe a parte alta, equivalente ao número acumulado de passagens pelo limite de 16 bits.
- Uma amostra regressiva é rejeitada sem modificar o estado aceito.
- `Timer3OverflowTracker` observa a parte alta do contador e mantém um único evento pendente até o dispatcher aceitá-lo. Overflows adicionais durante a pendência coalescem, como uma flag IF de hardware.
- O handler C `UpdateTimer` tem equivalente host: marca `OS_IE_TIMER3` em `OS_SetIrqCheckFlag` e registra novamente seu ponteiro depois que o dispatcher consome o registro one-shot.
- `GameRuntime::deliver_timer3_overflow` é a entrada do adaptador de plataforma: recebe um overflow já confirmado, passa pelo dispatcher host com gates IE/IME e publica o evento na fila da sessão Rust. O handler C continua sinalizando a fila global e registrando novamente a si mesmo.
- `Timer_TicksToMilliSeconds(u64)` e `Timer_TicksToSeconds(u64)` estão exportadas em C. As conversões usam a razão `ticks * 64 * unidade / 33.513.982`, divisão inteira para baixo e intermediário de 128 bits; resultados além de `u64` são saturados no host.
- Amostrar antes de iniciar retorna `NotStarted`; reiniciar zera ambas as partes.

O `GameRuntime` possui uma instância independente para amostragem direta e expõe `start_timer3`, `sample_timer3_timestamp` e variantes que recebem `HostMonotonicClock`. Para os eventos da ABI C, `GameRuntime::poll_host_timer3_irq` consulta a mesma instância global iniciada por `Timer_Start`, despacha o handler C e publica a interrupção na fila Rust da sessão. O epoch do Timer 3 permanece separado do epoch global usado por `OS_GetTick`.

As conversões seguem a unidade documentada pelo NitroSDK — um tick representa 1/64 do clock do sistema — e são cobertas por chamada C/Rust. O cálculo host usa intermediário de 128 bits e satura para `u64::MAX`, o que evita wraparound em entradas extremas; isso é deliberadamente mais seguro que executar uma macro host de 64 bits suscetível a overflow. A assinatura e a largura da ABI são compatíveis com `include/timer.h`; ainda não foi feita comparação binária com a expansão do macro do compilador de referência.

## Verificação C/Rust

O crate `arkeon-ffi-probe` compila a fixture C independente em `src/timer3_abi_probe.c` e a expõe por `timer3_abi_probe` no lado Rust. Além da composição synthetic high/low, a fixture chama diretamente `Timer_Start`, `Timer_GetCurrentTimestamp`, `Timer_TicksToMilliSeconds` e `Timer_TicksToSeconds`. Os testes verificam:

- largura dos tipos inteiros fixos usados na chamada (`uint64_t`/`u64` e `uint16_t`/`u16`);
- retorno C de timestamp de 64 bits;
- composição `(high & 0x0000FFFFFFFFFFFF) << 16 | low`;
- extração C da parte alta e da parte baixa;
- ajuste da parte alta quando a flag de IRQ está pendente e o bit 15 do contador baixo está limpo, conforme a condição de `CalculateCurrentTimestamp`;
- igualdade entre a composição C e timestamps amostrados pelo `Timer3Clock`, inclusive depois de cruzar o limite de 16 bits;
- registro do handler Timer 3 e habilitação da máscara IE pelo `Timer_Start` C;
- avanço monotônico do timestamp retornado por C, reinício do epoch e igualdade das conversões C com os métodos Rust para valores comuns e extremos.

A composição high/low continua sendo uma fixture sintética original baseada na expressão visível em `CalculateCurrentTimestamp`; ela não importa headers nem binários do NitroSDK. A ponte `timer3_ffi` expõe as assinaturas de `include/timer.h` e registra a callback Timer 3 na tabela de IRQ host. A fixture confirma a ligação C/Rust e seus efeitos lógicos, mas não lê registradores reais nem instala IRQ física.

O NitroSDK documenta as variantes sem sufixo `32` como operações com cálculo interno de 64 bits. O host usa intermediário de 128 bits e saturação, portanto não promete o mesmo comportamento de overflow em entradas extremas; para valores dentro da faixa normal, a conversão segue a razão documentada do clock e é verificada entre C e Rust.

## Testes

A suíte cobre:

- rejeição de leitura antes de `start`;
- epoch zero e leitura repetida sem avanço artificial;
- avanço independente do número de consultas;
- cruzamento do limite de 16 bits e atualização da parte alta;
- reinício que zera low e high;
- rejeição de amostra regressiva sem perder o timestamp anterior;
- reset que exige novo início;
- limites de conversão próximos de um segundo;
- ABI C para início, leitura de timestamp e conversões, com monotonicidade, reinício e registro de handler verificados pela fixture.

## Limites explícitos

O modelo usa tempo monotônico do host para calcular o valor lógico; não cria registradores DS nem programa TM3CNT físico. `Timer_Start` registra uma callback C compatível e habilita a máscara lógica. A plataforma pode entregar um overflow confirmado por `GameRuntime::deliver_timer3_overflow` ou consultar a origem C com `GameRuntime::poll_host_timer3_irq`. O polling deriva o overflow do mesmo `Timer3Clock` usado por `Timer_GetCurrentTimestamp`, aplica IE/IME e mantém um único evento pendente enquanto a entrega estiver bloqueada. Depois da entrega, a callback sinaliza `OS_IE_TIMER3` e se registra novamente; a fila da sessão Rust também é acordada. Esse produtor é dirigido por polling: ainda não existe uma janela ou loop de eventos de plataforma que o chame automaticamente. A correção de corrida entre registrador baixo e IRQ é representada pelo cálculo monotônico total, não pela leitura real de IF/TM3CNT.

Ainda faltam:

1. integrar `poll_host_timer3_irq` ao futuro loop de eventos da plataforma e definir a política de pausa/retomada;
2. comparação com execuções reais/fixtures do hardware, incluindo o momento de overflow e o efeito de pausar/retomar.

Nenhuma ROM, firmware, save ou dado extraído é necessário para estes testes.

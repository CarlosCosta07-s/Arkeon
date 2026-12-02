# Fila determinística de alarmes

## Objetivo

`arkeon_engine::alarm::AlarmQueue` é uma primitiva hospedeira de agendamento baseada em ticks. Ela complementa `arkeon_engine::frame_clock::FrameClock` sem consultar o relógio do host, iniciar threads ou executar callbacks dentro da estrutura.

O módulo é código original do Arkeon. A referência ao Eidos é arquitetural; nenhum código, callback ou implementação de alarme do Eidos foi transplantado.

## Contrato atual

- Um alarme único pode ser agendado por prazo absoluto (`schedule_once_at`) ou por atraso relativo (`schedule_once_after`).
- Um alarme periódico aceita um primeiro prazo e um período `NonZeroU64`.
- `cancel` remove um alarme pendente e informa se o ID estava ativo.
- `poll_due(now)` remove e devolve todos os eventos com prazo menor ou igual ao tick informado.
- A ordenação é determinística: prazo nominal crescente e, em empate, ID crescente.
- Um evento inclui o prazo programado, o tick em que foi despachado, se era periódico, quantos períodos foram coalescidos e o próximo prazo, quando foi possível reagendar.
- A fila é de uso exclusivo mutável; não oferece sincronização entre threads/IRQs.

## Integração com GameRuntime

`GameRuntime` possui uma fila própria e expõe:

- `schedule_alarm_after` para agendamento único relativo ao tick atual;
- `schedule_repeating_alarm_after` para agendamento periódico;
- `cancel_alarm` para cancelamento;
- `poll_due_alarms` para atualizar o relógio com uma amostra monotônica e devolver os eventos vencidos;
- `poll_due_alarms_from_host` para obter a amostra diretamente de `HostMonotonicClock`;
- `pending_alarm_count` para diagnóstico.

O agendamento é recusado com `OsTickNotInitialized` antes da primeira amostra ou inicialização explícita do contador. A fila devolve eventos; o chamador continua responsável por despachar ações em um contexto seguro.

## Política de alarmes periódicos

A fila mantém a fase original do alarme. Se um período de 10 ticks foi programado para o tick 10 e a próxima consulta ocorrer no tick 35, ela devolve um evento referente ao prazo 10, informa dois períodos perdidos e agenda o próximo prazo para 40.

Isso evita uma sequência artificial de três callbacks no mesmo frame. O runtime poderá decidir como tratar o contador de períodos perdidos; a fila não inventa chamadas retroativas.

Se o cálculo do prazo seguinte exceder `u64::MAX`, o evento atual ainda é entregue e o alarme é desarmado. A fila nunca faz wraparound de ticks.

## Relação com FrameClock

A unidade temporal é o tick do DS. Quando o prazo representa tempo contínuo ou pode vencer entre VBlanks, o runtime deve fornecer o valor de `OsTickClock::sample`; `FrameClock::tick()` só representa o snapshot nominal no limite de frame. O método legado `FrameClock::read_tick()` foi marcado deprecated e não avança com a quantidade de leituras. Consulte `docs/OS_TICK_CLOCK.md` para a distinção entre tempo monotônico, frames e VBlank.

Esta etapa ainda não conecta a fila ao `GameRuntime`, não executa callbacks C/Rust e não declara equivalência com `OS_CreateAlarm`, `OS_SetAlarm`, `OS_CancelAlarm` ou qualquer ABI NitroSDK. A busca na revisão fixada de Platinum não encontrou `OS_CreateAlarm`, `OS_SetAlarm` ou `OS_StartAlarm`; portanto, a fila é uma primitiva genérica do Arkeon, não uma substituição direta confirmada. A integração só será feita para consumidores reais identificados.

## Testes

Os testes unitários cobrem:

- não disparar antes do prazo e disparar no tick devido;
- alarmes atrasados e atraso zero;
- ordenação estável em prazos iguais;
- cancelamento e contagem dos alarmes pendentes;
- manutenção de fase e coalescência de períodos perdidos;
- overflow ao calcular prazos;
- desarme seguro de um alarme periódico que não possa ser reagendado;
- esgotamento de IDs sem mutação parcial da fila.

## Próximos passos

1. Confirmar a semântica de alarmes esperada pelos chamadores efetivamente usados em Platinum, sem importar headers/implementações de SDK sem licença identificada.
2. Definir o ponto de despacho no scheduler e a política de cancelamento/reentrância para callbacks que o runtime vier a registrar.
3. Implementar a fronteira ABI hospedeira somente após medir layouts, assinaturas, alinhamento, cancelamento e reentrância.
4. Testar callbacks e cancelamentos durante o despacho, incluindo interações de IRQ, quando o scheduler e a infraestrutura correspondente existirem.

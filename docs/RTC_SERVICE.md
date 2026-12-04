# Relógio civil hospedeiro e RTC de Platinum

## Referência funcional consultada

Em 04/12/2026 às 06:05:02 no horário de Belém, o HEAD observado de `Project-Holon/eidos/main` era `0f99c7bb08a60269dc50f7076207021c08abaa59`.

Foi consultado o comportamento documentado e observável do serviço RTC do Eidos em `sdk/arm7/rtc.c`. O port responde às leituras de data/hora a partir do relógio civil local do host, codifica os registradores de data e hora em BCD, mantém um modo de hora fixa para testes e não permite que o jogo altere a data/hora do sistema hospedeiro. O relógio usa o calendário local, não o contador monotônico usado para cadência e timers.

O Arkeon adota a mesma capacidade de serviço, mas com tipos, conversões e testes próprios em Rust. Nenhum código do Eidos foi copiado.

## Implementação no Arkeon

O módulo `arkeon_ds_services::rtc` oferece:

- `RtcDateTime`: data/hora validada no intervalo 2000–2099, com dia da semana calculado (domingo = 0).
- `HostRtcClock`: amostra o relógio civil do sistema ou usa uma data fixa reproduzível.
- Conversão de timestamp Unix para data/hora local usando o offset UTC informado pelo adaptador de plataforma.
- Codificação BCD dos registradores de data e hora do DS, incluindo o bit PM do modo de 24 horas.
- `tv_record_timestamp()`: compactação ano/mês/dia/semana usada pelo caminho `Date_Encode` do segmento TV Records de Platinum.

O offset UTC é explícito e validado entre -14:00 e +14:00. A plataforma precisa atualizá-lo quando o offset local mudar, por exemplo em uma transição de horário de verão. Isso evita confundir horário UTC com horário local ou presumir que o offset de Belém vale em todas as plataformas.

## Verificação

Os testes cobrem:

- 29 de fevereiro de 2024 e o dia da semana;
- codificação BCD dos registradores RTC;
- codificação do timestamp de TV Records;
- conversão com offset que atravessa a virada do ano;
- rejeição de datas, horários e offsets inválidos;
- relógio fixo para testes;
- recusa de datas fora do intervalo do RTC do DS.

## Limites atuais

Esta etapa implementa a primitiva de relógio civil, não o serviço RTC/PXI completo. Ainda não existe integração com o bootstrap real de Platinum, dispatcher ARM7/PXI, leitura/escrita das demais opções de registradores, nem ligação automática do offset local à API de fuso horário de cada plataforma. O callback de timestamp de `TvRecordsCallbacks` ainda precisa receber este serviço por um contexto de runtime com vida útil garantida.

A presença deste módulo não significa que o jogo já esteja em boot ou que TV Records tenha sido exercitado com uma sessão real.

## Próximas etapas

1. Ligar a obtenção/atualização do offset local aos adaptadores Windows, Linux e Android.
2. Fornecer o timestamp civil ao contexto de callbacks TV Records sem ponteiros temporários ou estado global.
3. Identificar e implementar somente os comandos RTC/NitroSDK realmente chamados pelo fluxo de Platinum.
4. Integrar RTC, SaveData e FieldSystem no bootstrap nativo do jogo.

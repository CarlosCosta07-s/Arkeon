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

O campo de ano do RTC do DS é relativo a 2000: a data civil Rust guarda o ano completo (por exemplo, 2026), mas o valor entregue ao formato `Date_Encode` é 26 (`0x1A`). Isso acompanha o contrato `RTCDate` de Platinum, que usa anos `00` a `99`; a rotina `Date_EncodeParams` empacota o valor recebido sem somar ou subtrair a época. Referência upstream fixada: [include/inlines.h](https://github.com/pret/pokeplatinum/blob/79f40c44924565dc1e88a498db9728f633dabe01/include/inlines.h) e [src/rtc.c](https://github.com/pret/pokeplatinum/blob/79f40c44924565dc1e88a498db9728f633dabe01/src/rtc.c).

O offset UTC é explícito e validado entre -14:00 e +14:00. A plataforma precisa atualizá-lo quando o offset local mudar, por exemplo em uma transição de horário de verão. Isso evita confundir horário UTC com horário local ou presumir que o offset de Belém vale em todas as plataformas. O `GameRuntime` mantém uma única instância opcional de `HostRtcClock`, exposta por `host_rtc_clock()` e configurada com `configure_host_rtc(offset)`. Ela não existe até o adaptador fornecer um offset válido; alterações posteriores atualizam a mesma instância e preservam um relógio fixo de teste.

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

A integração do runtime agora expõe `arkeon_engine::tv_records::evaluate_native_size_contest_and_save_tv_if_larger_with_host_rtc`. Ela compõe a avaliação nativa já existente com o timestamp de `HostRtcClock` e adapta os callbacks de checksum fornecidos pelo host. O contexto C fica em uma variável local válida durante a chamada síncrona de TV Records; não é guardado em estado global nem em ponteiro temporário após o retorno. Os testes da ponte verificam a codificação da data e o encaminhamento de argumentos dos callbacks.

Ainda não existe o serviço RTC/PXI completo, dispatcher ARM7/PXI, integração com o bootstrap real de Platinum, nem ligação automática do offset local à API de fuso horário de cada plataforma. O adaptador ainda precisa obter e atualizar esse offset e construir os callbacks de checksum associados a um `SaveData` inicializado.

A presença deste módulo não significa que o jogo já esteja em boot ou que TV Records tenha sido exercitado com uma sessão real. Os testes da ponte usam contexto sintético e ainda não criam um `FieldSystem` real.

## Próximas etapas

1. Ligar a obtenção/atualização do offset local aos adaptadores Windows, Linux e Android.
2. Construir o contexto de checksum sobre o `SaveData` da sessão real e chamar a nova API a partir do fluxo de gameplay original.
3. Identificar e implementar somente os comandos RTC/NitroSDK realmente chamados pelo fluxo de Platinum.
4. Integrar RTC, SaveData e FieldSystem no bootstrap nativo do jogo.


## PXI ARM7 integration

O endpoint ARM7 do dispatcher PXI agora reconhece automaticamente a tag RTC 5 quando a mensagem chega à FIFO ARM9→ARM7. O dispatcher extrai o comando dos bits 8–14, executa `RtcArm7Device::process_command`, preserva os registradores compartilhados em `OSSystemWork`, devolve `command << 8 | result` na FIFO ARM7→ARM9 e solicita IRQ18 quando o endpoint ARM9 habilitou a notificação. Um RTC não configurado devolve o código fatal 4 em vez de deixar a chamada sem resposta.

A integração depende de a plataforma configurar o offset civil por `GameRuntime::configure_host_rtc` e do peer ARM7 host executar `PxiReceiveService::dispatch_one/dispatch_pending(Arm7)`. Ela não substitui a execução periódica do firmware ARM7 original nem altera a data/hora do sistema operacional.

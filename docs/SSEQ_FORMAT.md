# Parser e decodificador SSEQ do Arkeon

## Escopo e referências

Este documento descreve o parser standalone e o decodificador de comandos SSEQ, implementados em Rust no módulo `arkeon-nds-format::sseq`, além da execução inicial de linhas do tempo no módulo `sseq_timeline`. O código é próprio do Arkeon e não reutiliza implementação, ferramentas, testes-oráculo ou estruturas do Eidos, ndspy, NitroStudio2 ou outros projetos.

Referências públicas de formato consultadas:

- [NitroStudio2 — Sequences (.sseq)](https://gota7.github.io/NitroStudio2/specs/sequence.html), tabela de comandos e parâmetros.
- [GBATEK — DS Sound Files (SSEQ)](https://archive.ph/Ws1cO), estrutura de eventos, valor banco/programa e offsets.
- [Feshrine — Nintendo DS sound data](https://www.feshrine.net/hacking/doc/nds-sdat.php), notas, VL, controle de fluxo, parâmetros de envelope (0xD0–0xD3) e temporização SSEQ (48 ticks por semínima; padrão de 120 BPM; faixa documentada de 1 a 240 BPM).
- [GBATEK — DS sound files](https://archive.ph/Ws1cO), temporização do player SSEQ e relógio baseado no timer ARM7.
- [ndspy — soundSequence](https://ndspy.readthedocs.io/en/stable/_modules/ndspy/soundSequence.html), documentação da codificação VL, do comando 0x81 e do contêiner standalone.
- [Eidos — Audio: the engine and the ARM7 sound driver](https://github.com/Project-Holon/eidos/blob/main/docs/audio.md), revisão pública consultada em 04/12/2026, commit `44ce859d5039dd8f17afd01de1aa5b829b4a0331`.

As fontes técnicas acima são referências comunitárias e não uma especificação oficial da Nintendo. A documentação pública do Eidos é usada somente como referência de comportamento de alto nível, não como fonte de código. A compatibilidade binária com arquivos SSEQ reais de Pokémon Platinum ainda precisa ser conferida com dados selecionados localmente pelo usuário.

## Estrutura do arquivo

O arquivo SSEQ usa o cabeçalho Nitro comum de 16 bytes e um único bloco `DATA`:

| Campo | Tamanho | Interpretação |
|---|---:|---|
| Cabeçalho Nitro | 0x10 | assinatura `SSEQ`, byte order, versão, tamanho total, tamanho do cabeçalho e um bloco |
| Cabeçalho DATA | 8 bytes | assinatura `DATA` e tamanho da seção |
| Start offset | 4 bytes | offset absoluto no arquivo do primeiro byte de comando |
| Command data | variável | bytes de eventos e trilhas |

O campo Start offset fica no início do payload DATA e aponta para a área de comandos dentro do próprio arquivo SSEQ. O parser valida que esse endereço esteja depois do campo de offset e dentro da seção DATA. Ele preserva os bytes de comando por empréstimo, sem copiar o payload.

Os destinos de `OpenTrack`, `Jump` e `Call` são mantidos como offsets de 24 bits relativos ao primeiro byte da área de comandos, conforme a documentação pública de áudio consultada. O parser verifica que o destino caia dentro dessa área; ainda não verifica se o destino coincide com o início de um opcode válido.

## Modelo de comandos

`SseqFile::decode_command(offset)` decodifica um único evento por vez. O offset de entrada e `SseqCommand::next_offset()` são relativos ao primeiro byte de comando.

| Opcode | Argumentos | Modelo retornado |
|---|---|---|
| `0x00–0x7F` | velocity u8 + duração VL | Nota; a própria faixa do opcode é a tecla |
| `0x80` | duração VL | Espera |
| `0x81` | valor VL empacotado | Seleção de banco MIDI (`value >> 7`) e instrumento (`value & 0x7F`) |
| `0x93` | track u8 + destino u24 | OpenTrack |
| `0x94` | destino u24 | Jump |
| `0x95` | destino u24 | Call |
| `0xB0–0xB6` | índice de variável u8 + valor i16 | Set/Add/Subtract/Multiply/Divide/Shift/Random |
| `0xB8–0xBD` | índice de variável u8 + valor i16 | Igual, maior/menor e comparações relacionadas |
| `0xC0–0xCF` | valor u8; C3/C4 são i8 | Parâmetros de pan, volume, transpose, pitch bend, prioridade, note wait, tie, portamento e modulação |
| `0xD0–0xD6` | valor u8 | Parâmetros de envelope, loop e variável |
| `0xE0`, `0xE1`, `0xE3` | valor i16 | Mod delay, tempo e sweep |
| `0xA0` + comando | mínimo i16 + máximo i16 | O último argumento do comando é sorteado no intervalo |
| `0xA1` + comando | índice de variável u8 | O último argumento vem da variável |
| `0xA2` + comando | — | O comando só vale se a condição da trilha for verdadeira |
| `0xFC` | nenhum | LoopEnd |
| `0xFD` | nenhum | Return |
| `0xFE` | máscara u16 | AllocateTracks |
| `0xFF` | nenhum | End |

A API preserva valores de parâmetros como números brutos e aplica apenas os estados já confirmados. O comando Priority (0xC6) atualiza a prioridade explícita da trilha; a linha do tempo anexa esse valor a cada nota, mantendo None quando a trilha ainda não emitiu o comando. Os campos Attack, Decay, Sustain e Release (0xD0–0xD3) são overrides de envelope por trilha. A linha do tempo captura os quatro valores no estado da trilha e anexa esse snapshot a cada nota. A resolução SDAT combina cada override presente com o valor correspondente do NoteInfo SBNK; Release 255 preserva o sentinela SND_BANK_DISABLE_RELEASE. Os valores ADSR não devem ser interpretados como frames ou milissegundos sem a tabela de conversão do driver. O byte de velocidade das notas também é preservado integralmente; a interpretação de seus bits será consolidada com os requisitos do sequenciador.

## Valores VL e limites

Os inteiros VL usam grupos de sete bits, com o bit mais significativo indicando continuação. O parser limita cada valor a `MAX_SSEQ_VARIABLE_LENGTH_BYTES` (quatro bytes) como limite defensivo da API e retorna erro explícito quando o limite é excedido ou os bytes terminadores estão ausentes. Esse limite é uma política do Arkeon, não uma afirmação de limite máximo universal do formato.

O comando `0x81` contém um valor MIDI empacotado: os sete bits inferiores identificam o programa/instrumento e os bits superiores identificam a seleção de banco. Essa seleção não deve ser confundida automaticamente com o índice da tabela INFO BANK. A linha do tempo guarda `None` quando ainda não ocorreu `Program` e `Some(bank_id)` depois do comando; o valor zero continua sendo uma seleção explícita de banco MIDI zero.

## Variáveis, comparações e prefixos

Os prefixos são aceitos na ordem `A2` (opcional), `A0` ou `A1` (opcional) e comando. `A0`/`A1` substituem o último argumento (duração, programa, operando ou parâmetro) e são recusados antes de comandos sem esse argumento. `SseqCommand::conditional()` e `operand_source()` expõem os prefixos.

`SseqVariables` guarda 16 variáveis do player e 16 globais, iniciadas em -1. `SseqTimeline::run_with_variables` recebe os valores escritos pelo chamador e devolve o resultado. A aritmética usa 16 bits com retorno modular, divisão por zero não altera o valor e índices fora de 0..31 não têm efeito. A condição de cada trilha começa falsa. Um salto para trás sob `A2` é seguido sempre que a condição vale; sem condição continua sendo seguido uma vez, para a linha do tempo terminar.

Comportamentos conferidos no Eidos `main`, commit `31a542acc007757dd01994fec61a02289ed066fe` (04/12/2026), em `docs/audio.md` e `sdk/arm7/snd_seq.c`: valores iniciais, condição inicial, argumento resolvido mesmo quando a condição é falsa e `End` encerrando a trilha mesmo sob `A2`. A tabela pública do NitroStudio2 confirma as formas dos prefixos. O código é próprio do Arkeon; o gerador aleatório é outro (xorshift com semente fixa), pois o do hardware não é conhecido. O opcode de sweep foi corrigido de `0xE2` para `0xE3`, conforme o Eidos e a documentação do ndspy.

Outros opcodes não reconhecidos retornam erro, sem tentativa de continuar por heurística.

Os marcadores `0xD4` (Loop Start) e `0xFC` (Loop End) são executados pela linha do tempo. O contador de `D4` determina o total de passagens pelo corpo: valores positivos repetem o corpo essa quantidade de vezes, e zero cria um loop infinito. Cada trilha mantém sua própria pilha de loops, permitindo aninhamento sem compartilhar contadores entre trilhas. Um `FC` sem loop ativo não altera o fluxo. `SseqRunLimits::max_loop_depth` limita o aninhamento; `max_command_steps` também interrompe loops infinitos ou qualquer fluxo sem progresso. Os marcadores são controle de fluxo e não produzem eventos de áudio.

## API e comportamento implementado

- `SseqFile::parse(bytes)`: valida cabeçalho Nitro, versão 1.0, bloco DATA e offset inicial.
- `SseqFile::command_data()`: expõe os bytes de comando emprestados.
- `SseqFile::decode_command(offset)`: decodifica apenas um comando e informa o offset seguinte.
- `SseqCommand::offset()` e `next_offset()`: preservam a posição relativa do comando.
- `SseqCommand::kind()`: fornece a variante tipada com os parâmetros brutos ou decomposição semântica segura.
- `SseqTimeline::run(sequence, limits)`: agenda trilhas e produz eventos tipados, com limites de execução.
- `SseqTimeline::events()`, `command_steps()`, `tracks_started()` e `duration_ticks()`: expõem o resultado e as métricas da execução; a timeline diferencia `TieCommand` (uma ocorrência em todo comando C8) de `Parameter` e emite `TrackEnd` quando uma trilha termina.
- `SseqFrameTimeline::new(&timeline, output_sample_rate)`: converte os ticks em frames absolutos, aplica mudanças globais de andamento e informa o frame de key-off de cada nota.
- `SdatArchive::resolve_timeline_notes(info, sequence_index, timeline)`: converte eventos Note em notas PCM/PSG validadas, mantendo seu tick e parâmetros, inclusive prioridades CPR/PPR/PLY do INFO SEQ e prioridade explícita da trilha; usa o banco INFO associado a SEQ para seleção MIDI ausente/zero e recusa seleção não zero ainda não mapeada.
- `SdatTimelineNote::create_voice(output_sample_rate)`: cria uma voz mono PCM/PSG a partir da nota resolvida, aplica transpose e valida a faixa de tecla/timer;
- `SdatAudioVoice::render`: despacha para PCM, PSG square ou PSG noise preservando o estado incremental de cada fonte.

O parser estrutural continua sem executar comandos. A camada `SseqTimeline::run` agora inicia a trilha zero e produz eventos tipados para notas, seleção banco/programa e parâmetros. Ela mantém estado independente por trilha (tick, programa, volume, volume principal, pan, transpose, prioridade explícita, ADSR, NoteWait e pilha de loops), agenda até 16 trilhas pelo menor tick e usa o identificador da trilha como desempate. `OpenTrack` respeita a máscara `AllocateTracks`; saltos para frente são incondicionais, cada destino de salto para trás é seguido uma vez por trilha, e `Call`/`Return` usam uma pilha com profundidade limitada. `D4`/`FC` executam loops contados e aninhados; contador zero repete indefinidamente até atingir `max_command_steps`. Notas avançam o relógio pela duração quando NoteWait está ativo; `Wait` sempre avança. Os limites de comandos, eventos, chamadas e loops são configuráveis por `SseqRunLimits`.

A linha do tempo trabalha em ticks, mas a API `SseqFrameTimeline` converte os eventos para frames absolutos. As notas percorrem `SdatArchive::resolve_timeline_notes` e `SdatTimelineNote::create_voice`: eventos sem seleção de banco explícita ou com seleção MIDI zero usam o BANK associado ao INFO SEQ, percorrem SBNK→WAVEARC→SWAR→SWAV para PCM ou retornam o descritor PSG; a nota efetiva `key + transpose` cria voz incremental PCM, Square ou Noise. O player `SdatSequencePlayer` prepara essas fontes, reserva o espaço antes do render, agenda note-on/key-off em frames exatos, aplica gain (volume da sequência × volume da trilha × expression × velocity), pan e envelope ADSR e mistura a saída estéreo host.

A agenda aplica gate mínimo de 50 ms às vozes PSG. PCM one-shot estende o gate até o fim natural da amostra; quando o cursor termina, o mixer sustenta a última amostra até o gate/release completar. O alocador host mantém 16 slots físicos separados do mixer, escolhe primeiro slot livre, mantém o slot durante release, descarta notas se todos os slots estiverem ocupados e conta overflow. Testes sintéticos cobrem 17 notas simultâneas, contagem de overflow e reutilização do canal 0 após liberação.

Seleções MIDI não zero continuam recusadas com erro explícito porque seu mapeamento para INFO BANK não está confirmado. Tie possui suporte parcial no player host: o estado C8 é carregado em cada nota; a timeline gera `TieChange` somente quando o valor muda (repetir C8 com o mesmo valor não libera vozes); notas seguintes reutilizam a voz ativa por retunagem sem reiniciar sample/PSG, cursor, fase ou envelope; e `TrackEnd` libera vozes Tie e fontes contínuas/loopadas com duração zero. O player ainda não recebe os comandos reais das chamadas SND de Platinum; a implementação precisa ser validada com sequências do jogo. Pitch bend (C4/C5) altera o pitch das vozes já ativas da trilha e das notas seguintes: a timeline emite `PitchChange` com o deslocamento em 1/64 de semitom (`bend × alcance × 64 >> 7`), o player retuna as vozes da trilha no mesmo frame, preservando cursor, fase e envelope, e uma nota Tie carrega o bend vigente ao retunar a voz mantida. Um bend com índice de evento anterior à nota no mesmo frame já vem embutido na nota e não a retuna de novo. Valores fora do alcance do gerador (passo SWAV ou timer PSG) retornam erro em vez de serem truncados em silêncio. A conversão ainda não é validada bit a bit contra o driver ARM7 de Platinum. Modulação (LFO), portamento, sweep e a política completa de prioridades/roubo do driver continuam pendentes. SSAR e STRM também seguem pendentes. Os metadados CPR/PPR/PLY e C6 são preservados, mas não determinam toda a arbitragem. O player permanece headless: não há callback/dispositivo nem integração com as chamadas de som do jogo/driver ARM7.

## Conversão de ticks em frames de áudio

A linha do tempo mantém os eventos em ticks, mas o host mixer precisa posicioná-los numa taxa de amostragem explícita. A API própria `SseqFrameTimeline::new(&timeline, output_sample_rate)` executa essa conversão sem depender de um dispositivo de áudio.

A referência documental consultada descreve 48 ticks por semínima, andamento inicial de 120 BPM e valores usuais entre 1 e 240 BPM. Assim, a duração musical de um tick é `60 / (BPM * 48)` segundos e o avanço em frames é `output_sample_rate * 60 / (BPM * 48)`. O comando SSEQ `0xE1` atualiza o andamento global a partir do tick do próprio evento; alterações de andamento feitas por qualquer trilha afetam as notas das demais trilhas. Eventos no mesmo tick preservam a ordem produzida pelo sequenciador.

O cálculo usa um acumulador fixo Q32.32 por segmento de andamento e arredonda o instante absoluto uma vez, com empate para o inteiro par. Isso evita arredondar cada tick individualmente e acumular deriva. A taxa 32768 Hz é uma referência nominal, não um valor codificado na API. Andamentos fora de 1..=240, taxa zero, eventos fora de ordem e overflow retornam erros explícitos.

Cada nota recebe `frame` (início) e `note_end_frame` (fim do gate, ou key-off). `duration_frames()` informa a diferença. O player envia key-off ao envelope nesse instante; para PSG aplica gate mínimo de 50 ms, e para PCM one-shot estende o gate até o fim natural da amostra. O mixer sustenta o último valor PCM até o release terminar.

**Limite de sincronização:** este conversor representa a grade musical contínua usada para posicionar eventos do engine host. Ele não simula a quantização do driver ARM7 pelas interrupções periódicas do timer (~5,2 ms), nem o agendamento de comandos do SDK em tempo real. O ADSR é aplicado pelo host usando uma curva empírica de compatibilidade, que ainda precisa ser comparada com recursos Platinum reais e não pretende ser o temporizador interno ARM7.

## Verificação sintética

Os testes geram arquivos SSEQ artificiais em memória. Os testes do parser cobrem:

- cabeçalho Nitro, assinatura e bloco DATA;
- offset absoluto inicial padrão e offset alternativo;
- acesso zero-copy aos bytes de comando;
- decodificação de nota, espera, VL, banco/instrumento;
- OpenTrack, Jump e Call com destinos relativos;
- variáveis, comparações, prefixos e parâmetros de trilha;
- comandos C8 repetidos (cada ocorrência libera vozes), estado Tie por trilha, reuso de voz e eventos TrackEnd;
- LoopEnd, Return, AllocateTracks e End;
- VL excessivo, comando truncado, opcode desconhecido e destino fora da área.

Nenhum teste utiliza ROM, SDAT, SSEQ, firmware, sample, save ou dado extraído de Pokémon Platinum.

Os testes do sequenciador cobrem seleção de banco/programa, prioridade explícita 0xC6 preservada em notas (sem inventar prioridade padrão), agendamento de duas trilhas por tick e ID, máscara de alocação, Call/Return, salto para trás executado uma vez, loops contados simples e aninhados, loop infinito limitado pelo orçamento de comandos, limite de profundidade comparações, prefixos, salto condicional e variáveis escritas pelo chamador. Os testes SDAT também percorrem uma fixture SSEQ→linha do tempo→BANK padrão→instrumento PCM→WAVEARC→SWAR→SWAV, verificam uma nota PSG e confirmam que seleção MIDI não zero falha sem um mapeamento. SdatSequenceAudioResolver interpreta o SBNK uma vez por sequência e mantém em cache, sob demanda, os SWAR usados pelos quatro slots WAVEARC; um teste sintético confirma que notas subsequentes reutilizam o mesmo parse.

## Próximas etapas

As vozes PCM/PSG, a quantização do timer por nota, `SdatSequencePlayer`, ADSR host e o alocador de 16 slots físicos agora existem em conjunto. A resolução SDAT preserva CPR/PPR/PLY e a prioridade C6; o player ainda não usa todos esses campos para a política final de roubo. Próximas etapas: validar Tie com sequências reais de Platinum, implementar portamento e modulação, mapear seleção MIDI de bancos não zero, validar SSAR/STRM, implementar prioridade/roubo compatíveis com o driver, integrar callback/dispositivo host e conectar as chamadas ARM9/SND/ARM7. A conversão ADSR atual é um perfil empírico de host e não a implementação literal do relógio do driver.

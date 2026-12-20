# Eidos → Arkeon: matriz de paridade do áudio

Esta matriz fixa o comportamento-alvo do subsistema de áudio do Arkeon. Eidos é
referência de comportamento e validação, nunca fonte de código, assets,
fixtures, tabelas ou estruturas copiadas. O código do Arkeon permanece Rust e
deve refletir os callsites e os dados de Pokémon Platinum, não pressupostos
específicos de Pokémon Black.

## Estado observado na revisão

Repositório Arkeon: `main`, revisão consultada durante a integração do runtime compartilhado.

A implementação existente já contém:

- Leitura SDAT zero-copy e acesso a INFO, FAT e FILE.
- Decodificação SSEQ e execução determinística de trilhas, OpenTrack,
  Jump, Call/Return, loops, variáveis, comparações e prefixos A0/A1/A2.
- Resolução de SBNK, seleção de instrumentos e regiões, SWAR e SWAV.
- Decodificação de amostras PCM8, PCM16 e IMA-ADPCM.
- Fontes de voz PCM e geradores PSG, envelopes host e mixagem estéreo.
- Player headless com 16 slots locais para uso isolado.
- Engine compartilhado com 32 slots de sequência, owners monotônicos exclusivos,
  pool global de 32 trilhas SSEQ e alocador global de 16 canais físicos.
- Preparação gerenciada SDAT → SSEQ → instrumentos/amostras → engine, com
  reserva automática de trilhas no registro da sequência.
- Arbitragem de note-on pelo runtime compartilhado; roubo devolve a identidade
  da voz anterior e o engine a interrompe no mixer proprietário antes de
  renderizar o segmento seguinte.
- Liberação de canais/trilhas no fim natural ou parada explícita da sequência.
- Controles efetivos de pausa, volume, prioridade, máscara de canais e mute
  (Off/NoStop/Release/Stop) aplicados ao mixer e às reservas ativas.
- Adaptador PCM float para o engine compartilhado, com blocos limitados e sem
  I/O ou alocação no callback.

Isso ainda não prova integração completa com o jogo: o preparador gerenciado
é uma API host disponível, mas não foi ligado aos callsites reais SND/NNS de
Platinum nem a um dispositivo de áudio real.

## Matriz de paridade funcional

| Área | Comportamento-alvo observado no Eidos | Estado do Arkeon | Próxima entrega |
|---|---|---|---|
| SDAT | INFO/FAT/FILE e tabelas SEQ/BANK/WAVEARC/PLAYER | Parcialmente implementado | Cobrir todos os registros usados por Platinum e erros de carregamento |
| SSEQ | Interpretador por trilha, relógios independentes, comandos e fluxo | Base implementada | Pitch bend e Tie com bend implementados (testes sintéticos); faltam portamento, LFO/modulação, sweep e semântica completa |
| Bancos | Instrumentos single, keysplit e drumset; regiões por tecla | Parsers e resolução existentes | Testes de todos os tipos e seleção de banco/programa |
| Amostras | PCM8, PCM16, IMA-ADPCM, loop e taxa nativa | Decodificação existente | Testes de fronteira, loop e continuidade de render |
| Vozes | PCM e geradores PSG, estado independente por voz | Implementado no host | Compatibilidade fina dos parâmetros e estado de canal |
| Envelopes | Attack, decay, sustain, release e key-off | Envelope host parcial | Converter taxas Nitro conforme evidência de Platinum |
| Mixer | 16 canais globais, prioridade e roubo de canal entre players | Engine compartilhado com classes PCM/PSG/noise, ordem de canais, desempate por nível, prioridades somadas, release, locks e skip | Validar valores dinâmicos de nível e semântica por track contra o SDK efetivo de Platinum |
| Controles | Pausa, volume, prioridade, máscara de canal e modos de mute | Aplicados às vozes ativas e novas notas no engine host; serviço Platinum sincronizável | Ligar chamadas reais SND/NNS e completar expression/pan/pitch/master |
| Efeitos | Sequências de efeitos e arquivos SSAR quando usados pelo jogo | Não demonstrado ponta a ponta | Inventariar callsites Platinum e implementar apenas formatos requeridos |
| Streaming | Buffer circular, refill temporizado e controle de canal | Não demonstrado | Confirmar se Platinum usa STRM; então implementar fluxo correspondente |
| Driver do jogo | Chamadas SDK de áudio, estado, callbacks e ciclo de vida | Ausente | ABI/dispatcher host compatível com callsites reais |
| Saída host | Callback em tempo real, dispositivos e recuperação | Adaptador float headless | Adaptadores Windows, Linux e Android; underrun/retomada |
| Diagnóstico | Estado de players, trilhas, vozes e falhas | Erros de preparação e contagem de canais | Telemetria de runtime e ferramentas de inspeção |

## Semântica adicional observada no driver Eidos

A leitura da seção ARM7 de `docs/audio.md` e da interface de `sdk/arm7/snd_seq.h` acrescenta requisitos que não podem ser reduzidos a um simples alocador por prioridade:

- O driver mantém 16 players, um pool compartilhado de 32 tracks e 16 canais físicos estendidos.
- Os canais são compartilhados por todos os players; notas em canais em release são candidatas preferenciais a substituição, antes de canais com notas sustentadas.
- A prioridade é parte do estado do player/trilha e influencia a alocação; uma nota é descartada se todos os canais disponíveis forem de prioridade superior.
- Pause, skip, mute em modos distintos, máscara de canais alocáveis, variáveis locais/globais, bloqueio de canais e parada seletiva fazem parte da interface do driver.
- O driver avança em frames próprios; não basta chamar um mixer host sem modelar o clock e o estado de player/trilha.

Esses pontos são requisitos de investigação e paridade, não uma afirmação de que Platinum usa todos os comandos. O runtime Arkeon agora separa classes físicas PCM/PSG/noise, aplica a ordem de alocação própria de cada classe, escolhe a vítima pela menor prioridade efetiva e depois pelo menor nível de canal, soma prioridade de player e trilha, marca release com prioridade 1, bloqueia canais com interrupção das vozes atuais, oferece unlock/stop-unlocked e avança sequências por ticks. O nível de canal usa velocity e a envelope linear host convertida para escala logarítmica; ainda não é uma reprodução bit-exata do estado de envelope interno Nitro.

## Atualização de implementação — engine compartilhado e controles ativos

O `SdatAudioEngine` agora coordena até 32 instâncias de sequência sobre um único `SdatAudioRuntime`. Cada registro recebe um owner monotônico exclusivo; a máscara SSEQ do player é reservada no registro e liberada no encerramento.

Durante a renderização, o engine divide os blocos no próximo evento de qualquer sequência. Os note-ons reservam um dos 16 canais globais; quando ocorre roubo, o owner anterior e o handle de voz são localizados e a voz é interrompida no mixer correto antes de o segmento seguinte ser renderizado. Canais fora da máscara configurada não são escolhidos nem roubados.

Os controles `SdatPlayerControlState` são aplicados a novas notas e vozes ativas:
- Pausa congela clock e renderização daquela sequência.
- Volume atualiza o ganho das vozes já iniciadas.
- Prioridade combina prioridade do player com prioridade da trilha; mudanças do comando SSEQ Priority (C6) atualizam também as vozes ativas da trilha, sem retirar a prioridade efetiva 1 de canais em release.
- Key-off marca o canal como em release; o alocador usa prioridade efetiva 1 para esse estado e o considera na disputa global.
- `NoStop` silencia as trilhas selecionadas sem parar o sequenciamento.
- `Release` envia key-off às vozes selecionadas e suprime novos note-ons dessas trilhas.
- `Stop` interrompe imediatamente as vozes selecionadas e suprime novos note-ons.
- `Off` restaura o comportamento normal.

O adaptador `AudioEngineOutputSession` converte os controles de `PlatinumAudioService` para o engine. `prepare_sdat_sequence_managed` e `prepare_sdat_sequence_into_output` oferecem o caminho de preparação e registro automático.

**Limites ainda abertos:** o engine host continua separado do driver Nitro/NNS de Platinum. A conversão do nível de canal é aproximada (envelope linear host em escala logarítmica), e os efeitos SSEQ restantes (Tie, portamento, modulação, sweep e demais parâmetros ativos), ABI/dispatcher real, ligação dos callsites do jogo e saída de dispositivo validada permanecem pendentes. O `skip` avança uma sequência registrada e descarta sua saída; não faz `NNS_SndMain` real avançar porque os callsites ainda não estão ligados.

## Regras de implementação

1. Não substituir o interpretador atual por uma sequência linear de eventos.
2. Preservar o estado por trilha: relógio, programa, volume, expression,
   pan, transposição, variáveis, condição e pilhas de fluxo.
3. Resolver o banco selecionado e a região do instrumento antes de criar
   cada voz; nunca tratar um banco MIDI não zero como índice INFO BANK sem
   confirmar a regra de mapeamento.
4. Separar player, trilha, voz e canal físico. O limite de 16 canais pertence
   ao alocador global, não a cada player isoladamente.
5. Toda voz precisa manter estado suficiente para que renderizar em blocos
   pequenos seja equivalente a renderizar o mesmo intervalo em um único bloco.
6. O callback de áudio não pode abrir arquivos, parsear SDAT, alocar, bloquear
   em mutex ou executar trabalho de carregamento.
7. Toda semântica ainda incerta deve ser marcada como não implementada ou
   aproximada, com testes e fonte de evidência. Não alegar paridade integral
   baseada somente em parser ou build.
8. Fixtures automatizadas são sintéticas. Conteúdo extraído de jogos não entra
   no repositório, CI, releases, issues ou artefatos.

## Ordem de trabalho

1. Auditar os callsites reais de Platinum e produzir a lista fechada de APIs
   SND/NNS necessárias.
2. Implementar o dispatcher e o estado global de players/trilhas.
3. Promover a arbitragem dos 16 canais para um alocador global com prioridades,
   release e roubo de canal.
4. Completar os comandos SSEQ exigidos pelos callsites e dados do jogo.
5. Completar SSAR/STRM somente se o inventário confirmar seu uso.
6. Integrar o callback e os adaptadores de dispositivo por plataforma.
7. Validar música, efeitos, cries, pausa, transições, encerramento e retomada
   em uma sessão real de Platinum.

## Referência externa

- Eidos, documentação de áudio: https://github.com/Project-Holon/eidos/blob/main/docs/audio.md
- Eidos, levantamento dos limites de som: https://github.com/Project-Holon/eidos/blob/main/docs/research/limits/sound.md

A referência é consultada para comportamento e arquitetura. Nenhum código ou
asset desses caminhos pode ser copiado para o Arkeon.

## Estado atual — engine de áudio compartilhado

O pipeline host agora possui um coordenador real de sequências, não apenas
primitivas isoladas.

### Identidade e trilhas SSEQ

- Cada sequência registrada recebe um `owner_id` monotônico e exclusivo
  dentro do engine. O ID não depende do índice INFO SEQ nem do número do player.
- `SseqTimeline` preserva a máscara de todas as trilhas iniciadas, incluindo
  trilhas abertas sem notas; `SdatSequencePlayer::sseq_track_mask()` expõe
  essa máscara.
- `SdatAudioEngine::add_sequence` reserva as trilhas automaticamente no
  pool global de 32 entradas durante o registro/preparação.
- Parada explícita, parada por INFO SEQ/player e fim natural liberam as
  reservas da instância.

### Canais físicos e roubo de vozes

- Até 32 instâncias são coordenadas por um único `SdatAudioRuntime`.
- As notas consultam um único alocador de 16 canais físicos, respeitando a
  máscara de canais permitidos pelo player.
- O engine divide o bloco de saída no próximo evento de qualquer sequência.
  Processa key-offs de todas as sequências antes dos note-ons do mesmo frame.
- O canal em release recebe prioridade efetiva 1 para reutilização.
- Quando um canal é roubado, o runtime informa owner e handle da voz anterior;
  o engine localiza esse owner e interrompe a voz no mixer correto antes de
  renderizar o segmento seguinte.
- O encerramento de uma sequência interrompe suas vozes restantes e libera
  canais e trilhas.

### Controles efetivos

`SdatPlayerControlState` altera o comportamento do player e das vozes já
iniciadas:

- Pausa congela o clock e a renderização da sequência.
- Volume atualiza o ganho das vozes ativas e das novas notas.
- Prioridade atualiza reservas existentes e futuras.
- Máscara de canais restringe novas alocações e roubos.
- `NoStop` silencia as trilhas selecionadas sem interromper o sequenciamento.
- `Release` envia key-off às vozes selecionadas e suprime novos note-ons.
- `Stop` interrompe imediatamente as vozes selecionadas e suprime novos
  note-ons.
- `Off` restaura a reprodução normal.

`AudioEngineOutputSession` integra o engine à saída PCM float e permite
sincronizar os controles de `PlatinumAudioService`. O método
`update_player_controls` atualiza o serviço e aplica o mesmo estado aos
mixers ativos.

### Validação automatizada

Os testes novos verificam:
- owners exclusivos mesmo ao repetir INFO SEQ/player;
- reserva e liberação de trilhas;
- alocação global, roubo de canal e remoção da voz no mixer anterior;
- liberação automática no fim natural;
- alteração de ganho, prioridade e mute em uma voz ativa;
- sincronização do estado de controles do serviço Platinum.

### Diferenças ainda abertas em relação ao Eidos

O runtime compartilhado é uma implementação host própria e não deve ser
confundido com o driver ARM7 completo. Ainda faltam:
- alocação por classe de voz (PCM/PSG/noise) e ordem de canais específica;
- desempate por nível de canal/volume, em vez de apenas idade;
- prioridade efetiva combinada entre player e trilha, com defaults Nitro
  validados;
- bloqueio de canais, skip, invalidação de recursos e inspeção completa;
- todos os efeitos de SSEQ/driver sobre pan, expression, pitch, modulação,
  sweep e envelopes de hardware;
- ligação aos callsites reais SND/NNS de Pokémon Platinum;
- backend de dispositivo e validação de áudio audível em Windows, Linux e
  Android.

A API host gerenciada e seus testes não provam que o áudio do jogo já esteja
conectado ou que a paridade integral com Eidos tenha sido alcançada. Nenhum
código ou asset do Eidos é copiado: ele continua sendo a referência de
comportamento e investigação.


## Atualização — pitch bend aplicado a vozes ativas (07/12/2026)

**Referência Eidos:** `main` em `0c81629e7cc720aa484e047ae3275cbe0351fdd0` (07/12/2026), `docs/audio.md` e `docs/status.md`. Lá o pitch bend, o Tie, o portamento e o LFO alteram o som enquanto a nota toca, e o próprio Eidos registra o pitch wheel como aproximação do hardware (o driver ARM7 está fora da descompilação ARM9).

**Comportamento esperado:** C4/C5 mudam o pitch das vozes já ativas da trilha e das notas seguintes, com resolução de 1/64 de semitom, sem reiniciar cursor, fase ou envelope; Tie mantém a voz e adota o bend vigente da nova nota.

**Adaptação Platinum:** a fórmula usa os comandos SSEQ lidos das sequências de Platinum; nenhuma tabela de Black/White foi usada.

**Implementação Arkeon:** `SseqTimelineEvent::PitchChange` é consumido por `SdatSequencePlayer` nos caminhos standalone e gerenciado (engine compartilhado), respeitando a ordem de eventos no mesmo frame.

**Verificação:** testes sintéticos cobrem retune apenas da trilha afetada, bend fracionário e negativo, ordem de eventos no mesmo frame, Tie com bend, `frames_until_next_event` e a divisão de blocos do engine. Não há comparação com áudio real do jogo nem com o driver ARM7; portamento, LFO e sweep seguem pendentes.

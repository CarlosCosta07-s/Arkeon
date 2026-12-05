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
| SSEQ | Interpretador por trilha, relógios independentes, comandos e fluxo | Base implementada | Tie, pitch bend, portamento, LFO/modulação, sweep e semântica completa |
| Bancos | Instrumentos single, keysplit e drumset; regiões por tecla | Parsers e resolução existentes | Testes de todos os tipos e seleção de banco/programa |
| Amostras | PCM8, PCM16, IMA-ADPCM, loop e taxa nativa | Decodificação existente | Testes de fronteira, loop e continuidade de render |
| Vozes | PCM e geradores PSG, estado independente por voz | Implementado no host | Compatibilidade fina dos parâmetros e estado de canal |
| Envelopes | Attack, decay, sustain, release e key-off | Envelope host parcial | Converter taxas Nitro conforme evidência de Platinum |
| Mixer | 16 canais globais, prioridade e roubo de canal entre players | Engine compartilhado integrado aos note-ons, key-off, release e parada; máscara de canal respeitada | Validar prioridade, release e seleção de canal contra o SDK efetivo de Platinum |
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

Esses pontos são requisitos de investigação e paridade, não uma afirmação de que Platinum usa todos os comandos. O engine agora conecta note-ons ao alocador global e suporta máscara de canais, prioridade e os três modos de mute. Ainda não diferencia canais em release dos sustentados na política de roubo, nem modela bloqueios e skip; a política de prioridade numérica continua provisória até a auditoria dos callsites reais de Platinum e da versão correspondente do SDK.

## Atualização de implementação — engine compartilhado e controles ativos

O `SdatAudioEngine` agora coordena até 32 instâncias de sequência sobre um único `SdatAudioRuntime`. Cada registro recebe um owner monotônico exclusivo; a máscara SSEQ do player é reservada no registro e liberada no encerramento.

Durante a renderização, o engine divide os blocos no próximo evento de qualquer sequência. Os note-ons reservam um dos 16 canais globais; quando ocorre roubo, o owner anterior e o handle de voz são localizados e a voz é interrompida no mixer correto antes de o segmento seguinte ser renderizado. Canais fora da máscara configurada não são escolhidos nem roubados.

Os controles `SdatPlayerControlState` são aplicados a novas notas e vozes ativas:
- Pausa congela clock e renderização daquela sequência.
- Volume atualiza o ganho das vozes já iniciadas.
- Prioridade atualiza as reservas globais existentes e as próximas.
- Key-off marca o canal como em release; o alocador usa prioridade efetiva 1 para esse estado e o considera na disputa global.
- `NoStop` silencia as trilhas selecionadas sem parar o sequenciamento.
- `Release` envia key-off às vozes selecionadas e suprime novos note-ons dessas trilhas.
- `Stop` interrompe imediatamente as vozes selecionadas e suprime novos note-ons.
- `Off` restaura o comportamento normal.

O adaptador `AudioEngineOutputSession` converte os controles de `PlatinumAudioService` para o engine. `prepare_sdat_sequence_managed` e `prepare_sdat_sequence_into_output` oferecem o caminho de preparação e registro automático.

**Limites ainda abertos:** o engine host não substitui o driver Nitro/NNS de Platinum. A política de prioridade/roubo ainda não prioriza canais em release como a referência; não há ainda skip, locks, ABI/dispatcher real, ligação dos callsites do jogo nem saída de dispositivo validada. O callback gerenciado evita parsing e alocação de sequência, mas a integração de plataforma e medições de tempo real continuam pendentes.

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

## Atualização de implementação — máscara de trilhas do player

O player preparado agora preserva o identificador SSEQ em cada nota agendada
e expõe `sseq_track_mask()`. A máscara reúne somente as trilhas que produzem
notas na sequência; seus bits representam índices SSEQ 0–15, nunca canais
físicos.

O runtime oferece `reserve_track_mask(owner_id, mask)`, que reserva os índices
selecionados em uma única operação lógica e reverte apenas as reservas criadas
pela própria chamada se houver falha. Os handles retornam em posições que
correspondem aos números originais das trilhas.

Essa etapa permite que o preparador do player obtenha a máscara e reserve
recursos compartilhados antes do playback. Ainda não existe uma ligação
automática entre a criação do player e o runtime, nem liberação automática no
drop/fim de sequência; o chamador precisa manter o owner e liberar suas
reservas. Trilhas sem notas não entram nesta máscara porque não geram vozes
neste player de áudio host.

## Atualização de implementação — runtime passa a possuir o pool SSEQ

O `SdatAudioRuntime` agora contém o `SdatTrackPool` compartilhado, além do
registro das 16 vozes físicas. A API do runtime expõe:

- `reserve_track(owner_id, track_no)`;
- `release_track(handle)`;
- `release_tracks_for_owner(owner_id)`;
- `occupied_track_count()` e `occupied_track_mask()`.

Erros do pool são preservados como `SdatAudioRuntimeError::TrackPool`.
Os testes verificam reservas de diferentes owners, liberação seletiva,
handles obsoletos e propagação de capacidade esgotada.

Isso integra a propriedade e o ciclo de vida das reservas ao coordenador
compartilhado, mas **ainda não liga o pool ao processamento de eventos de
`SdatSequencePlayer`**. O próximo passo é associar cada note-on à trilha
SSEQ correspondente e liberar a reserva no encerramento de sua execução,
sem confundir uma trilha SSEQ com um canal físico: várias notas de uma trilha
podem disputar canais, e uma trilha pode continuar ativa entre notas.

## Atualização de implementação — pool compartilhado de trilhas SSEQ

Foi adicionado `SdatTrackPool` em
`crates/nds-format/src/sdat_track_pool.rs`, com 32 reservas simultâneas
compartilhadas entre instâncias de sequência.

- Cada reserva associa um owner de sequência a um índice de trilha SSEQ.
- Os índices por sequência são validados no intervalo 0–15.
- A mesma trilha não pode ser reservada duas vezes pelo mesmo owner.
- Handles geracionais impedem que uma referência antiga libere uma trilha
  que já foi reutilizada.
- A liberação por owner encerra todas as trilhas daquela instância.
- O pool usa array fixo, sem I/O ou alocação dinâmica nas operações.

Os testes cobrem concorrência entre owners, limite de 32 trilhas, duplicidade,
índices inválidos, reutilização de slots e liberação seletiva.

**Limite atual:** o pool ainda é uma primitiva isolada; o interpretador SSEQ e
`SdatSequencePlayer` ainda não reservam nem liberam essas entradas durante a
execução. A implementação não afirma que o limite de 32 trilhas já esteja
imposto ao áudio reproduzido. A integração exigirá que a identidade do owner
seja estável por instância de sequência e que start/stop, fim natural e
substituição liberem as trilhas corretamente.

## Atualização de implementação — controles de player

O serviço host `PlatinumAudioService` agora mantém estado fixo independente para os 16 números de player observados na interface do driver de referência:

- Pausa por player.
- Prioridade lógica para futura arbitragem.
- Volume lógico limitado a 0–127.
- Máscara de canais físicos alocáveis.
- Máscara de trilhas e modos de mute: Off, NoStop, Release e Stop.
- Consulta do estado e rejeição explícita de números fora de 0–15.

Esses controles são estado de plano de controle e possuem testes de isolamento entre players e validação de índices. **Ainda não alteram o mixer nem o interpretador SSEQ**; não anunciar pausa/mute/volume efetivos no áudio até conectar esses campos às trilhas e vozes ativas. Os valores padrão do serviço host são defaults internos, não uma afirmação de que reproduzem todos os defaults do NitroSDK.

## Atualização de implementação — runtime compartilhado

O Arkeon agora possui `SdatAudioRuntime` em
`crates/nds-format/src/sdat_audio_runtime.rs`. Ele combina o alocador fixo
com um registro fixo de 16 entradas que associa cada reserva a
`{ owner_id, SdatVoiceHandle }`.

- Uma reserva livre registra o handle concreto da voz.
- Um roubo retorna o owner anterior, o handle da voz anterior e o handle
  global invalidado. O chamador precisa interromper essa voz no player antigo.
- Liberação individual valida a geração da reserva antes de limpar o registro.
- Liberação por owner retorna os handles locais que o chamador precisa parar.
- Atualização de prioridade preserva a identidade da reserva.
- As operações usam arrays fixos e não fazem I/O, parsing ou alocação dinâmica.

**Limite atual:** o runtime ainda é uma camada de coordenação isolada. O
`SdatSequencePlayer` continua ativando notas e escolhendo seus slots locais
sem consultar este runtime. Portanto, não há ainda arbitragem global efetiva
durante a reprodução, nem interrupção automática entre players. A política
numérica de prioridade também continua provisória até a auditoria dos
callsites e da semântica Nitro/NNS de Pokémon Platinum.

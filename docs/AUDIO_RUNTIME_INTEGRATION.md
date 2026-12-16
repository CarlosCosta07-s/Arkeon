# Integração do áudio de jogo: runtime e driver hospedeiro

> Documento de arquitetura e critérios de conclusão. Não declara o áudio integrado ao jogo.

## 1. Decisão arquitetural

O Arkeon deve manter duas camadas distintas:

1. **Engine de áudio host**: decodificação SDAT/SSEQ/SBNK/SWAR/SWAV, criação de vozes PCM/PSG, mixer estéreo e renderização em blocos. É útil para testes determinísticos, diagnóstico e reprodução independente.
2. **Serviço de áudio compatível com o jogo**: superfície de chamadas NitroSDK/SND usada pelo código original de Pokémon Platinum, estado de players/trilhas/canais, comandos, prioridades, envelopes e integração com o dispositivo host.

A primeira camada não substitui a segunda. Uma sequência SSEQ reproduzida por uma fixture sintética não prova que as chamadas de som feitas por Platinum funcionam. O engine host coordena várias sequências, canais físicos globais e controles reais do mixer. O shim C host agora conecta especificamente os símbolos `SoundSystem_Init/Tick` a uma sessão vinculada por TLS; isso não liga o restante das APIs NNS/SND de playback nem implementa o driver Nitro/NNS.

O modelo do port continua nativo: não executar instruções ARM9/ARM7, não criar uma VM e não introduzir um emulador. As chamadas C do jogo devem alcançar serviços hospedeiros próprios por ABI compatível e contratos explícitos.

## 2. Referência de comportamento

Revisão consultada em 04/12/2026:

- Eidos `Project-Holon/eidos`, `main`, commit `31a542acc007757dd01994fec61a02289ed066fe`.
- `docs/audio.md`: separa o engine host do driver de som ARM7 chamado pelo jogo; descreve formatos, sequenciador, mixer e saída.
- `sdk/arm7/snd_seq.c` e `sdk/arm7/snd_hw.c`: consultados somente para observar contratos e comportamento público documentado pelo próprio projeto de referência.

Eidos é referência funcional, não fonte de implementação. Não copiar nem transplantar código, estruturas internas, scripts, fixtures, assets ou tabelas. As implementações novas devem ser originais do Arkeon e adaptadas aos callsites reais de Platinum.

## 3. Estado já existente no Arkeon

O caminho de dados do SDAT do jogo agora pode ser resolvido pelo NitroFS do cartucho: `read_platinum_sound_archive` prefere o caminho lógico `data/sound/pl_sound_data.sdat` e usa o fallback FNT físico `arc/tr_ai/graphic/mmodel/pl_sound_data.sdat` observado na ROM USA Rev. 1. A leitura mantém o limite de 64 MiB e devolve um `Vec<u8>` pertencente ao chamador. Esse vetor deve permanecer vivo durante a sessão que o empresta a `PlatinumAudioRuntime`. O construtor de `PlatinumAudioRuntime` valida o contêiner e indexa as tabelas SDAT/INFO uma única vez; o início posterior de cada sequência reutiliza os índices e prepara somente seus dados SSEQ/instrumentos. O runtime host também prepara e retém os descritores de `GROUP_GLOBAL`. O shim C define os símbolos `SoundSystem_Init/Tick`, que encaminham ao runtime vinculado por TLS; contudo, o shim ignora ChatotCry/Options, não cria heap NNS nem `NNSSndArc`, e `Tick` não equivale a `NNS_SndMain`. O comando `--run-sound-system-init` exercita essa fronteira com o SDAT local.

A revisão do Arkeon em `main` contém a seguinte infraestrutura (o inventário original foi registrado no commit `025e3de22f0d041807bedf88fb73adc3466ae7c5654476e45b79c1f7694fd74f`):

- Parsers SDAT, SSEQ, SBNK, SWAR e SWAV.
- Decodificação PCM8, PCM16 e IMA-ADPCM.
- Resolução SEQ → BANK → SBNK → WAVEARC → SWAR/SWAV para fontes PCM e identificação de instrumentos PSG.
- Linha do tempo SSEQ com trilhas, chamadas, loops, variáveis, comparações e prefixos A0/A1/A2.
- Player host isolado com vozes PCM/PSG, envelope host e mixer estéreo.
- `SdatAudioEngine`: até 32 instâncias, owners exclusivos monotônicos, pool global de 32 trilhas e alocador global de 16 canais físicos.
- Registro gerenciado reserva automaticamente todas as trilhas iniciadas pela timeline SSEQ, inclusive trilhas abertas sem notas; o fim natural e a parada explícita liberam trilhas e canais.
- Note-ons consultam o alocador global; roubos interrompem o handle anterior no mixer proprietário antes do segmento seguinte.
- Controles de pausa, volume, prioridade, máscara de canais e mute Off/NoStop/Release/Stop alteram o mixer e as reservas ativas. A prioridade de cada nota soma player + trilha; comandos SSEQ Priority atualizam reservas de vozes já ativas na trilha.
- `AudioEngineOutputSession` converte PCM para float normalizado e sincroniza `PlatinumAudioService` com os controles efetivos do engine.
- `prepare_sdat_sequence_managed` e `prepare_sdat_sequence_into_output` fazem o pipeline SDAT registrar a sequência no engine.
- Testes sintéticos; não usam dados extraídos de Platinum.

Limites conhecidos: o player host já implementa a fatia de Tie — estado por trilha, reuso da voz ativa com retunagem PCM/PSG sem reiniciar cursor/fase/envelope, e liberação por C8/fim da trilha; fontes PSG/loopadas com duração zero também permanecem ativas até a liberação da trilha. Essa implementação ainda precisa de validação com sequências SDAT reais de Platinum e de integração aos callsites SND do jogo. Portamento, pitch bend/sweep, modulação e seleção MIDI de bancos não zero continuam pendentes, assim como SSAR/STRM e a semântica completa do driver. O alocador agora distingue PCM (ordem DS completa), PSG (canais 8–13) e noise (14–15), escolhe vítimas por prioridade e nível de canal, soma player + trilha, usa prioridade efetiva 1 em release, e expõe lock/unlock/stop-unlocked. O skip processa ticks com a timeline de tempo e descarta o PCM renderizado. O nível de canal é aproximação com envelope linear, não o acumulador de envelope Nitro. A prioridade de trilha é atualizada também durante vozes sustentadas quando chega o parâmetro SSEQ Priority. O player host é acessado atualmente apenas pelo shim de `SoundSystem_Init/Tick` e por APIs do host; os callsites de start/stop/volume/pan do jogo ainda não o comandam, e o fluxo de áudio durante uma sessão real de jogo não foi comprovado.

## 4. Sequência de implementação

### Fase A — Inventário de chamadas do jogo

- Extrair da revisão autorizada e fixada de `pret/pokeplatinum` os símbolos SND/NNS realmente referenciados por Platinum.
- Agrupar por inicialização, player/seq, trilha, instrumento, canal, stream, controle global, callback e encerramento.
- Registrar para cada símbolo: assinatura C, largura/alinhamento dos tipos, estado global acessado, dependências, semântica observável e callsites.
- Separar chamadas usadas por Platinum das APIs NitroSDK que não são chamadas pelo jogo.
- Não inventar stubs de sucesso: símbolo ainda não implementado deve falhar de modo explícito e diagnosticável.

**Critério de saída:** inventário rastreável para cada símbolo SND/NNS necessário ao link e ao primeiro fluxo de inicialização.

### Fase B — ABI e dispatcher hospedeiro

- Implementar wrappers C estreitos somente onde a ABI do upstream exigir; lógica e estado permanecem em Rust.
- Definir tipos de largura fixa e contratos de ponteiro/contexto; validar alinhamento e duração de buffers.
- Implementar fila de comandos determinística entre chamadas do jogo e o serviço host, preservando ordem, parâmetros e callbacks.
- Não simular PXI/ARM7 por execução de instruções. A fronteira de serviço representa as operações de áudio necessárias ao jogo.
- Adicionar testes de layout C/Rust, ordem de comandos, callbacks síncronos/assíncronos e erros de estado.

**Critério de saída:** os callsites de inicialização e controle de sequência conseguem invocar a ABI hospedeira sem símbolo ausente ou estado fictício.

### Fase C — Estado do sequenciador e canais

- Implementar players, trilhas e estado compartilhado de variáveis com ciclo de vida explícito.
- Tie já possui suporte no player host. Executar e validar os comandos restantes requeridos por Platinum, incluindo portamento, pitch bend, sweep e LFO quando confirmados pelo contrato; verificar a sequência C8/TrackEnd com dados reais de Platinum.
- Resolver bancos MIDI não zero pelo índice correto de INFO BANK; não assumir equivalência entre banco MIDI e índice SDAT.
- Validar a arbitragem global dos 16 canais entre players, prioridades, canais em release (prioridade efetiva 1) e notas descartadas contra o SDK efetivo de Platinum.
- Validar SSAR/STRM somente se o inventário de Platinum confirmar seu uso; não anunciar suporte antes dos testes.

**Critério de saída:** sequências iniciadas pelas chamadas reais do jogo produzem eventos corretos e compartilham os canais como o driver espera.

### Fase D — Renderização em tempo real e dispositivos

- Expor uma função de renderização em blocos sem alocação, bloqueio ou I/O no callback de áudio.
- Usar ring buffer limitado entre runtime e callback; definir política explícita de underrun, overflow, pausa, retomada e encerramento.
- Separar taxa interna do mixer, taxa do dispositivo e reamostragem; medir latência e deriva.
- Implementar adaptadores próprios para Windows, Linux e Android arm64, com seleção de dispositivo e recuperação de desconexão.
- O callback deve consumir somente buffers já preparados e nunca acessar diretamente arquivos do cartucho.

**Critério de saída:** áudio audível e estável em cada plataforma suportada, com métricas e testes de continuidade em blocos.

### Fase E — Integração de ponta a ponta

- Inicializar o serviço no ciclo de vida real do jogo.
- Ligar as chamadas de áudio de Platinum ao dispatcher e ao mixer.
- Verificar música, efeitos, cries, transições, pausa, mudança de mapa, encerramento e retomada.
- Comparar resultados com testes determinísticos independentes e registros de diagnóstico.
- Confirmar que nenhum arquivo de jogo, sample, SDAT extraído ou save é enviado ao Git, CI, artefatos ou releases.

**Critério de saída:** áudio validado durante uma sessão real de Platinum em Windows, Linux e Android arm64, cada alvo com evidência própria.

## 4.1. Encerramento de recursos por instância

O método de baixo nível `SdatAudioRuntime::release_sequence_owner` combina a liberação dos canais físicos registrados e das trilhas SSEQ de um owner, devolvendo os handles de voz que o chamador deve interromper nos mixers correspondentes.

O engine gerenciado agora executa esse ciclo automaticamente: cada instância recebe um owner exclusivo, registra sua máscara de trilhas no momento da preparação e libera canais/trilhas ao parar ou terminar naturalmente. No caso de roubo, a voz antiga é removida do mixer do owner anterior antes de renderizar o próximo segmento.

## 4.2. Engine compartilhado e controles

O `SdatAudioEngine` mantém 32 slots de sequência e um único `SdatAudioRuntime`. A identidade do owner é monotônica e independente de `sequence_id` e `player_no`, permitindo reiniciar o mesmo índice sem reutilizar a propriedade anterior.

A renderização é segmentada no próximo evento de qualquer sequência ativa. O engine processa os key-offs de todas as sequências antes dos note-ons do mesmo frame. A arbitragem separa PCM (ordem 0,2,4,5,6,7,1,3,8–15), PSG (8–13) e noise (14–15); após esgotar os canais livres compatíveis, escolhe menor prioridade efetiva e, no empate, menor nível de canal. A prioridade solicitada é player + trilha (saturada em 255); canais em release têm prioridade efetiva 1. Locks interrompem as vozes atuais e impedem novas alocações; stop-unlocked preserva os canais bloqueados. Em caso de roubo ou lock, o engine encontra a instância anterior e interrompe a voz por handle no mixer correto. A máscara de canais do player limita tanto a alocação livre quanto os candidatos a roubo.

`SdatPlayerControlState` é aplicado ao player e às vozes existentes. Pausa congela o clock e o mixer; volume recalcula o ganho das vozes ativas; prioridade atualiza reservas globais; NoStop silencia sem interromper; Release envia key-off e impede novos note-ons selecionados; Stop remove imediatamente as vozes selecionadas. O adaptador `AudioEngineOutputSession::sync_player_controls` importa o estado atual de `PlatinumAudioService`; `update_player_controls` atualiza o serviço e sincroniza o mesmo estado com os mixers ativos.

O callback não executa parsing nem registra sequências. A criação de sequência, a reserva de trilhas e a sincronização de controles pertencem à preparação/controle fora do callback. `skip_sequence_ticks` avança somente a instância solicitada, aplicando eventos e envelopes em blocos de scratch sem emitir amostras; `skip_player_ticks` percorre as sequências do player. Ainda falta a validação de tempo real em dispositivos Windows/Linux/Android e a integração com o dispatcher de chamadas reais de Platinum.

## 5. Matriz de testes obrigatória

| Camada | Verificação mínima |
|---|---|
| ABI | `sizeof`, alinhamento, offsets e chamadas C/Rust |
| Dispatcher | Ordem, parâmetros, fila cheia, callback e cancelamento |
| Sequenciador | Trilhas simultâneas, loops, variáveis, Tie e controles |
| Resolução SDAT | Banco, instrumento, região, sample e erros explícitos |
| Mixer | Saturação, pan, envelope, 16 canais e prioridade |
| Callback | Sem alocação/bloqueio, underrun, pausa e retomada |
| Continuidade | Saída em um bloco idêntica à saída em blocos menores |
| Plataforma | Build e teste separado em Windows, Linux e Android arm64 |
| Jogo real | Música e efeitos acionados pelos callsites originais |

Fixtures automatizadas devem ser sintéticas. Validação adicional com dados reais acontece somente localmente, a partir dos arquivos escolhidos pelo usuário, sem armazenar ou distribuir conteúdo extraído.

## 6. Regras de conclusão

- Parser concluído não significa sequenciador concluído.
- Player headless concluído não significa driver do jogo concluído.
- Build Android arm64 não significa APK jogável.
- CI verde não significa áudio audível.
- Não marcar uma fase como concluída sem evidência reproduzível e documentação atualizada.
- Atualizar este documento quando a implementação mudar; manter a separação entre comportamento observado, implementação e pendências.

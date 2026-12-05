# Integração do áudio de jogo: runtime e driver hospedeiro

> Documento de arquitetura e critérios de conclusão. Não declara o áudio integrado ao jogo.

## 1. Decisão arquitetural

O Arkeon deve manter duas camadas distintas:

1. **Engine de áudio host**: decodificação SDAT/SSEQ/SBNK/SWAR/SWAV, criação de vozes PCM/PSG, mixer estéreo e renderização em blocos. É útil para testes determinísticos, diagnóstico e reprodução independente.
2. **Serviço de áudio compatível com o jogo**: superfície de chamadas NitroSDK/SND usada pelo código original de Pokémon Platinum, estado de players/trilhas/canais, comandos, prioridades, envelopes e integração com o dispositivo host.

A primeira camada não substitui a segunda. Uma sequência SSEQ reproduzida por uma fixture sintética não prova que as chamadas de som feitas por Platinum funcionam. O preparador de sequência agora liga os parsers e o player host até uma sessão de saída, mas ainda não é chamado pelos callsites de Platinum nem fornece um driver Nitro/NNS.

O modelo do port continua nativo: não executar instruções ARM9/ARM7, não criar uma VM e não introduzir um emulador. As chamadas C do jogo devem alcançar serviços hospedeiros próprios por ABI compatível e contratos explícitos.

## 2. Referência de comportamento

Revisão consultada em 04/12/2026:

- Eidos `Project-Holon/eidos`, `main`, commit `31a542acc007757dd01994fec61a02289ed066fe`.
- `docs/audio.md`: separa o engine host do driver de som ARM7 chamado pelo jogo; descreve formatos, sequenciador, mixer e saída.
- `sdk/arm7/snd_seq.c` e `sdk/arm7/snd_hw.c`: consultados somente para observar contratos e comportamento público documentado pelo próprio projeto de referência.

Eidos é referência funcional, não fonte de implementação. Não copiar nem transplantar código, estruturas internas, scripts, fixtures, assets ou tabelas. As implementações novas devem ser originais do Arkeon e adaptadas aos callsites reais de Platinum.

## 3. Estado já existente no Arkeon

A revisão do Arkeon em `main`, commit `025e3de22f0d041807bedf88fb73adc3466ae7c5654476e45b79c1f7694fd74f`, confirma:

- Parsers SDAT, SSEQ, SBNK, SWAR e SWAV.
- Decodificação PCM8, PCM16 e IMA-ADPCM.
- Resolução SEQ → BANK → SBNK → WAVEARC → SWAR/SWAV para fontes PCM e identificação de instrumentos PSG.
- Linha do tempo SSEQ com trilhas, chamadas, loops, variáveis, comparações e prefixos A0/A1/A2.
- Player host headless com vozes PCM/PSG, envelope host, mixer estéreo e reserva de 16 slots físicos por sequência.
- Adaptador de saída `AudioOutputSession`, que converte o PCM estéreo para float normalizado em blocos limitados sem alocar no callback.
- Preparador `arkeon_engine::audio_sequence::prepare_sdat_sequence`: recebe bytes SDAT mantidos pelo chamador, resolve INFO SEQ/FAT/SSEQ, executa a linha do tempo, converte ticks para frames, resolve BANK/SBNK/WAVEARC/SWAR/SWAV e devolve uma sessão pronta para renderização.
- Testes sintéticos; não usam dados extraídos de Platinum.

Limites conhecidos: Tie, portamento, modulação e sweep ainda não estão executados integralmente; seleção MIDI de bancos não zero, SSAR/STRM e política completa de prioridade/roubo de canal permanecem pendentes. O player não recebe as chamadas SND reais do jogo e não entrega áudio a um dispositivo.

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
- Executar os comandos SSEQ requeridos por Platinum, incluindo Tie, portamento, pitch bend, sweep e LFO quando confirmados pelo contrato.
- Resolver bancos MIDI não zero pelo índice correto de INFO BANK; não assumir equivalência entre banco MIDI e índice SDAT.
- Implementar arbitragem global dos 16 canais entre players, prioridades, canais liberados e notas descartadas.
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

O método `SdatAudioRuntime::release_sequence_owner` combina a liberação dos canais físicos registrados e das trilhas SSEQ reservadas para o mesmo owner. A operação devolve um array fixo com os handles das vozes que ainda precisam ser interrompidas no mixer do player correspondente, além das quantidades de vozes e trilhas liberadas.

O owner deve identificar uma instância exclusiva de sequência, não apenas o número reutilizável de um player. O método não interrompe mixers por conta própria e não deve ser chamado dentro do callback: o chamador deve consumir os handles retornados, interromper as vozes nos mixers corretos e só então descartar a sessão. Isso prepara um encerramento consistente, mas ainda não liga automaticamente `SdatSequencePlayer` ao runtime compartilhado.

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

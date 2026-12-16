# Inventário inicial de callsites de áudio de Pokémon Platinum

> Auditoria estática inicial da revisão autorizada de pret/pokeplatinum. Este inventário identifica superfícies chamadas pelo jogo; não afirma que o Arkeon já as implementa.

## Fonte e proveniência

- Repositório: https://github.com/pret/pokeplatinum
- Revisão fixada pelo Arkeon: `79f40c44924565dc1e88a498db9728f633dabe01`
- Arquivos inspecionados inicialmente: `src/sound_system.c`, `src/sound_playback.c`, `src/sound_chatot.c`, `src/nintendo_wfc/voice_chat.c` e `include/sound_system.h`.
- Auditoria complementar em 06/12/2026: `src/sound.c`, localizada por busca de símbolos `NNS_Snd` na revisão fixada.
- Esta é uma varredura dos callsites nesses arquivos centrais, não uma busca exaustiva de todos os símbolos de áudio da árvore.

O código upstream permanece sujeito aos créditos e limites de `docs/UPSTREAM_ATTRIBUTION.md`. Este documento registra nomes e contratos observados; não copia implementação.

## 1. Inicialização e ciclo de vida

| API chamada pelo jogo | Callsite/uso observado | Serviço host necessário |
|---|---|---|
| `NNS_SndInit` | `SoundSystem_Init` | Inicialização idempotente do serviço |
| `MIC_Init` | Inicialização de som/Chatot | Serviço de captura opcional |
| `PM_SetAmp`, `PM_SetAmpGain` | Configuração do amplificador | Política de saída/ganho; não presumir amplificador físico |
| `NNS_SndHeapCreate` | Heap de áudio | Heap/arena com alinhamento e handles compatíveis |
| `NNS_SndArcInit` | Abre o arquivo de recursos SDAT do jogo | Archive provider sobre NitroFS/FS |
| `NNS_SndArcPlayerSetup` | Prepara players | Estado de players e tracks |
| `NNS_SndHandleInit` | Inicializa handles persistentes | Handles host com ciclo de vida validado |
| `NNS_SndMain` | Chamado a cada `SoundSystem_Tick` | Avanço determinístico do runtime; não bloquear o loop do jogo |

## 2. Heap e carregamento de recursos

Callsites em `sound_system.c`:

- `NNS_SndHeapSaveState` / `NNS_SndHeapLoadState`: checkpoints usados para separar grupos persistentes, BGM, SFX e fanfarra.
- `NNS_SndArcLoadGroup`: carrega grupo de recursos.
- `NNS_SndArcLoadSeq` / `NNS_SndArcLoadSeqEx`: carrega sequências, com flags explícitas na variante Ex.
- `NNS_SndArcLoadWaveArc`: carrega WaveArc.
- `NNS_SndArcLoadBank`: carrega banco de instrumentos.

O serviço não pode tratar IDs de grupo, sequência, banco e WaveArc como o mesmo espaço de nomes. O carregamento deve respeitar o heap selecionado, limites, falhas de alocação e rollback de estado. A leitura do archive deve usar o FS host do Arkeon, sem extrair conteúdo para dentro do repositório.

## 3. Playback, controle e handles

Callsites em `sound_playback.c` e `sound_system.c`:

| API | Uso observado | Requisito |
|---|---|---|
| `NNS_SndArcPlayerStartSeq` | Inicia BGM, SFX e cries por handle | Resolver SEQ/BANK e associar player |
| `NNS_SndArcPlayerStartSeqEx` | Inicia sequência com player/bank/wave overrides | Validar cada override e fallback |
| `NNS_SndPlayerStopSeq` | Para sequência pelo handle | Fade e encerramento por handle |
| `NNS_SndPlayerStopSeqBySeqNo` | Para por ID de sequência | Busca sem invalidar handles alheios |
| `NNS_SndPlayerStopSeqByPlayerNo` | Para por player number | Encerrar tracks do player |
| `NNS_SndPlayerStopSeqAll` | Para todos os players | Encerramento global ordenado |
| `NNS_SndHandleReleaseSeq` | Libera sequência associada ao handle | Estado stale/double release explícito |
| `NNS_SndPlayerSetTrackPan` | Altera pan de tracks selecionadas | Aplicar em vozes ativas e futuras |

O código de Platinum mantém handles distintos para BGM de campo, BGM comum, fanfarra, efeitos e cries. O serviço host deve preservar essa separação e não reduzir todo playback a uma única sequência global.

## 4. WaveOut, cries e áudio capturado

Callsites em `sound_chatot.c` e `sound_playback.c`:

- `Sound_PlayWaveOut`, `Sound_StopWaveOut` e `Sound_StopWaveOutReversed`.
- `Sound_GetWaveOutHandle`.
- `Sound_SetWaveOutVolume`, `Sound_SetWaveOutPan` e `Sound_SetWaveOutSpeed`.
- `Sound_StartMicAutoSampling` e `Sound_StopMicAutoSampling`.
- `MIC_StartAutoSamplingAsync`, `MIC_GetLastSamplingAddress` e `MIC_StopAutoSampling`.

Chatot usa captura de microfone e um buffer de áudio do usuário; cries podem usar playback invertido, alteração de pitch, volume, pan, duração e eco. Esses caminhos são diferentes da reprodução SSEQ/SDAT e exigem uma fonte PCM/WaveOut independente, além de política de permissão e disponibilidade do microfone no host.

**Fallback obrigatório:** quando captura de microfone não estiver disponível ou o usuário negar permissão, não bloquear a inicialização geral do áudio. Retornar falha explícita para a função dependente do microfone e manter BGM/SFX funcionais.

## 5. Streaming e voice chat

`src/nintendo_wfc/voice_chat.c` contém uma superfície adicional:

- `NNS_SndStrmInit`
- `NNS_SndStrmAllocChannel` / `NNS_SndStrmFreeChannel`
- `NNS_SndStrmSetVolume`
- `NNS_SndStrmSetup`
- `NNS_SndStrmStart` / `NNS_SndStrmStop`
- Callback de stream com buffers de envio/recepção, além de captura MIC.

Este caminho está ligado ao subsistema Nintendo WFC/VCT e não deve ser confundido com o mixer de música. A compatibilidade de rede/serviço remoto é uma decisão separada; o Arkeon não deve fingir que voice chat está operacional apenas por implementar o callback local. Até existir backend autorizado e testável, a capacidade deve permanecer desativada com diagnóstico claro, sem impedir áudio offline.

## 6. Ordem de implementação recomendada

1. ABI e ciclo de vida: `NNS_SndInit`, heap, archive, handles e `NNS_SndMain`.
2. Recursos: grupos, SEQ, BANK e WaveArc com estados de heap reproduzíveis.
3. Playback básico: start/stop por handle, sequência e player; BGM/SFX/fanfare.
4. Estado por track: pan, volume, pitch, fade, prioridades e transições.
5. WaveOut para cries e Chatot; captura de microfone como recurso opcional.
6. Streaming local e, somente após decisão de produto/serviço, voice chat remoto.

## 7. Lacunas desta auditoria

- Ainda falta varrer a árvore inteira por `NNS_Snd`, `SND_`, `MIC_`, `PM_` e wrappers de `Sound_*`.
- Os protótipos centrais de inicialização/heap/archive/player foram verificados nos headers NitroSystem fixados; permanecem pendentes os layouts transitivos completos usados em runtime, os contratos de serviço ARM7/PM/captura e a ligação dos callsites ao host.
- Ainda falta classificar cada símbolo como necessário ao primeiro boot, necessário ao gameplay posterior ou opcional (Chatot/microfone/WFC/stream).
- A lista não comprova que qualquer símbolo esteja implementado no Arkeon.

Não adicionar stubs que retornem sucesso sem executar o contrato. Cada símbolo deverá receber um teste de ABI/semântica e um estado explícito de suporte antes de ser ligado ao runtime.

## 8. Estado de integração dos callsites reais (05/12/2026)

A auditoria confirmou os callsites `NNS_SndInit`, `NNS_SndHeapCreate`, `NNS_SndArcInit`, `NNS_SndArcPlayerSetup`, `NNS_SndMain`, `NNS_SndArcPlayerStartSeq`/`StartSeqEx`, as variantes `NNS_SndPlayerStopSeq*`, `NNS_SndHandleReleaseSeq` e `NNS_SndPlayerSetTrackPan` nos fontes Platinum fixados acima. Também há caminhos independentes WaveOut/Chatot/MIC e streaming/WFC.

**A integração parcial mudou desde esta auditoria histórica.** O build não compila `src/sound_system.c` nem `src/sound_playback.c`; em vez disso, `platinum_audio_sound_system_host.c` define os símbolos C `SoundSystem_Init/Tick` e encaminha essas chamadas à sessão `PlatinumAudioRuntime` vinculada por TLS. O host lê o SDAT por NitroFS, mantém descritores de `GROUP_GLOBAL` e atualiza um tick de controle; o comando `--run-sound-system-init` chama o shim C com ponteiros opcionais nulos para diagnosticar essa etapa. Isso não implementa a ABI NitroSystem/NNS: não existe heap `NNSSndHeap`, `NNSSndArc`, setup de players/handles, fila ou driver ARM7, nem chamada a `NNS_SndMain`. Os callsites de playback `NNS_SndArcPlayerStartSeq`, stop, pan, WaveOut e outros ainda não são fornecidos ao jogo, e não há comprovação de BGM/SFX audíveis numa sessão real. Os placeholders de `crates/pokeplatinum/shims/nnsys.h` continuam restritos a probes de parse/save e não podem ser usados como layout NitroSystem ABI.

A ligação real depende de: (1) headers Nitro/NNS autênticos e revisados para cada assinatura/layout; (2) inclusão controlada das unidades C reais do Platinum no build nativo, ou migração funcional equivalente para Rust; (3) implementação de ABI/dispatcher sem stubs falsos; (4) mapeamento de heap, archive, SEQ/BANK/WAVEARC e handles; (5) testes que invoquem os próprios callsites e demonstrem start/stop/track control em uma execução local com dados do usuário. Até esses critérios passarem, o estado permanece **inventariado, não integrado**.


## 9. Auditoria complementar do controlador de cenas Platinum (06/12/2026)

A busca por `NNS_Snd` na revisão fixada de `pret/pokeplatinum` também localizou `src/sound.c`, que não estava na lista inicial de arquivos inspecionados. A leitura desse arquivo amplia o inventário: não basta ligar start/stop de sequência; o próprio jogo possui um controlador de cenas e políticas de canal que coordenam BGM, SFX, fanfarra, WaveOut e transições.

Comportamentos observados em `src/sound.c`:

- `Sound_SetSceneAndPlayBGM` escolhe fluxos diferentes para campo, batalha, Contest, título, encerramento e cenas/subcenas especiais. A mudança de cena pode ser ignorada quando a cena já está ativa.
- A troca de BGM de campo consulta a sequência atual e a próxima, altera estado de banco/heap, interrompe sons anteriores e preserva a distinção entre BGM de campo e outros players.
- `Sound_ConfigureBGMChannelsAndReverb` aplica configurações por contexto. As máscaras observadas incluem `0x07FF` (canais normais) e `0x7FFF` (canais extras); esses valores devem ser validados contra os headers/driver Nitro fixados antes de serem tratados como contrato final do host.
- O jogo controla pausa, volume inicial e rampas de volume por handle; consulta parâmetros de sequência, banco associado, número da sequência e tick atual.
- O jogo usa WaveOut de forma independente de SSEQ: aloca/libera canais, inicia/paralisa playback, consulta estado e altera pan, velocidade e volume.
- Existem caminhos para reprodução invertida de WaveArc, leitura de dados do archive, captura/reverb/efeitos, pitch e tempo por trilha, flag mono e volume master.

Essa descoberta muda a ordem prática da integração: depois de ABI/heap/archive/handles, o primeiro fluxo ponta a ponta precisa preservar a orquestração de cenas do jogo, e não apenas chamar `start_sequence` diretamente. O dispatcher deverá receber os comandos na ordem em que os callsites os emitem e aplicar controles às vozes já ativas e às notas futuras.

## 10. Revisão atual da referência Eidos para áudio (06/12/2026)

- Repositório: `Project-Holon/eidos`, branch `main`.
- HEAD consultado: `5a0ea3f9ba0b20afb08a9e762999dbb31b58fc45` (2026-12-06 10:09:05 UTC).
- Documento consultado: `docs/audio.md`.

A documentação atual continua separando explicitamente o engine de áudio host do driver ARM7 chamado pelo código do jogo. O engine de host não substitui o contrato do driver: os callsites do jogo precisam de um caminho próprio de serviço, estado de players/trilhas, comandos, canais físicos e integração com a saída. A referência descreve SDAT/INFO/FAT/FILE, SBNK/SWAR/SWAV, interpretação SSEQ por trilha, mixer PCM/PSG em 16 canais e renderização em blocos com estado persistente por voz. O Arkeon deve reproduzir os comportamentos que forem confirmados para Platinum, mas com código e testes próprios; diferenças ou aproximações observadas no Eidos não devem ser copiadas automaticamente sem validação no SDK/dados de Platinum.

**Próximo incremento de código:** construir a fronteira ABI/dispatcher para os callsites reais de inicialização e ciclo de vida (`NNS_SndInit`, heap, archive, handles e `NNS_SndMain`), começando pelos protótipos Nitro/NNS verificados. Em seguida, ligar o primeiro caminho de sequência e a orquestração de cenas. WaveOut, captura MIC, reverb e streaming permanecem subsistemas separados; não devem ser simulados como SSEQ.


## 11. Contratos NitroSystem verificados para a próxima integração (06/12/2026)

A revisão de `pret/pokeplatinum` fixada pelo Arkeon aponta para `subprojects/NitroSystem.wrap` em `21c8fd078fdda34f3c2622ef0751d00adaacf890`. Foram lidos apenas os contratos públicos dos headers `include/nnsys/snd/main.h`, `heap.h`, `sndarc.h`, `sndarc_player.h` e `player.h`, além do fluxo de inicialização/atualização em `libraries/snd/src/main.c`. Nenhum código do NitroSystem ou Eidos foi integrado.

Assinaturas observadas nessa revisão:

| Símbolo | Protótipo | Papel |
|---|---|---|
| `NNS_SndInit` | `void NNS_SndInit(void)` | Inicializa o subsistema global NNS de som uma única vez. |
| `NNS_SndMain` | `void NNS_SndMain(void)` | Processa atualizações periódicas do subsistema de som. |
| `NNS_SndHeapCreate` | `NNSSndHeapHandle NNS_SndHeapCreate(void *startAddress, u32 size)` | Cria o heap NNS sobre o buffer fornecido. |
| `NNS_SndArcInit` | `void NNS_SndArcInit(NNSSndArc *arc, const char *filePath, NNSSndHeapHandle heap, BOOL symbolLoadFlag)` | Abre e associa o archive SDAT; a variante `NNS_SndArcInitWithResult` retorna `BOOL`. |
| `NNS_SndArcPlayerSetup` | `BOOL NNS_SndArcPlayerSetup(NNSSndHeapHandle heap)` | Prepara os players associados ao archive/heap. |
| `NNS_SndHandleInit` | `void NNS_SndHandleInit(NNSSndHandle *handle)` | Inicializa um handle de reprodução. |

`NNS_SndInit` não é apenas um flag local: a implementação de referência chama `SND_Init`, instala callbacks de suspensão/retomada pelo Power Manager e inicializa o gerenciador de recursos e a captura. `NNS_SndMain` drena respostas do driver ARM7, atualiza players e captura e, fora de `SDK_SMALL_BUILD`, também atualiza streams. O Arkeon ainda não implementa esses serviços como uma unidade integrada. Portanto, exportar esses símbolos como sucesso agora ou mapear `NNS_SndMain` somente para incrementar um contador seria incorreto.

`NNSSndArc` inclui tipos transitivos NitroFS/`FSFile` e seu layout depende dos headers oficiais completos; os placeholders de `crates/pokeplatinum/shims/nnsys.h` continuam restritos aos probes de parse/save e não podem servir de ABI. O Arkeon agora acrescenta `arkeon_engine::platinum_audio_runtime::PlatinumAudioRuntime`, uma sessão host própria que conecta o plano de controle Platinum ao pipeline SDAT/SSEQ existente: valida/prepara sequências reais ao iniciá-las, mantém handles/owners sincronizados com rollback em falhas, aplica controles de player ao mixer e oferece renderização PCM. A sessão usa bytes SDAT fornecidos pelo chamador e disponibilidade lógica host; não cria heap NNS, não implementa a fila/driver ARM7, não exporta `NNS_SndInit`/`NNS_SndMain` e não liga os callsites C reais do jogo. O próximo incremento de código ainda precisa definir e integrar a fronteira host para o driver/filas ARM7, ciclo de vida ABI de heap/archive e atualização de vozes antes de ligar os símbolos originais. Para o comportamento do subsistema host, a referência contínua permanece [Eidos audio.md](https://github.com/Project-Holon/eidos/blob/main/docs/audio.md), HEAD `5a0ea3f9ba0b20afb08a9e762999dbb31b58fc45`; os contratos de Platinum e NitroSystem continuam sendo a fonte para assinatura e adaptação.

## 12. Parada coordenada de sequências por identidade (06/12/2026)

Na revisão atual do Eidos (`main` em `5a0ea3f9ba0b20afb08a9e762999dbb31b58fc45`), `docs/audio.md` descreve sequências gerenciadas por player dentro do limite global de 16 canais físicos e separa esse mixer host do driver ARM7. No código fixado de Platinum, `Sound_SetSceneAndPlayBGM` evita reiniciar uma cena já ativa e escolhe fluxos de campo, batalha, Contest, cenas de título/encerramento e subcenas; o sistema também mantém papéis separados para BGM de campo, BGM normal, fanfarra e grupos SFX.

O incremento Arkeon expõe na sessão host `stop_sequence_by_id`, `stop_sequences_by_player` e `stop_all_sequences`. As operações localizam os handles daquela sessão, encerram cada owner no mixer e liberam o handle de controle, para que o estado lógico e a saída compartilhem o mesmo ciclo de vida. Isso adapta semânticas observadas em Platinum e Eidos sem copiar código. As funções ainda são API Rust do host: os callsites C originais, fades temporizados e o controlador de cenas não estão ligados.

**Próximo incremento:** representar a troca/repetição de cena Platinum e a transição entre BGM de campo e BGM de outras cenas, preservando os players separados; validar os tempos de fade e os estados de banco contra os callsites fixados antes de conectá-los.


## 13. Estado e roteamento de cenas Platinum (06/12/2026)

Referência de comportamento: Eidos `main`, HEAD `5a0ea3f9ba0b20afb08a9e762999dbb31b58fc45`, com o mixer host separado do driver ARM7 em `docs/audio.md`. Fonte para a adaptação de Platinum: `pret/pokeplatinum` na revisão autorizada/fixada `79f40c44924565dc1e88a498db9728f633dabe01`, em `include/sound.h` (enum `SoundScene`) e `src/sound.c` (`Sound_SetSceneAndPlayBGM`).

O Arkeon adiciona `PlatinumAudioSceneController` e `PlatinumAudioScenePlan`, integrados à sessão `PlatinumAudioRuntime`. O estado reproduz a comparação separada de cena principal e subcena: repetir a identidade corrente retorna `Unchanged`; uma cena principal atualiza o campo principal e zera a subcena; uma subcena altera apenas seu próprio campo. O plano diferencia campo, batalha, Contest, cenas especiais 7/11, título, ending, cena 2, cutscenes, subcenas que carregam recursos sem tocar o BGM recebido e valores sem ação neste switch. O plano também marca o perfil de canais/reverb em cenas 1, 2, 4 e 14 e o reset do atraso de fanfarra na cena de campo.

Esse resultado é um plano de despacho, não execução completa: heap states, grupos SFX, fades, pausa/resume, escolha de player e início efetivo da música ainda aguardam integração com o runtime host e os callsites Platinum. Não foram incluídos no Git dados de jogo nem código extraído.

**Próximo incremento:** implementar no mixer host as rampas de volume e o estado de transição usados pelo controlador Platinum, depois ligar apenas rotas cuja sequência, player e grupo de recursos possam ser resolvidos do SDAT do usuário.

## 14. Shim host parcial de SoundSystem e auditoria de NitroMain (15/12/2026)

O arquivo `crates/pokeplatinum/src/platinum_audio_sound_system_host.c` agora define os símbolos C `SoundSystem_Init(ChatotCry *, Options *)` e `SoundSystem_Tick(void)` usados pelo objeto de `NitroMain`. O shim ignora os ponteiros opcionais ChatotCry/Options no host, chama os entrypoints Rust da sessão vinculada por TLS e mantém um status host consultável. A inicialização prepara os metadados do grupo persistente `GROUP_GLOBAL`; o tick avança o serviço de controle. Isso não é a implementação original de `src/sound_system.c` e não chama `NNS_SndInit`, `NNS_SndHeapCreate`, `NNS_SndArcInit`, `NNS_SndArcPlayerSetup`, `NNS_SndHandleInit` nem `NNS_SndMain`.

O CLI adiciona `--run-sound-system-init`: resolve primeiro o caminho lógico `data/sound/pl_sound_data.sdat` e, quando a FNT da ROM USA Rev. 1 não o contém, usa `arc/tr_ai/graphic/mmodel/pl_sound_data.sdat`; então lê o SDAT do NitroFS, cria `PlatinumAudioRuntime`, resolve `GROUP_GLOBAL` e invoca os símbolos C com os argumentos opcionais nulos. É um diagnóstico local da ponte e dos metadados reais do SDAT, não uma sessão de gameplay nem uma validação de áudio audível. O teste automatizado também invoca os mesmos símbolos C e verifica binding TLS aninhado e falha fechada sem sessão.

A auditoria de closure direta de `NitroMain` na CI Linux do commit `b1a87082` (run #49678236889) encontrou 62 referências externas alcançáveis: 37 definidas por outros membros C de `arkeon-pokeplatinum`, 25 pelos demais arquivos estáticos/rlibs do workspace e duas sem definição no workspace (`__stack_chk_fail` e `abort`, do runtime C). `SoundSystem_Init/Tick` não aparecem mais entre as pendências da closure de primeiro nível. A auditoria não segue callbacks/ponteiros de função nem dependências transitivas e não liga nem executa `NitroMain`; o relatório não comprova que o boot completo está pronto.

Próxima fronteira de áudio: substituir a preparação host limitada pelos contratos NitroSystem completos de heap/archive/player, adicionar dispatcher de comandos e estado de canais, e só então conectar os callsites de sequência/efeitos e o driver de saída. Não usar o sucesso do shim como substituto de reprodução real.


## 15. Resolução de caminho SDAT para Platinum USA Rev. 1 (16/12/2026)

O código upstream de `SoundSystem_Init` mantém o caminho lógico `data/sound/pl_sound_data.sdat`. A inspeção da FNT da ROM Platinum USA Rev. 1 usada para validação local mostrou que o arquivo SDAT com `GROUP_GLOBAL` está nomeado fisicamente como `arc/tr_ai/graphic/mmodel/pl_sound_data.sdat`. O helper `read_platinum_sound_archive` agora prefere o nome lógico original e, somente quando ele não existe na FNT, seleciona esse caminho físico alternativo. O CLI reporta o caminho encontrado; testes sintéticos cobrem preferência, fallback e ausência de ambos.

Essa resolução é apenas para localizar o mesmo recurso na NitroFS da revisão identificada. Não altera o literal de caminho observado no fonte original, não exporta uma nova ABI NNS e não comprova playback. O SDAT continua sendo lido do cartucho local e não é incluído no repositório nem na CI.

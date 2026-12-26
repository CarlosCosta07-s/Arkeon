# Plano PC-first: primeiro boot visual de Pokémon Platinum

**Data de revisão:** 25/12/2026  
**Alvo imediato:** Windows x64. Linux x64 permanece no escopo PC, mas a primeira validação interativa será Windows. Android não será ampliado enquanto o caminho PC não estiver conectado.

## Objetivo

Abrir o Arkeon no PC, selecionar uma cópia local suportada de Pokémon Platinum, executar o código original do jogo compilado para o host e apresentar na janela os frames realmente produzidos pela sessão. A primeira meta visual é a abertura/tela de título; uma janela vazia ou uma tela sintética não conta como boot.

## Estado confirmado na revisão

| Área | Estado observado | O que falta |
| --- | --- | --- |
| Janela PC | `WindowHost` usa Winit e administra janela, resize, foco e eventos de entrada. | Integrar o ciclo da janela ao runtime persistente de jogo. |
| Apresentação GPU | `WgpuPresenter` recebe uploads RGBA8, mantém staging/textura e apresenta o canvas. | Alimentar o presenter com frames do jogo real e validar em execução Windows. |
| Submissão de frames | `HostRenderHandle` aceita `PresentedFrame`; `PlatinumFrameHostSession` tem um caminho de composição e submissão. | Chamar esse caminho no ciclo real de VBlank/IRQ, não somente em fixtures. |
| Temporização do display | O `IdleFramePump` tem worker `arkeon-display-clock` independente do token Nitro Idle. Ele avança HBlank/VCOUNT e confirma/renderiza em VBlank; o hook Idle espera por sinal e despacha IRQs ao receber o token. Windows usa waitable timer reutilizável; Linux/Android usam `CLOCK_MONOTONIC` + `TIMER_ABSTIME`. | Iniciar o pump no proprietário real da sessão PC, ligar ao loop NitroMain, validar DISPSTAT/VCOUNT em execução e medir jitter/CPU. |
| Motores 2D/3D | Componentes genéricos MIT selecionados do Eidos compilam no crate `arkeon-eidos-native`; bridges consomem estado guest de Platinum. O adaptador NNS aplica BB/BBY por ocorrência, incluindo conversão pela base SRT global e probes fixos. | Validar cenas reais e capturas do overlay 77; fechar NODEMIX/animações, CALLDL, ENVMAP/PRJMAP e iluminação/fog/transparência restantes. |
| Áudio | `NitroFsRuntime::read_rom_file_by_path` lê arquivos do ROM com limite explícito; `read_platinum_sound_archive` localiza o caminho NitroFS original `data/sound/pl_sound_data.sdat` e devolve um buffer próprio. `PlatinumAudioRuntime::new` valida/indexa SDAT/INFO uma vez por sessão; cada início de sequência reutiliza essas tabelas. SDL3 envia PCM e o relógio por VBlank distribui 547/548 frames sem deriva. Os símbolos C host `SoundSystem_Init/Tick` agora encaminham para a sessão TLS; `--run-sound-system-init` exercita o SDAT real e `GROUP_GLOBAL`. | Substituir a preparação parcial do grupo pelo heap/archive/player e driver NNS reais; ligar os comandos de reprodução/efeitos ao loop de Platinum. |
| Código de jogo | `NitroMain` e `InitSystem` originais estão disponíveis no build host; `InitSystem` já é chamado pelo caminho de diagnóstico. A auditoria direta em `main_upstream.o` encontrou 13 funções internas alcançáveis; as 62 referências externas têm 37 definições em outros membros Platinum e 25 exports em outros archives/rlibs Arkeon; duas referências restantes são runtime C (`__stack_chk_fail`, `abort`). | Validar ABI/contratos dessas correspondências, seguir callbacks/relocações indiretas e dependências transitivas, manter o runtime persistente e chamar NitroMain de verdade. |
| Comunicação offline | `platinum_offline_ffi.rs` fornece somente os estados do caminho sem CommManager: frame pode avançar, reset de comunicação concluído e Wi-Fi desconectado. Os hooks de tampa não interferem no input por eventos do host. | Isso não implementa DWC/WFC, rede local ou matchmaking; substituir os serviços quando houver uma sessão de comunicação real. |
| Aplicações/overlays | Catálogo e loader Platinum existem; há testes para caminhos isolados. | Registrar e executar os overlays exigidos pelo fluxo de abertura/título, com dependências reais. |
| Save e dados | `SaveDataInitSession` chama o caminho original para backup vazio/válido; `--run-save-init` exercita InitSystem → InitVRAM/Input → `sub_0202419C` → InitRTC → SaveData_Init com backup flash 4 Mbit e offset civil explícito. O `GameRuntime` agora impede executar RTC antes da rotina original de estado de cena. | Validar o comando com cartucho/save local em Windows; conectar a inicialização ao caminho de `NitroMain`; integrar os writes do jogo e persistência de save sem stubs. |

O executável `arkeon-window-host` ainda é um diagnóstico de plataforma: abre uma janela e pode limpar a superfície para preto, mas não inicia Platinum. O binário CLI principal continua oferecendo validação e diagnósticos de cartucho. Essa distinção deve permanecer explícita até o primeiro frame real.
**Ordem do entrypoint original:** `NitroMain()` em `src/main.c` chama por conta própria `InitSystem`, `InitVRAM`, `InitKeypadAndTouchpad`, `sub_0202419C` e `InitRTC` antes de `InitApplication`, SaveData, áudio e loop de frames. Portanto, o diagnóstico `--run-init-system` não deve ser executado antes de chamar `NitroMain` na mesma sessão: isso repetiria a inicialização global. O runtime interativo deve iniciar uma sessão limpa, instalar todas as bindings e chamar `NitroMain` exatamente uma vez. Fonte fixada: [pret/pokeplatinum/src/main.c](https://github.com/pret/pokeplatinum/blob/79f40c44924565dc1e88a498db9728f633dabe01/src/main.c).
## Incremento de 20/12/2026 — scheduler Nitro e ABI de threads

O `OS_Init` original já alcança `initialize_platinum_os_thread_host` e cria as identidades launcher/idle na mesma `GuestMemorySession`. Nas chamadas C síncronas posteriores, `GameRuntime::with_platinum_system_bindings` vincula temporariamente por TLS a identidade que detém o run-token do scheduler. Isso cobre o escopo das operações de cena, RTC e chamadas posteriores de sistema; não transforma a closure em um executor seguro para o loop permanente de `NitroMain`.

A ABI host de thread agora contempla `OS_InitThread`, `OS_IsThreadAvailable`, `OS_Sleep`, `OS_YieldThread`, `OS_RescheduleThread`, `OS_DisableScheduler` e `OS_EnableScheduler`. As operações de yield/reagendamento e as alterações de profundidade exigem a identidade vinculada e o token corrente. A fixture C cobre o contador aninhado de disable/enable e a chamada de reagendamento sem thread de prioridade superior pronta.

O layout `OsThreadWire` é somente a representação guest de endereços de 32 bits: `CPContext=0x1C`, `OSContext=0x64`, `OSThread=0xC0` e `OSThreadInfo=0x10`, todos com alinhamento de palavra de 4 bytes. Separadamente, os shims C host-native medem `OSContext=104`, `OSThread=272` e `OSThreadInfo=32` no ABI de 64 bits, com ponteiros nativos. `OS_InitThread` inicializa os registros C estáticos launcher/idle e `OSi_ThreadInfo`; o reset de máquina limpa esses três objetos. O wire guest **não** pode ser passado como `OSThread*` ao código C host. O bridge C host-native agora sincroniza `OSi_ThreadInfo.current` e `OSThread.state` nos handoffs cooperativos entre os registros estáticos `launcher`/`idle`; ele consulta o estado do scheduler e nunca transforma um ID em ponteiro C. Essa publicação não cobre threads de usuário. Ainda faltam a tabela lateral/lifetime dos `OSThread*` de usuário, a integração dessa tabela com a execução C e a publicação de um `OSThreadInfoWire` no endereço guest `OSSystemWork.threadinfo_mainp`.

Continuam bloqueados `OS_CreateThread`, `OS_WakeupThreadDirect`, `OS_ExitThread`, a registry/lifetime C de threads de usuário, filas/join/destrutores e `OS_SetThreadPriority` por ponteiro. O único callsite de criação identificado na revisão Platinum está no worker de rede GDS; o caminho PC offline não deve ativá-lo. Mesmo com esse incremento, o primeiro boot visual permanece pendente: `NitroMain` ainda não foi chamado pelo runtime interativo, o worker de frame não lê a sessão guest em fatias protegidas pelo token e o compositor/janela ainda não estão conectados ao loop do jogo.

## Incremento verificado em 15/12/2026 — diagnóstico de SaveData

O CLI ganhou o modo:

```text
arkeon <arquivo.nds> --run-save-init <arquivo.sav> <offset-UTC-minutos>
```

Esse diagnóstico prepara a sessão ARM9, anexa NitroFS e um dispositivo flash de 4 Mbit e reproduz a ordem anterior ao save: `InitSystem` (que inclui `OS_InitTick`), `InitVRAM`, `InitKeypadAndTouchpad`, `sub_0202419C`, `InitRTC` e então `SaveData_Init`. A rotina `sub_0202419C` é executada pelo `GameRuntime` sob as bindings persistentes e sua flag de troca de buffers precisa estar limpa antes de permitir `InitRTC`. O `GameRuntime` rejeita a inicialização de RTC fora dessa ordem. O wrapper de SaveData aceita somente os resultados originais EMPTY/OK. O offset UTC é obrigatório; por exemplo, `-180` representa UTC-03:00. O runtime propaga o relógio configurado para o dispositivo PXI da sessão guest antes de `PXI_InitFifo`, e atualizações de fuso também são aplicadas após o attach.

Se o caminho `.sav` não existir, `BackupFlashFileSession` cria em memória um chip apagado (`0xFF`) de 512 KiB. O diagnóstico **não chama** `BackupFlashFileSession::persist`; portanto, não cria nem modifica o arquivo de save apenas por inicializar o estado. Um arquivo existente precisa ter exatamente a capacidade física escolhida. O teardown move o runtime para `Stopped`, libera SaveData enquanto os heaps ainda existem e depois restaura os serviços globais.

Esse comando é um teste de integração do prefixo de inicialização e de SaveData, não um primeiro boot do jogo. Ele não executa `InitApplication`, `NitroMain`, áudio, o overlay `game_opening` ou o loop de frames, e não comprova a apresentação da tela de título.

Na auditoria de primeiro nível de `NitroMain` executada na CI Linux no commit `b1a87082` (run #49678236889), foram observadas 62 referências externas alcançáveis: 37 resolvidas por outros membros de `arkeon-pokeplatinum`, 25 pelos demais arquivos estáticos/rlibs do workspace e somente 2 sem definição no workspace: `__stack_chk_fail` e `abort`, ambas do runtime C. Os símbolos `SoundSystem_Init` e `SoundSystem_Tick` já possuem definições no shim C host e não aparecem entre as referências pendentes dessa closure direta. A auditoria é de relocations de primeiro nível; não segue ponteiros de função, callbacks nem dependências transitivas, e não liga nem executa `NitroMain`. As referências diretas a `SaveData_Init` e `SaveData_SaveStateCancel` também não aparecem como pendências. O `SaveData_Init` do host devolve o objeto original já inicializado e pertencente ao `GameRuntime`, por meio do binding TLS da thread; ele não aloca um segundo SaveData. O teste `nitromain_savedata_init_returns_the_runtime_bound_original_object` valida esse hand-off. A rotina original `SaveData_SaveStateCancel` e seu helper também são compilados no arquivo nativo; a exportação CARD de cancelamento é no-op apenas porque o backend atual conclui leituras/gravações inline, antes de retornar.

A inicialização de comunicação `sub_02038FFC` agora seleciona explicitamente o modo offline: ela não chama DWC/WFC e não cria uma sessão de rede; `CommSys_Update` permite processar frames e `CommManager_IsConnectedToWifi` continua falso. Os caminhos `sub_02039A64` (tela DS de recuperação de configurações DWC) e `sub_0209A74C` (tela DS para ausência de backup) possuem guardas host fail-closed em `offline_startup_fatal_paths.c`: se forem alcançados, o processo termina em vez de fingir que a recuperação ocorreu. A mesma guarda cobre `NetworkError_DisplayNetworkError`, a UI de erro da rede DS, que não está disponível no host offline. No fluxo PC suportado, o adapter DWC evita o primeiro caminho e o runtime anexa um flash virtual antes da inicialização de SaveData, evitando o segundo. Essas guardas não substituem as interfaces de recuperação DS nem representam o primeiro boot completo.

O bloqueio de áudio foi conferido contra `src/sound_system.c` da revisão upstream fixada. A implementação original de `SoundSystem_Init` chama `NNS_SndInit`, prepara microfone e heap, carrega `data/sound/pl_sound_data.sdat` via `NNS_SndArcInit`, configura players/handles, carrega o grupo persistente e aplica o modo de áudio das opções. `SoundSystem_Tick` atualiza fade/fanfare, Chatot Cry e cries atrasados, além de chamar `NNS_SndMain` a cada frame. O shim C do Arkeon agora define esses dois símbolos para a build host e encaminha as chamadas a uma sessão `PlatinumAudioRuntime` vinculada por TLS. Essa implementação parcial lê/indexa o SDAT, retém descritores de `GROUP_GLOBAL` e avança o tick do serviço host; ignora os ponteiros opcionais ChatotCry/Options. Ela ainda não cria heap NNS, não inicializa `NNSSndArc`/players/handles, não captura microfone, não executa fades/fanfare/cries e não chama `NNS_SndMain`. O comando local `--run-sound-system-init` exercita esses símbolos C com o SDAT real e reporta o limite sem alegar reprodução de BGM/SFX.

`PlatinumAudioFrameClock` agora converte cada VBlank em um bloco exato de 547 ou 548 frames estéreo, acumulando o resto racional de `32768 × 560190 / 33513982`. Em 60 VBlanks, o total é 32.863 frames PCM; o teste de uma hora verifica que o arredondamento por quadro não acumula deriva. `Sdl3Host::render_platinum_audio_for_vblank` usa esse acumulador para entregar o bloco do mixer Platinum ao dispositivo SDL3. O `NitroFsRuntime` também ganhou leitura limitada por caminho FAT e `read_platinum_sound_archive` usa essa API para copiar o SDAT original (`data/sound/pl_sound_data.sdat`) sem criar um `FSFile` temporário. O buffer retornado pertence ao chamador e precisa sobreviver à sessão `PlatinumAudioRuntime`. O novo diagnóstico `--run-sound-system-init` abre esse arquivo, verifica `GROUP_GLOBAL` e chama os símbolos C host, mas não substitui o driver NNS nem a execução do loop principal.

A auditoria não percorre chamadas indiretas nem dependências transitivas. Separadamente, o partial-link de `game_opening` registra 407 símbolos indefinidos depois de resolver os arquivos C locais e nenhum arquivo C de `arkeon-ds-sdk-compat`; essa contagem parcial não representa os símbolos finais do workspace. A closure direta de `NitroMain` também não significa que todos os serviços necessários ao fluxo transitivo estão prontos. Linux, Windows e SDL3/OpenGL têm verificações de compilação/teste separadas; nenhuma delas significa que `NitroMain` foi executado.

## Sequência de implementação

### P0 — Base verificável

- Corrigir a fixture temporal de DISPSTAT/VCOUNT e restaurar a CI Linux/Windows.
- Executar formatação, workspace tests, Clippy, auditoria de símbolos e o build do host PC.
- Não avançar sobre falhas conhecidas da base.

### P1 — Fechar o bootstrap do jogo

- Reexecutar a auditoria atual de símbolos alcançáveis a partir de `NitroMain`; classificar provedores existentes, serviços faltantes e referências opcionais.
- Resolver somente dependências necessárias ao caminho inicial, com implementações reais e contratos testados.
- Manter explícita a execução offline do PC: os exports de estado sem CommManager não podem ser tratados como conectividade; DWC/WFC e serviços de rede permanecem fora do escopo até terem implementação real.
- Preservar a fixture de `SaveData_Init` original com backup apagado e os testes das 38 páginas, `WiFiList` offline e `PCBoxes`; esse caminho já não é o bloqueio ativo. Não registrar o overlay 77 até fechar animação NNS/Easy3D, serviços gráficos transitivos, ABI dos providers e reset/unload/reload das cinco unidades.
- Preservar o runtime, a sessão guest e o NitroFS durante toda a execução; nenhum ponteiro C pode sobreviver ao teardown de seu backing.

### P2 — Loop original e temporização host

- Executar `NitroMain` na thread/sessão de jogo sob os contratos originais de Platinum.
- Criar `IdleFramePump` junto ao proprietário da sessão persistente `GameRuntime`/guest/NitroFS. O worker independente avança DISPSTAT/VCOUNT e confirma o frame; pontos seguros do guest ou o retorno do hook Idle tomam os pedidos IF e executam handlers na ordem correta.
- Não usar `FrameDriver` como substituto do loop infinito original de NitroMain. Ele permanece útil para testes e fluxos headless delimitados.

### P3 — Primeiro frame real na janela Windows

- Fazer o produtor de frame chamar o compositor 2D/3D com snapshots da memória/registradores da sessão real.
- Submeter o canvas produzido ao `HostRenderHandle` e apresentar no `WgpuPresenter`.
- Confirmar que os dois painéis exibem pixels provenientes dos recursos e do estado escritos pelo jogo, com ordem correta de commit/VBlank/render.
- Registrar captura, logs de boot e erros de serviços sem adicionar ROM ou dados extraídos ao Git/CI.

### P4 — Experiência PC mínima

- Mapear teclado e controle para as APIs de input Platinum e encaminhar toque/rato como stylus quando aplicável.
- Conectar áudio ao dispositivo host e sincronizar com o clock/frames do jogo.
- Tratar fechamento, suspensão, perda de superfície, reset e liberação de sessões/threads sem ponteiros pendurados.
- Executar smoke test interativo em Windows x64; repetir em Linux x64 depois da validação inicial.

## Critérios de aceitação do primeiro boot visual

- [ ] Um arquivo local Platinum válido é selecionado e validado pelo fluxo do aplicativo.
- [ ] O código original `NitroMain` é chamado e permanece no loop do jogo.
- [ ] Serviços OS/FS/save/overlay necessários ao fluxo de abertura funcionam sem stubs de sucesso.
- [ ] VBlank/IRQ acorda o jogo no ponto esperado; não existe loop paralelo avançando gameplay.
- [ ] Pelo menos um frame real da abertura/título é produzido pelos motores 2D/3D e apresentado na janela Windows.
- [ ] O fechamento do aplicativo encerra threads, libera bindings e restaura o estado host.
- [ ] O comportamento é repetível em Windows x64; Linux x64 é a próxima validação PC.

## Limites

Compilar `NitroMain` não significa executá-lo. Executar `InitSystem` em um diagnóstico não significa alcançar o título. Compor frames sintéticos não significa que o jogo esteja gerando frames. Nenhuma etapa poderá ser marcada como concluída com base somente na existência de arquivos, APIs, stubs ou janelas de diagnóstico.

A fonte de jogo permanece em `external/pokeplatinum`, obtida pela revisão e pelos termos documentados em `docs/UPSTREAM_ATTRIBUTION.md`. ROM, firmware, saves e dados extraídos permanecem no ambiente local do usuário.


## Incremento de 16/12/2026 — escopo e resultado da auditoria de NitroMain

O código original de `main.c` é compilado para o arquivo estático de Platinum e exporta o símbolo host `NitroMain`. Um executável que referencie diretamente essa função força a extração do objeto e o linker passa a exigir a closure real de serviços e aplicações; essa closure de execução ainda não está comprovada. Por isso, o probe de link executável foi removido da CI, em vez de ser mantido como um teste que falharia ou contornado com stubs.

Na auditoria Linux, `main_upstream.o` teve 63 referências indefinidas diretas. 37 são resolvidas por outros membros do archive Platinum; 26 são externas à biblioteca. A busca nos 15 archives/rlibs do workspace encontrou 25 símbolos correspondentes. A lista geral de referências diretas sem definição no workspace inclui `_GLOBAL_OFFSET_TABLE_`, `__stack_chk_fail` e `abort`; os dois últimos são símbolos do runtime C host, não funções de jogo.

O grafo de relocações diretas alcançável a partir de `NitroMain` contém 13 funções internas e 62 referências externas: 37 providas por outros membros do archive Platinum, 25 com exports em outros archives/rlibs do workspace, e duas sem provider workspace (`__stack_chk_fail` e `abort`). As correspondências de nome precisam ainda de validação de ABI e pré-condições; o grafo não segue callbacks/tabelas indiretas nem dependências transitivas dos objetos chamados. O audit separado do overlay `game_opening` reporta 407 símbolos indefinidos em seu conjunto C auditado; isso não representa a closure exata percorrida por `NitroMain`. Detalhes em `docs/NITROMAIN_LINK_PROBE.md`.

**Critério de leitura:** esses números classificam o primeiro objeto e mostram que vários providers do workspace já existem. Não equivalem a um executável host ligado, nem significam que NitroMain foi executado. A closure só estará concluída quando o executável for ligado sem stubs falsos, os callbacks/serviços transitivos forem validados e o runtime puder executar o loop original.


## Incremento de 16/12/2026 — relógio de display independente do token Idle

`IdleFramePump` foi dividido em dois contextos host: `arkeon-display-clock` percorre HBlank/início de scanline, atualiza DISPSTAT/VCOUNT, publica commit/render no início de VBlank e latcheia pedidos IF; o hook Nitro Idle espera por `IdleWakeSignal` e chama o dispatcher somente depois que recebe o token. O worker temporal não executa handlers C nem avança gameplay. Pontos seguros (`OS_Enable/RestoreInterrupts`, IE e IME) também tomam pedidos pendentes quando o guest está executando e permite IRQ.

O comando `--run-init-system` agora inicia o pump sobre o scheduler e a fila IRQ da própria sessão ARM9 que acabou de executar InitSystem/InitRTC; aguarda dois frames e lê DISPSTAT/VCOUNT antes de encerrar os workers. Esse probe usa callbacks de frame vazios e não é o proprietário de uma sessão interativa nem abre a janela do jogo. O próximo passo é manter o pump junto do host de janela e conectar essa sessão persistente ao loop original. O diagnóstico não executa `NitroMain`, não alcança `InitApplication`/overlays e não conta como primeiro boot.


## Incremento de 16/12/2026 — bridge do compositor ao guest persistente

O engine expõe `GameRuntime::with_platinum_guest_memory_mut`: o consumidor host recebe acesso mutável exclusivo à `GuestMemorySession` retida pelo runtime durante uma closure curta. No `arkeon-platform-host`, `PlatinumIdleFrameCallbacks` usa essa fronteira para drenar GX, chamar `PlatinumFrameHostSession::render_configured` ou `render_configured_and_submit` e, opcionalmente, publicar RGBA pelo `HostRenderHandle`. A cena e o orçamento GX vêm de um `PlatinumFrameHostRequest` fornecido pelo frontend; o adaptador não supõe que `InitApplication` tenha escolhido Field/Battle e não inventa gameplay.

**Estado:** a ponte de render está compilada em princípio/testada pela CI; ainda falta instanciá-la no `window_host` com o mesmo runtime, configurar entrada e conectar a evolução da cena ao loop Nitro original. Ela não executa `NitroMain` nem comprova pixels de Platinum no frontend.


## Incremento de 17/12/2026 — câmera original de Platinum

O build host passa a compilar `src/camera.c` da revisão fixada de `pret/pokeplatinum`. Isso acrescenta os providers originais `Camera_*` ao arquivo nativo, usados pelo overlay de abertura/título. Uma fixture C chamada pelo teste Rust exercita a ABI e o comportamento de cópia da estrutura, vetores de posição/alvo, FOV, distância, ângulo e associação/liberação de alvo.

Este incremento não conclui o pipeline 3D: os cálculos de view/projection da câmera ainda dependem dos providers NNS G3D e de primitivas matemáticas/vetoriais que precisam ser fechados e testados em conjunto. `game_opening` continua sem registro no loader nativo; nenhum stub foi adicionado e `NitroMain` ainda não é executado pelo frontend.


O teste de câmera também verifica o reset de power-on: `sActiveCamera` retorna a NULL e `gBufferMode` volta ao initializer `GX_BUFFERMODE_W`. Essas globais foram adicionadas à classificação obrigatória de `machine_reset`; o reset do processo não pode reaproveitar a câmera de uma sessão anterior.
\n\n## Incremento de 17/12/2026 — matriz de modelo e SendDL NNS G3D\n\nO adaptador NNS passou a armazenar rotação, escala e translação base do modelo, inicializadas em identidade e expostas pelo snapshot C/Rust. `NNS_G3dGlbFlushP`, `FlushVP` e `FlushWVP` agora têm caminhos distintos: P separado com view+SRT na pilha de posição/vetor; V×P na projeção com SRT no estado de posição/vetor; e W×V×P na projeção com identidade na outra pilha. A composição SRT segue a convenção row-vector do Nitro/Eidos: S×R×T; como a pilha GX pré-multiplica cada comando, o flush envia translação, rotação e escala nessa ordem.\n\n`NNS_G3dGeSendDL` agora tem uma primeira implementação por CPU: decodifica palavras de comando GX compactadas, valida a aridade/opcodes e valida o fluxo completo antes de emitir comandos no sink da FIFO. Busy/Wait/ImmOK refletem a execução síncrona e a presença do sink; não foi simulado DMA. O probe sintético valida round-trip SRT, sequência e parâmetros dos flushes, oito comandos de uma display list e rejeição de lista truncada. O sink anterior é restaurado ao sair do teste. Detalhes técnicos em [NNS G3D: matrizes de modelo e SendDL](NNS_G3D_MODEL_MATRIX_SENDDL.md).\n\n**Estado:** implementação e fixtures registradas na `main`; build/testes da revisão atual ainda precisam terminar e passar. O ponteiro de `SendDL` exige memória host válida: buffers referenciados por endereço guest ainda precisam passar pelo resolvedor da `GuestMemorySession`. Também falta validar a composição contra display lists/NSBMD reais. Portanto, `game_opening` continua sem registro/execução e nenhum primeiro boot visual foi reivindicado.\n

## Atualização de 18/12/2026 — bloqueio atual de game_opening

\`SaveData_Init\` original já é executado em fixture de backup apagado e testa as 38 páginas da SaveTable, incluindo o caminho offline \`WiFiList\` e o binding de \`PCBoxes\`. Portanto, SaveData não deve continuar aparecendo como bloqueio pendente genérico.

O overlay de abertura/título ainda não está registrado nem executado. A auditoria atual do workspace identifica 380 símbolos indefinidos depois de resolver as unidades C locais. Desses, 259 têm um provider nominal em outro arquivo do workspace, mas ainda exigem validação de ABI e contexto; 121 não têm provider nominal encontrado. A lacuna NNS/Easy3D já avançou: o BCA/NSBCA é consumido pelo ciclo de vida \`NNSG3dAnmObj\` e aplicado à pose dos nodes; o BTA/SRT0 agora cria um sidecar próprio, resolve trilhas pelo nome do material e aplica matrizes SRT à pilha GX. O caminho suporta MAYA (0) e MAX (2), conserva o SRT-base do NSBMD quando o canal BTA é identidade e também aplica o SRT estático quando não existe trilha BTA. Ainda falta validar essas transformações com recursos reais de abertura, fechar convenções SI3D/XSI, ampliar paridade do SBC e validar toda a composição 2D/3D.

A ordem de integração é: (1) validar animações NNS/BCA/BTA com os recursos reais e fechar os serviços gráficos restantes usados pelo título; (2) completar a closure de símbolos e ABI dos providers transitivos; (3) provar reset e unload/reload de todas as unidades do overlay 77 antes de registrá-lo; (4) integrar \`ApplicationManager\` e a fila de aplicações ao \`GameRuntime\`; (5) conectar o loop original \`NitroMain\` ao runtime persistente e apresentar o primeiro frame real.

## Incremento de 20/12/2026 — contrato wire de OSThread e handoff do scheduler

A camada de scheduler host recebeu a operação de alteração de prioridade por identidade Nitro. A chamada valida que o solicitante possui o run-token, atualiza a fila do scheduler, notifica os workers e aguarda o token retornar quando a mudança provocar preempção. A thread idle permanece protegida. O teste cobre a alteração de prioridade de uma thread em espera e a recusa de alterar a prioridade idle.

A ABI host exporta agora `OS_YieldThread`: a thread Nitro vinculada cede o run-token e só continua quando voltar a ser selecionada. O teste de integração executa launcher e worker na mesma prioridade e valida a ida e a volta do token. `OS_InitThread` ainda inicializa somente launcher/idle e o scheduler; `OS_Sleep` continua limitado ao caminho de temporização existente.

Uma auditoria do layout wire encontrou alinhamento incorreto no `CPContext`: usar campos `u64` alinhados a 8 bytes no host x64 deslocava `OSThread.state` quatro bytes. O wire agora representa os registradores de 64 bits em pares de palavras `u32`, preservando o bloco Nitro de `0x1C` bytes. Asserções de compilação verificam `OSContext=0x64`, `OSThread.state=0x64`, `link=0x7C`, `joinQueue=0x9C`, `systemErrno=0xBC`, `sizeof(OSThread)=0xC0` e `sizeof(OSThreadInfo)=0x10`. Isso valida o wire de 32 bits; ainda não cria uma estrutura C host-native nem implementa as operações completas de thread.

**Limite atual, sem alegar boot:** `OS_CreateThread`, `OS_ExitThread`, `OS_WakeupThreadDirect`, filas C `OSThreadQueue`, join, destrutores e o registro host de cada `OSThread*` ainda não estão integrados à ABI C. O worker `spawn_user_task` do scheduler usa stack do sistema operacional e não instala automaticamente todas as bindings da sessão Platinum. Não é seguro chamar uma função de jogo arbitrária nesse worker apenas passando um function pointer.

**Bloqueio arquitetural para NitroMain:** o binding atual de `GameRuntime::with_platinum_system_bindings` mantém a sessão guest emprestada exclusivamente durante a closure C. Já o compositor `PlatinumFrameRenderQueue` precisa ler a mesma sessão na thread dona do event loop Winit. Como `NitroMain` não retorna, chamá-lo dentro desse empréstimo impediria o compositor/event loop de acessar a memória e processar eventos. O próximo passo precisa transformar o acesso à sessão em fatias curtas protegidas pelo run-token, com bindings TLS por thread e sem manter um `&mut GuestMemorySession` vivo durante a suspensão Nitro. Só então o loop original poderá rodar em uma thread de jogo enquanto a thread Winit continua apresentando frames e processando entrada.

As alterações deste incremento estão em `main`; a CI precisa concluir testes Linux/Windows, Clippy e a verificação Android de compilação antes que o incremento seja considerado validado. O primeiro boot visual segue pendente.

\n## Incremento de 21/12/2026 — animação de materiais NNS BTA/SRT\n
A ABI C de \`NNSG3dAnmObj\` agora cria e mantém o handle BTA/SRT por sidecar, com liberação no mesmo ciclo de vida de recurso, modelo e render object. Durante \`NNS_G3dDraw\`, o adapter procura a faixa do material pelo nome Nitro, aplica frame e ratio do objeto e envia a matriz de textura pela pilha GX. O parser e avaliador BTA existente em Rust continuam sendo a fonte dos dados; o novo código C só faz a ponte NNS/GX e a composição FX32.

A matriz é construída em FX32 inteiro, sem passar por ponto flutuante. MAYA (0) e MAX (2) são suportados; SI3D (1) e XSI (3) continuam rejeitados até que suas convenções sejam verificadas. Quando uma amostra BTA deixa escala, rotação ou translação em identidade, o adapter recupera aquele componente do \`effectData\` NSBMD original, respeitando \`NNSG3dResMatData.flag\` e validando \`size\` antes de ler. Materiais com dimensões de textura nulas não recebem matriz; materiais texturizados sem trilha BTA usam o SRT estático do próprio NSBMD.

Os probes sintéticos agora cobrem (a) BTA com um material chamado \`Layer\` conectado a um \`NNSG3dRenderObj\`, (b) coeficientes de matriz MAYA/MAX e rejeição dos outros modos e (c) mesclagem de SRT-base, incluindo recusa de um registro truncado. Isso valida a ponte e os limites de memória sintéticos; não substitui a comparação com BTA/NSBMD reais do título. A validação da CI deve ser lida pelo SHA exato e não deve ser confundida com um primeiro boot.

**Limite mantido:** \`NitroMain\` ainda não é chamado pelo frontend interativo; o overlay 77 não está registrado/executado, a sessão guest ainda não pode ser emprestada em fatias curtas para um loop permanente e o compositor da janela/entrada Android ainda não apresenta gameplay real.


## Incremento de 21/12/2026 — carregador de gráficos de Platinum no host

O `graphics.c` original agora é compilado como `graphics_upstream.c` por uma cópia gerada durante o build. A adaptação corrige a aritmética de ponteiros de paleta para 64 bits e valida offsets, comprimentos, enums de destino e tabelas de mapeamento antes de transferir recursos. Os dois destinos OBJ 2D existentes são aceitos; modos de VRAM não implementados são recusados. O carregador ainda não está sendo chamado por uma cena ou pelo `game_opening`.

A auditoria do overlay `game_opening` permanece como barreira: 380 símbolos ficam indefinidos no partial-link após as unidades C locais; 259 têm algum provider nominal no workspace e 121 ainda não têm provider nominal. A existência de um símbolo com nome correspondente não prova compatibilidade de ABI. Também faltam os serviços NNS de palette compress, cell bank e animation bank e o pipeline de VRAM estendida.

**Validação da revisão:** no Linux, a compilação do binário host, os testes da workspace, a auditoria de símbolos, a verificação ABI C/Rust, Clippy e o ícone passaram; SDL3/OpenGL também compilou. O Windows concluiu a compilação host e ainda está na suíte de testes. Android ainda depende do fechamento do job de testes Windows. Isso não é primeiro boot: NitroMain não é invocado, overlay 77 não está registrado/executado e a janela ainda não apresenta gameplay.

## Incremento de 25/12/2026 — sincronização do OSThread C ativo

A revisão atual de `Project-Holon/eidos` main (`bd4887b0137724657cea9d70f1346581af1db15d`) foi consultada em `sdk/os_thread.c` e `docs/runtime.md`. O Eidos publica `OSi_ThreadInfo.current` com o registro de destino antes da troca do run-token; o contrato de frame também depende de a thread idle atender o halt e deixar o dispatcher de IRQ acordar os waiters de `OS_WaitIrq`.

O scheduler host do Arkeon já mantinha o token correto entre launcher e idle, mas seus registros C host-native não acompanhavam as retomadas. A ponte agora permite publicar, por ID validado, somente os objetos C estáticos launcher (0) e idle (1). O publisher recusa IDs fora desse conjunto e nunca converte um ID em ponteiro. `OSi_ThreadInfo.current` é atualizado quando a thread idle entra no halt hook e quando launcher/idle retomam após `OS_YieldThread`, `OS_RescheduleThread`, `OS_EnableScheduler`, `OS_Sleep` ou esperas de IRQ/VBlank. O probe ABI ganhou dois campos para identificar qual dos registros está publicado.

Foi acrescentado um teste de integração host que transfere o run-token launcher → idle → launcher e verifica o ponteiro C em cada lado da troca. A cobertura continua limitada às duas threads de sistema: `OS_CreateThread`, registros C de usuário, wakeup C, filas/join/destrutores e o lifecycle completo de threads ainda não estão fechados. O teste foi adicionado, mas não deve ser tratado como aprovado até a CI executar a nova revisão.

O incremento não executa `NitroMain`, não registra o overlay 77 e não apresenta frames reais; ele elimina uma divergência específica entre o scheduler host e o estado C que o próximo estágio de boot precisa observar.


## Incremento de 25/12/2026 — estado C dos registros launcher/idle

A publicação do ponteiro corrente agora também sincroniza o estado do `OSThread` C que deixou de executar. O adaptador consulta o estado do scheduler da sessão: `Sleeping` é refletido como `OS_THREAD_STATE_WAITING`; estados prontos/retomáveis permanecem `OS_THREAD_STATE_READY`. O publisher C aceita apenas os IDs de sistema 0 e 1, verifica o registro anterior e nunca transforma IDs em ponteiros. O probe ABI ganhou campos que atestam o estado WAITING do launcher e READY do idle durante `OS_Sleep`.

O teste de integração agora verifica três fatos: o ponteiro corrente muda para idle, o launcher aparece WAITING enquanto dorme e, após o prazo, o ponteiro volta para launcher sem deixar o estado WAITING preso. Isso ainda não implementa `OS_CreateThread` nem estado C para threads de usuário; também não libera `NitroMain` para execução interativa.

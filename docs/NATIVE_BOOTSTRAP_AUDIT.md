# Auditoria do bootstrap nativo de Pokémon Platinum

> **Estado:** auditoria técnica da etapa 1. Este documento não declara o boot implementado nem o jogo executável.

## Revisões examinadas

- Arkeon: branch \`main\`, HEAD \`ba5e81301d25a0cd5286178b1033adf080de7b1aa818a6d8e5ee0a985754f894\` (05/12/2026).
- Eidos: branch \`main\`, HEAD \`31a542acc007757dd01994fec61a02289ed066fe\`, consultado em 05/12/2026.
- Código de Pokémon Platinum: \`pret/pokeplatinum\`, revisão fixada pelo Arkeon \`79f40c44924565dc1e88a498db9728f633dabe01\`.

O Eidos foi consultado como referência de comportamento e arquitetura de alto nível. Nenhum código, asset, ferramenta, fixture ou estrutura interna do Eidos foi usado como implementação. O código do jogo continua vindo exclusivamente da fonte Platinum autorizada e fixada, com os créditos de pret preservados.

## 1. O que o Eidos realmente faz no boot

A documentação atual do Eidos descreve a execução do \`NitroMain\` real do jogo, compilado para o host, e não uma tela de demonstração que imita o início do jogo. A solução separa três responsabilidades:

1. Código do jogo compilado para o host.
2. Espaço de endereçamento DS representado por memória hospedeira.
3. Serviços de host para o que depende de CPU, interrupções, ARM7, DMA e cartucho.

O ponto mais importante para o Arkeon é o comportamento do loop: durante o jogo, \`NitroMain\` aguarda \`OS_WaitIrq\`. Quando as threads do jogo estão bloqueadas aguardando o próximo evento, o mecanismo de espera do host avança o frame, produz o VBlank, entrega a interrupção ao dispatcher e acorda a thread que estava esperando. O jogo continua executando seu próprio loop.

O Eidos também mantém um caminho headless reproduzível, com limite de frames e diagnóstico do ponto em que o boot parou. Isso permite testar a execução do código real sem depender inicialmente da janela gráfica.

**Adaptação obrigatória:** o Arkeon seguirá esse princípio, mas usará os contratos, símbolos, overlays, estruturas e dados de Platinum. O \`FrameDriver\` síncrono que já existe no Arkeon é útil para testes e apresentação, mas não substitui o loop de \`NitroMain\` nem o bloqueio/retomada de \`OS_WaitIrq\`.

Referências consultadas:

- [Eidos — boot do código original](https://github.com/Project-Holon/eidos/blob/31a542acc007757dd01994fec61a02289ed066fe/docs/boot.md)
- [Eidos — runtime, frame loop e VBlank](https://github.com/Project-Holon/eidos/blob/31a542acc007757dd01994fec61a02289ed066fe/docs/runtime.md)
- [Eidos — README e marcos de funcionalidade](https://github.com/Project-Holon/eidos/tree/31a542acc007757dd01994fec61a02289ed066fe)

## 2. Sequência real de inicialização de Platinum

A sequência abaixo foi conferida no código de Platinum da revisão fixada. A ordem importa: não devemos inicializar o campo diretamente nem chamar serviços de uma etapa posterior antes que suas dependências existam.

### 2.1 Entrada em \`NitroMain\`

Arquivo upstream: [src/main.c](https://github.com/pret/pokeplatinum/blob/79f40c44924565dc1e88a498db9728f633dabe01/src/main.c).

A ordem observada é:

1. \`InitSystem()\`.
2. \`InitVRAM()\`.
3. \`InitKeypadAndTouchpad()\`.
4. Configuração da versão de cartucho GBA e leitura do estado de backlight.
5. Inicialização de serviços auxiliares e RTC.
6. \`InitApplication()\`, que limpa os ponteiros e IDs da aplicação atual/próxima.
7. Inicialização dos sistemas de fonte e dos três gerenciadores de fontes.
8. \`SaveData_Init()\`, guardando o objeto retornado em \`ApplicationArgs\`.
9. \`SoundSystem_Init()\`, recebendo dados de Chatot e Options do save.
10. \`Timer_Start()\`.
11. Verificações de estado de comunicação e backup do cartucho.
12. Enfileiramento da aplicação inicial conforme o estado do save e o parâmetro de reset.
13. Inicialização de RNG, brilho, tempo de jogo e flags globais.
14. Entrada no loop principal, que não retorna.

O caminho de aplicação inicial depende do estado do save. Quando há backup, o reset limpo encaminha para a abertura; o reset de erro encaminha ao fluxo de carregamento do save. Isso não deve ser substituído por uma tela ou por um estado de runtime inventado.

### 2.2 Dependências de \`InitSystem\`

Arquivo upstream: [src/system.c](https://github.com/pret/pokeplatinum/blob/79f40c44924565dc1e88a498db9728f633dabe01/src/system.c).

A implementação observada executa, nesta ordem:

1. \`OS_Init()\`.
2. \`FX_Init()\`.
3. \`GX_SetPower(GX_POWER_ALL)\` e \`GX_Init()\`.
4. \`OS_InitTick()\`.
5. \`InitHeapSystem()\`.
6. Criação dos quatro gerenciadores de tarefas (main, VBlank, post-VBlank e print), usando memória da Main Arena.
7. Desligamento inicial dos dois engines de display e seleção do modo main/sub.
8. Registro do handler de VBlank, habilitação das máscaras VBlank/FIFO e habilitação de IRQ.
9. Ativação da interrupção VBlank do GX.
10. \`FS_Init(1)\`.
11. Reserva do espaço de FAT/FNT na Main Arena e chamada de \`FS_LoadTable\`.
12. Inicialização do estado global de callbacks, canary e contadores.
13. Configuração do cache de cartão e inicialização da tabela CRC16.

Esse é o primeiro grande bloco executável do bootstrap. O Arkeon não deve declarar \`InitSystem\` funcional até que a sequência real tenha serviços hospedeiros compatíveis e testes de ordem, memória, erros e interrupções.

### 2.3 Loop principal do jogo

O loop de Platinum faz mais do que chamar um callback de atualização. Ele executa verificações de heap, atualiza entrada, trata reset, processa comunicação/aplicações e executa os gerenciadores de tarefas. Em seguida, aguarda VBlank por \`OS_WaitIrq\`, atualiza os contadores e executa callbacks de VBlank, áudio e tarefas post-VBlank.

Consequência: o futuro driver do Arkeon deverá deixar o loop original do jogo controlar a lógica. O host deve fornecer espera, interrupções, temporização e apresentação no momento correto; não deve executar um segundo loop que avance o jogo por fora.

### 2.4 Quando o \`FieldSystem\` aparece

Arquivo upstream: [src/field_system.c](https://github.com/pret/pokeplatinum/blob/79f40c44924565dc1e88a498db9728f633dabe01/src/field_system.c).

O \`FieldSystem\` não é criado diretamente no início de \`NitroMain\`. A aplicação de abertura/título e o fluxo de New Game/Continue determinam quando o template do campo é executado. Os templates \`gFieldSystemNewGameTemplate\` e \`gFieldSystemContinueTemplate\` usam callbacks próprios de inicialização, execução e saída.

Na inicialização do campo, Platinum cria os heaps Field2, Field3 e NetworkIcon; aloca e limpa a estrutura \`FieldSystem\`; cria o gerenciador de processos; associa o \`SaveData\`; restaura a localização do jogador; cria MapMatrix e inicializa dados de mapa, cursor da bolsa, Radar Chain, memória da Pokédex e estado do subscreen de batalha. O encerramento libera esses recursos e destrói os heaps correspondentes.

Portanto, tentar implementar apenas \`InitFieldSystem\` sem o caminho de aplicações, dados de save, heaps, mapas, arquivos e overlays não produz uma entrada válida no jogo.

### 2.5 Semântica de \`SaveData_Init\`

Arquivo upstream: [src/savedata.c](https://github.com/pret/pokeplatinum/blob/79f40c44924565dc1e88a498db9728f633dabe01/src/savedata.c).

\`SaveData_Init\` aloca e limpa o objeto \`SaveData\`, configura os metadados das páginas/blocos, verifica o conteúdo persistido e escolhe o caminho de carga. Para um save válido, reconstrói os dados existentes; para dados corrompidos, preserva o estado de erro e tenta a recuperação prevista pelo jogo; para um arquivo vazio, chama a inicialização do save novo. Também consulta os saves extras de Frontier e Video e atualiza as flags de diagnóstico.

A sessão Rust já existente para arquivos de save cobre partes importantes do formato, reconstrução, validação e persistência de saves existentes. Ela **não equivale ainda** à execução completa de \`SaveData_Init\`: em particular, a inicialização de um jogo novo precisa executar as 38 funções originais de inicialização da SaveTable, e os saves extras precisam ser coordenados de acordo com o fluxo do jogo.

## 3. Estado verificado do Arkeon

A inspeção foi feita na branch \`main\` do commit indicado no início deste documento.

| Área | Estado encontrado | O que ainda falta para o boot |
|---|---|---|
| Entrada do aplicativo | \`app/src/main.rs\` valida cartucho e oferece diagnósticos/inspeção; termina sem iniciar o jogo | Caminho de sessão nativa em vez de somente CLI de diagnóstico |
| Ciclo de vida | \`EngineLifecycle\` e \`GameRuntime\` possuem fases, relógios, fila de IRQ, alarmes e estado econômico mínimo | Orquestrar os serviços reais de inicialização de Platinum |
| OS tick e Timer 3 | Relógios host e respectivas superfícies C/Rust já possuem implementação parcial | Inicialização integrada a \`OS_Init\` e ao loop real |
| IRQ | Tabela lógica de handlers, máscaras e espera de IRQ têm cobertura host | Dispatcher completo, produtor físico de VBlank, entrega no ponto correto e retomada das threads do jogo |
| Heap e arenas | Há arenas host, heaps aninhados, perfil de heaps Platinum e backing para as tabelas de heap | Executar a sequência real de \`InitHeapSystem\`, expor as funções Nitro necessárias e provar o ciclo completo de alocação/liberação |
| NitroFS | Leitores, VFS, sessões, registry, tabelas FAT/FNT e contexto guest Rust já existem | Criar o contexto sobre a memória da sessão real e exportar/ligar a ABI C de \`FS_Init\`, \`FS_GetTableSize\`, \`FS_LoadTable\` e operações de arquivo |
| Renderização | Renderer 2D headless e primitivas afins existem | Estado VRAM/registradores, inicialização GX, OAM/paletas, composição e ligação ao VBlank; GX 3D continua incompleto |
| Entrada | Há modelos e ferramentas auxiliares no workspace | \`InitKeypadAndTouchpad\`, amostragem de botões e touch no ciclo do jogo |
| SaveData | Parser, reconstrução, sessão de arquivo e persistência parcial de saves existentes | Chamada e ABI do caminho original, save novo, inicializadores SaveTable e integração ao bootstrap |
| Áudio | Leitores e engine host de sequências e vozes evoluíram | \`SoundSystem_Init\`, callsites SND/NNS reais, driver e saída de dispositivo |
| Aplicações e overlays | Catálogo e partes do runtime de overlays existem | ApplicationManager, carregamento/descarregamento e execução dos templates reais |
| FieldSystem | Há adaptadores isolados para alguns dados/funções de Platinum | Inicialização, execução e teardown do campo na ordem original |
| Loop do jogo | \`FrameDriver\` oferece execução headless síncrona de callbacks | Loop de \`NitroMain\`, \`OS_WaitIrq\`, scheduler e interrupções dirigindo frames |

### Limite importante do FrameDriver

O próprio código de \`crates/engine/src/frame_driver.rs\` documenta que o driver trabalha sobre um \`GameRuntime\` já inicializado e não substitui o loop de boot de Platinum. Isso está correto e deve permanecer assim. Não devemos conectar a lógica do jogo ao FrameDriver como atalho para simular \`NitroMain\`.

## 4. Decisões técnicas para a próxima implementação

A próxima implementação deverá começar no início da cadeia real e avançar na ordem abaixo:

1. **Contrato hospedeiro de \`OS_Init\`:** inventariar o estado global e os serviços de OS efetivamente usados por Platinum na inicialização; compor relógio, estado de IRQ, arenas e mecanismos de espera sem declarar suporte a threads ou interrupções ainda ausentes.
2. **\`InitHeapSystem\`:** ligar a inicialização original de arenas e heaps aos serviços host existentes, conferindo a ordem e os tamanhos contra os contratos medidos de Platinum.
3. **Gerenciadores de tarefas e interrupções:** integrar a criação dos quatro task managers, handler/mascaras IRQ e VBlank com testes determinísticos de ordem e retomada.
4. **NitroFS no boot:** conectar \`NitroFsGuestContext\` e \`NitroFsArchiveSession\` à memória da sessão e à ABI C real de \`FS_Init\`, \`FS_GetTableSize\` e \`FS_LoadTable\`; depois ligar as chamadas \`FSFile\` exigidas pelo inventário de callsites.
5. **GX, VRAM e entrada:** implementar a parte de registradores/estado necessária aos caminhos de Platinum, mantendo renderer e host separados.
6. **Save, fontes, RTC e áudio:** ligar os serviços ao objeto \`ApplicationArgs\` e à ordem real de \`NitroMain\`; completar o caminho de save novo antes de aceitar New Game.
7. **ApplicationManager, overlays e loop:** executar as aplicações iniciais e chegar à abertura/título com o código do jogo. Só depois avançar para New Game/Continue e \`FieldSystem\`.

A primeira meta de boot verificável é executar o caminho original até a abertura/tela de título, sem ROMs ou dados de jogo no repositório/CI. A integração de New Game/Continue e a entrada no campo será uma meta posterior.

## 5. Critérios para declarar a etapa concluída

- [ ] \`InitSystem\` executa na ordem de Platinum, sem stubs que retornem sucesso falsamente.
- [ ] \`InitVRAM\` e entrada têm estado hospedeiro mensurável e coberto por testes.
- [ ] \`FS_Init\`/tabelas/FSFile funcionam pela ABI C com dados NitroFS locais.
- [ ] SaveData válido, corrompido e vazio seguem resultados próprios de Platinum; save vazio executa os 38 inicializadores originais.
- [ ] O host entrega VBlank/IRQ e acorda \`OS_WaitIrq\` no momento esperado.
- [ ] \`NitroMain\` e o ApplicationManager executam o fluxo inicial sem um loop paralelo de simulação.
- [ ] A abertura/tela de título é atingida e observada numa sessão real de Platinum.
- [ ] O mesmo contrato é compilado para Windows x64, Linux x64 e Android arm64; testes de dispositivo serão registrados separadamente.

**Resultado desta auditoria:** a ordem real e os principais bloqueios estão identificados. Nenhum desses critérios de boot foi marcado como concluído nesta etapa.

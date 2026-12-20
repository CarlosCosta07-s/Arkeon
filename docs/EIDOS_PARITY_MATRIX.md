# Matriz de paridade funcional com Eidos

## Referência atualizada

Auditoria em 07/12/2026.

- Projeto de referência: https://github.com/Project-Holon/eidos
- HEAD consultado: `e997721357ff9ec634cbc370f48262f01c686c40` (07/12/2026, após o release `v0.2.9`).
- Último release publicado: `v0.2.9` (06/12/2026); o changelog de `main` já documenta a linha `0.3.0`, ainda sem release estável publicado na consulta.
- O `main` já contém trabalho posterior ao release, incluindo mudanças registradas no changelog como `0.3.0`. Para comportamento e arquitetura, o Arkeon acompanha o HEAD; para distribuição, registra separadamente o release estável.
- Fontes primárias consultadas: `README.md`, `CHANGELOG.md`, `docs/status.md`, `docs/runtime.md`, `docs/boot.md`, `docs/audio.md`, `docs/graphics-backends.md`, `docs/unified-view.md`, `docs/settings-design.md`, `docs/input.md`, `docs/launcher.md`, `docs/modding.md`, `docs/multiplayer.md`, `docs/consoles.md`, `sdk/input.h`, `sdk/input.c`, `engine/platform/platform.c` e `engine/ui/touchpad.c`.

Esta matriz é uma especificação de compatibilidade e trabalho. Ela não afirma que o Arkeon já oferece as funções listadas.

## Regras de adaptação

1. Eidos é referência de comportamento, cobertura, ergonomia, qualidade e validação; não é fonte para copiar implementação.
2. O jogo-alvo é Pokémon Platinum. Recursos de Black/White só entram quando fizerem sentido para Platinum e forem confirmados pelo código, pelos dados e pelo comportamento do jogo.
3. O port continua nativo. Não adicionar emulador ARM, intérprete de instruções ou execução de ROM dentro de uma CPU virtual.
4. Manter o trabalho exclusivamente em `main`; não criar branches.
5. Uma função só muda para concluída quando tiver implementação conectada, teste de contrato e validação nas plataformas aplicáveis.
6. Recursos que dependem do jogo estar em execução (menus redesenhados, conquistas, multiplayer e remasterização por cena) não podem ser simulados com telas ou dados fictícios.

## Matriz de funções

| Área | Referência Eidos | Estado no Arkeon | Próxima entrega |
|---|---|---|---|
| Boot nativo | NitroMain real, scheduler e serviços DS | Parcial; existem bootstrap, OS/IRQ, heaps e unidades Platinum isoladas, mas não há boot jogável comprovado | Fechar ABI e dependências do caminho inicial; integrar o loop original de Platinum e comprovar título/NEW GAME |
| Frame/VBlank | Ordem step, VBlank/commit, render e tick DS | FramePacer exato, driver headless, idle pump com waiter injetável e waiter Windows de alta resolução implementado; métricas reais ainda ausentes | Medir jitter/consumo no Windows, implementar waiter nativo Linux/Android e integrar o event loop sem duplicar o loop original de Platinum |
| Janela e apresentação | Janela SDL, dual-screen, fullscreen e layouts | `WindowHost` Winit e `WgpuPresenter` implementados: superfície assíncrona, textura RGBA8 persistente, staging buffer, pipeline nearest-neighbor, letterboxing, resize e recuperação Lost/Outdated; presenter ainda não está conectado ao `WindowHost` nem recebe frames reais do renderer | Integrar criação assíncrona por geração de superfície, `request_redraw`, envio dos frames compostos e ciclo de vida Android; completar fullscreen |
| Modo duas telas | Empilhado/lado a lado, escala inteira, troca de telas | Layout do engine e compositor de canvas empilhado/lado a lado com intervalo e troca existem | Conectar preferências, escala, viewport, resize e stylus ao presenter |
| Modo uma tela | Interface unificada com navegação por cena | Há matemática de layout e modo Remaster, mas não há inventário de cenas Platinum nem UI executável | Criar modo de uma tela com tela primária configurável e fallback dual; mapear cenas Platinum antes de redesenhar |
| Remaster/widescreen | Canvas unificado, camadas, receitas por cena e batalhas remasterizadas | Modelo de layout existe; receitas Platinum não existem | Inventariar telas/cenas Platinum, preservar informação e interação e validar cada receita contra a composição DS |
| Temas de interface | Kosmos, Plasma e Harmonia | Há enum de tema próprio, sem renderizador de UI integrado | Definir identidade visual original do Arkeon e aplicar tema a menus de host e telas redesenhadas |
| Escala e acessibilidade | Escala consistente, teclado virtual, navegação por controle/toque | Preferências e teclado virtual existem; UI host ausente | Conectar escala/DPI, foco, leitor de navegação e teclado virtual à UI |
| Entrada | Teclado, gamepad, mouse, toque, prioridade e hot-plug | Roteador, mapper, event pump e adaptador Winit para teclado físico, cursor, mouse esquerdo, toque primário e perda de foco; gamepad nativo, overlay Android e gestos multitoque ainda não conectados | Integrar controles físicos/gamepad por plataforma, ligar o mapper de controles virtuais a todos os IDs de toque e validar em Android real |
| Controles virtuais | D-pad, botões, multitouch e taps curtos | Mapeador multitoque existe; overlay visual e eventos Android reais faltam | Desenhar overlay configurável, zonas seguras e enviar eventos de toque do sistema |
| Remapeamento | Teclas e gamepads configuráveis | Modelo de bindings e validação existem | Tela de remapeamento, detecção de conflitos, persistência e nomes de botões por dispositivo |
| Avanço rápido | Hold/toggle, 2x/4x/sem limite, hotkeys | Controlador e preferências existem | Conectar hotkeys e pacing real, respeitando limites de áudio, VBlank e estados sensíveis |
| Capturas | Screenshot por atalho | Ação está prevista nas preferências; captura real não conectada | Capturar o framebuffer composto, escolher diretório e nome seguro, testar em todos os layouts |
| Áudio | Dispositivo host, mixer DS, callback e sincronização | Decodificação/mixer e sessões de saída existem; dispositivo host não conectado | Integrar callback de áudio, seleção de dispositivo, latência e sincronização A/V |
| Saves e slots | Perfis, slots ilimitados e manutenção de saves | Store atômico de imagem existe; parser integral dos setores e gerenciador de slots ainda não estão fechados | Concluir leitura/validação do save Platinum antes de oferecer slots, backup, importação e restauração |
| Perfis | Configurações compartilhadas e dados de jogo separados por perfil | Não há gerenciador de perfis completo confirmado | Definir perfis locais, separação de saves/mods e migração segura; não duplicar configurações globais sem motivo |
| Mods locais | Ativar, desativar, instalar, atualizar e remover | Manager e VFS existem | Conectar ao aplicativo, apresentar compatibilidade e impedir ativação de mods inválidos |
| Catálogo de mods | Índice remoto, downloads e verificação | Modelo de catálogo e verificação Ed25519 existem; fluxo completo de rede/instalação não confirmado | Implementar transporte, hash, assinatura, staging, rollback e atualização segura |
| API de mods | Dados, tabelas e hooks de gameplay | Infraestrutura inicial de catálogo/manifesto existe; API de gameplay não está pronta | Definir API versionada específica para Platinum, com permissões e testes de compatibilidade |
| Conquistas | Integração RetroAchievements | Não implementado | Depois do boot e da identificação estável do jogo/save, criar adaptador opcional e privacidade configurável |
| Multiplayer | Co-op, sala/relay, Union Room e link play | Não implementado | Primeiro reproduzir corretamente os protocolos locais/DS de Platinum; depois avaliar transporte online e sincronização |
| Seletor de versão | Black/White e ROMs por perfil | Não aplicável como seletor Black/White; Arkeon é Platinum | Usar seletor de revisão/região/idioma de Platinum somente quando os perfis de cartucho forem verificados |
| Modos de diagnóstico | Test flags, logs e testes headless | Ferramentas de auditoria e testes headless existem | Painel de diagnóstico, logs exportáveis e capturas de falhas quando a UI existir |
| Distribuição | Launcher, standalone e builds desktop/mobile | App atual é CLI de diagnóstico; empacotamento de jogo não existe | Criar aplicativo host após janela, renderer, áudio e boot; pacotes Windows/Linux/Android separados |

## Recursos recentes do Eidos que precisam de avaliação específica

### Do release 0.2.7

- Mod Manager no jogo, seletor de versão e extração em lugar: adaptar o gerenciamento de mods e a instalação de dados; o seletor Black/White não se aplica.
- Modo standalone e seleção por linha de comando: adaptar ao launcher do Arkeon e à seleção explícita de revisão de Platinum.
- Perfis unificados e saves separados por versão: adotar o princípio de isolamento, não o esquema específico de Black/White.
- Mod API v7, serviços de rede/relógio/hash e tabelas de dados: projetar uma API própria e limitada ao conteúdo e às estruturas comprovadas de Platinum.
- RetroAchievements: recurso opcional, condicionado à estabilidade de boot, identificação de jogo e saves.
- Correções de navegação, foco, feedback e entradas: critérios obrigatórios para a UI Arkeon.

### Do main posterior ao release (linha 0.3.0 e commits seguintes)

A revisão de 07/12/2026 do HEAD `e997721357ff9ec634cbc370f48262f01c686c40` confirma que a linha 0.3.0 já está no changelog de desenvolvimento, mas ainda não é uma release estável. Além dos itens de ABI e temporização já registrados, o changelog atual inclui:

- **Posicionamento automático de batalhas selvagens:** em áreas sem ponto de câmera definido, posiciona a batalha perto do jogador, considera a direção do personagem e evita paredes, desníveis e terreno elevado; limita a rotação da câmera a 18 graus.
- **Cobertura de pontos de batalha de treinadores:** adiciona pontos específicos para 36 treinadores que antes não tinham posição/câmera dedicada.
- **Mod starter.choices:** regras e handlers de mods podem escolher espécies adicionadas além do catálogo base do jogo de referência.
- **Robustez em builds 64-bit e idiomas:** correções para movimentos de aprisionamento, lojas italianas, tabelas Easy Chat europeias, introdução de batalhas e temporização em Windows sem timer de alta resolução.

Adaptação Arkeon: estudar o algoritmo de posicionamento de batalha e os critérios de validação, mas recalcular câmeras, colisões, mapas e limites com os recursos de Platinum. A seleção de iniciais por mod deverá usar apenas os IDs e as regras de save/partida que forem comprovados em Platinum.

**Nota de confiabilidade da referência:** o README atual descreve a história principal como jogável, mas `docs/status.md` ainda aponta o boot ao título como o caminho integrado e lista campo/batalhas como trabalho de integração pendente; o milestone de jogo totalmente concluído também permanece aberto. Por isso, a matriz do Arkeon não tratará o texto resumido do README como prova suficiente. Para cada capacidade, usaremos status detalhado, código, testes e release publicada, registrando divergências em vez de assumir paridade que não esteja demonstrada.

- Auditoria de ABI e assinaturas de funções de overlays, incluindo uniões e ponteiros em builds 64-bit; o HEAD atual corrige parâmetros de uniões de sete membros que eram declaradas incorretamente como uniões de um membro.
- Temporização de alta resolução no Windows para evitar que o tick padrão do sistema estenda esperas curtas e provoque stutter; a correção mantém a resolução de 1 ms mesmo com a janela oculta, minimizada ou coberta. É uma melhoria transversal, não uma cópia de código.
- Testes de regressão para falhas de gameplay, não apenas compilação.
- `starter.choices` pode selecionar espécies adicionadas por mods; em Platinum, adaptar apenas o princípio e os limites de espécie definidos pelo próprio jogo, sem importar IDs ou tabelas de Black/White.
- Colocação de batalhas baseada em posição, câmera, chão e obstáculos: técnica útil como referência, mas precisa ser rederivada para mapas e scripts de Platinum.
- Medição de latência e tempo de frame com unidades corretas em todas as arquiteturas.

## Ordem de execução

### P0 — Primeiro boot nativo real

1. Fechar o inventário de símbolos do caminho de inicialização Platinum.
2. Completar ABI, serviços NitroSDK/NitroSystem e dependências do código de jogo.
3. Conectar scheduler, threads, IRQ, VBlank e OS tick sem um segundo loop de gameplay.
4. Conectar compositor 2D/3D ao presenter e produzir uma captura reproduzível do boot.
5. Validar Windows e Linux; manter Android no mesmo núcleo lógico com backend de plataforma próprio.

### P1 — Experiência básica completa

1. Janela, resize, fullscreen e layouts dual-screen.
2. Entrada física e overlay touch Android.
3. Áudio host e pacing sincronizados.
4. Configurações persistentes, remapeamento, fast-forward, screenshots e diagnóstico.
5. Save Platinum validado, backup e slots.

### P2 — Funções avançadas do Eidos adaptadas

1. Modo uma tela e UI redesenhada por cena Platinum.
2. Temas, escala, teclado virtual e acessibilidade.
3. Gerenciador de mods integrado e catálogo autenticado.
4. API de mods específica de Platinum.
5. Conquistas opcionais.
6. Multiplayer/link play após compatibilidade de gameplay e save.

## Critérios para marcar paridade

Cada função deve registrar:
- origem do comportamento de referência e revisão consultada;
- diferença específica entre Black/White e Platinum;
- arquivos próprios do Arkeon que implementam o comportamento;
- testes unitários e de integração;
- plataformas verificadas e logs/capturas;
- limitações conhecidas e fallback seguro.

A revisão Eidos usada como referência principal desta matriz é `e997721357ff9ec634cbc370f48262f01c686c40`, consultada em 07/12/2026. A última release estável publicada consultada é `v0.2.9`, publicada em 06/12/2026; o changelog de `main` já contém a linha 0.3.0 em desenvolvimento. A matriz acompanha o HEAD para pesquisa técnica, mas diferencia recursos publicados de trabalho ainda em desenvolvimento. Atualizar a revisão e reavaliar a matriz quando o HEAD do projeto de referência avançar de forma relevante.


## Atualização de implementação — 07/12/2026

Desde a primeira versão desta matriz, foram adicionados:
- `arkeon-renderer::present`: montagem de framebuffers Top/Bottom em canvas RGBA8, dual empilhado/lado a lado, gap, troca e modo de tela única.
- `arkeon-renderer::upload`: `GpuUploadFrame` prepara canvas RGBA8 com `bytes_per_row` alinhado a 256 bytes, padding zerado e validação do tamanho de origem para o futuro caminho `copy_buffer_to_texture`; `update_from_presented_frame` reutiliza a alocação quando o layout não muda.
- `arkeon-engine::surface_lifecycle`: estados idempotentes de `resumed`, `suspended`, resize, minimização e recuperação de superfície perdida; ainda é contrato lógico, não cria uma superfície gráfica real.
- `arkeon-platform-host`: `WindowHost` usa Winit 0.30.13 e `ApplicationHandler`; cria e descarta a janela nos callbacks de ciclo de vida, encaminha teclado físico, ponteiro, mouse esquerdo e toque primário para `PlatformEventPump`, e expõe handle para publicar entradas no `InputRouter`. O binário opcional `arkeon-window-host` abre uma janela vazia para diagnóstico, sem iniciar Platinum.
- `WgpuPresenter` usa wgpu 31.0.1 para criar superfície e dispositivo de forma assíncrona, manter uma textura RGBA8 e um staging buffer, copiar o canvas via encoder, desenhar um full-screen triangle com sampler Nearest e ajustar a proporção sem distorção. Trata `Lost`, `Outdated`, `Suboptimal`, `Timeout`, `Occluded` e minimização de forma explícita. Ainda não está ligado ao loop de redraw do `WindowHost`, não recebe frames reais do jogo, nem foi validado em hardware Android.
- `compose_presented_frame_into`: atualização de canvas reutilizável entre frames, preservando a alocação quando o tamanho não muda e limpando o intervalo entre telas.
- `arkeon-engine::platform_events`: event pump normalizado para teclado, gamepad, ponteiro, hot-plug, foco perdido e suspensão, com snapshots conectáveis ao mapper e ao InputRouter.
- `IdleFramePump::start_with_waiter` e o contrato `FrameWaiter`: permitem injetar a espera da plataforma sem colocar APIs nativas no núcleo.
- `arkeon-engine::windows_frame_waiter`: usa waitable timer de alta resolução no Windows 10 1803+, fallback para waitable timer comum e, em falha de API, `thread::sleep`. Ainda precisa de medição real de jitter/consumo; Linux/Android continuam com o waiter portátil.
- Teste de integração do caminho evento normalizado → mapper → InputRouter → estado de entrada DS.

Ainda não há janela host, coleta real de eventos do sistema, upload GPU, interface Android de controles virtuais ou áudio host. A implementação atual é a fronteira lógica e o compositor de buffer, não um presenter executável.

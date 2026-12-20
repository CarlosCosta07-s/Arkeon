# One Screen e Battle Remaster para Pokémon Platinum

## Objetivo e referência funcional

O Eidos organiza a experiência de uma tela por receitas específicas de cena. Uma receita combina elementos da composição do jogo, camadas de hardware, janelas e widgets de interface; ela não escolhe simplesmente uma tela física e esconde a outra. A batalha mantém o mundo como camada principal, consolida mensagens e informações de combatentes e posiciona controles de batalha sobre o palco.

Referências consultadas em 07/12/2026:

- Eidos HEAD: e997721357ff9ec634cbc370f48262f01c686c40.
- Eidos: docs/unified-view.md, docs/unified-view-inventory.md e README.md.
- Pokémon Platinum: pret/pokeplatinum na revisão autorizada 79f40c44924565dc1e88a498db9728f633dabe01, em especial src/battle/battle_main.c, src/battle/battle_subscreen.c, include/battle/battle_subscreen.h, include/field_battle_data_transfer.h e src/gx_layers.c.

O Arkeon adapta esse comportamento aos motores, overlays e estados de quarta geração. A referência não autoriza copiar código, assets, paletas, layouts proprietários ou dados de Black/White.

## Código incorporado

### crates/engine/src/unified_view.rs

O módulo fornece uma primeira resolução de cena baseada em estado explícito:

- DualScreen preserva as duas telas.
- OneScreenRemaster cria receitas para Field e Battle em uma grade lógica de UI 640×360.
- A origem é o motor gráfico lógico, não TOP/BOTTOM. Isso evita supor uma posição fixa: GX_SetDispSelect pode inverter os motores físicos.
- Field usa a composição do motor principal como camada de fundo.
- Battle usa a composição do motor principal e uma camada separada para UI Remaster.
- Unmapped usa DualScreenFallback. Uma cena sem receita não perde conteúdo por acidente.

A função resolve_scene recebe a cena já identificada pelo chamador. Ela não tenta reconhecer o processo de Platinum por comparação de pixels e não lê ainda o estado real do jogo.

### crates/engine/src/battle_remaster.rs

O módulo define a geometria dos elementos visuais e de toque da batalha:

- BattleFormat distingue Single e Double, os formatos tratados por esta primeira etapa.
- BattleUiPage separa Entry, Action, Moves, Target, Bag, Party e Prompt.
- BattleRemasterLayout fornece o palco de batalha em toda a grade, áreas para painéis dos combatentes, mensagens, quatro comandos e os quatro slots originais de golpe.
- hit_test transforma um ponto lógico em uma ação semântica (ChooseCommand, ChooseMove, ChooseTarget, Confirm ou Cancel). O adaptador futuro deverá encaminhar essa ação à entrada de Platinum, nunca executar regras de batalha próprias.
- A geometria é validada contra os limites da grade antes de ser aceita.

A página Action posiciona Fight, Bag, Pokemon e Run como controles sobre o canto inferior direito; Moves e Target usam listas compactas; a mensagem ocupa um slot comum. A formação Double reserva quatro painéis/posições de alvo em vez de supor uma batalha Single.

As regiões Bag e Party ainda são áreas modais de layout, não telas redesenhadas com dados reais; cada uma tem somente uma região explícita de retorno/cancelamento. O host rasteriza painéis e rótulos provisórios, mas não há dados semânticos do jogo nesses cards.

### Entrada de toque nativa do Platinum

`BattleUiAction::platinum_touch_point` converte somente ações cujas regiões foram verificadas em `src/battle/battle_subscreen.c`, na revisão fixada:

| Ação Remaster | Ponto DS | Região original |
|---|---:|---|
| Fight | (128, 84) | `sActionMenuTouchRects[0]` |
| Bag | (40, 168) | `sActionMenuTouchRects[1]` |
| Pokemon | (216, 168) | `sActionMenuTouchRects[2]` |
| Run | (128, 172) | `sActionMenuTouchRects[3]` |
| Move 1 | (64, 52) | `sMoveSelectMenuTouchRects[1]` |
| Move 2 | (192, 52) | `sMoveSelectMenuTouchRects[2]` |
| Move 3 | (64, 116) | `sMoveSelectMenuTouchRects[3]` |
| Move 4 | (192, 116) | `sMoveSelectMenuTouchRects[4]` |

Os nomes dos comandos foram confirmados em `BattleSubscreen_DrawActionMenu`, que posiciona Fight/Bag/Pokemon/Run nas mesmas regiões; os resultados 1–4 são consumidos por `BattleSubscreen_ProcessActionInput`. Os quatro slots de golpe correspondem aos resultados 1–4 da tabela `sMoveSelectMenuTouchRects`. Para páginas Prompt, Confirm/Cancel são mapeados para os dois retângulos de `sYesNoMenuTouchRects`; em Moves/Target, Cancel usa o retângulo de retorno da tabela correspondente. A função é page-aware para não reutilizar um ponto de toque válido no menu errado.

`Hardware2dUnifiedFrame::battle_touch_from_window` usa a viewport do presenter para converter coordenadas da janela ao canvas e depois ao ponto de toque DS. `set_battle_touch_from_window` atualiza apenas o stylus pendente de `GuestMemorySession`, preservando teclas e tampa. Não publica o frame nem força leitura ADC: a publicação e a amostragem continuam no ciclo normal de `GameRuntime`/Touch Panel ARM7. Alvos continuam sem coordenadas porque a ordem depende do layout e das flags do movimento; Bag/Party também aguardam uma integração com os menus originais correspondentes.

### Catálogo de câmera por mapa

BattleCameraCatalog aceita registros explícitos por map_header_id, spot_id e BattleFormat. Cada registro contém uma âncora do jogador, raio de reutilização e pose de câmera validada. resolve seleciona o ponto aprovado mais próximo dentro do raio; sem registro compatível, retorna None para preservar o enquadramento/fundo nativo de Platinum.

O catálogo começa vazio de propósito. Nenhum enquadramento inventado foi incluído.

## Contratos reais de Platinum preservados

src/battle/battle_main.c mostra que a inicialização gráfica da batalha configura BG0 como 3D, carrega o fundo de batalha em BG3, mantém BGs e OBJ do motor principal e ativa OBJ do motor secundário. O subsistema BattleSubscreen fornece a UI original de ações, golpes, seleção de alvo, bolsa/equipe e entrada por toque. O loop BattleContext_Main e a execução dos comandos dos combatentes continuam sendo a autoridade da simulação.

O FieldBattleDTO contém background, terrain, mapHeaderID, mapLabelTextID, horário e clima. Ele não contém a posição tridimensional do jogador nem uma pose de câmera. Por isso, map_header_id sozinho não basta para escolher com segurança uma câmera específica num local com vários pontos de encontro.

## Limites e próxima integração

A integração host da primeira composição também está implementada em `arkeon-platform-host::Hardware2dHostSession::render_unified` e `render_unified_and_submit`. Ela captura os snapshots guest, chama o renderer 2D dos dois engines, resolve `ScenePlan`, usa `SceneLayer.destination` e entrega o canvas de 640×360 ao presenter WGPU. Field e Battle usam o frame do engine principal centralizado em 480×360 (4:3 preservado); Battle acrescenta um overlay RGBA transparente desenhado a partir dos widgets do `BattleRemasterLayout`. `Hardware2dUnifiedFrame::battle_action_at` converte coordenadas lógicas em ações como Fight/Bag, sem executar essas ações. Cenas `Unmapped` e modo Dual preservam o canvas clássico configurado. A rota `render_configured`/`render_configured_and_submit` consome `ApplicationSettings` diretamente: `screen.presentation` escolhe DualScreen/Remaster; orientação vertical/horizontal, intervalo e troca configuram o fallback clássico. As preferências são validadas antes de alterar o layout. O `SettingsStore` já serializa esses campos no esquema v1, e seu teste de round-trip cobre `PresentationMode::Remaster`. **Limite de aplicação:** `app/src/main.rs` continua sendo um CLI de diagnóstico/inspeção de ROM, e ainda não há loop interativo de jogo, janela principal ou tela de opções que chame `render_configured`. A API do host já consome a preferência, mas o aplicativo ainda não a apresenta/aciona durante uma partida.

O overlay atual é um esqueleto visual: botões e painéis são desenhados, mas os cards de combatentes e a mensagem não têm valores de batalha. Os slots MOVE 1–4 são genéricos, não nomes de golpes. O renderer agora aceita um `G3dFrameBuffer` 256×192 como BG0 (`render_display_engine_with_3d`, `render_pair_with_main_3d` e `render_unified_with_main_3d`) e o coloca na lista de backgrounds antes da composição por prioridade; BG1–BG3/OBJ podem ser compostos à frente conforme os registradores DS. **Esse frame deve chegar já rasterizado:** o código ainda não interpreta a FIFO/display list GX de Platinum nem produz automaticamente a geometria, textura, iluminação e profundidade da batalha. O canvas de saída agora chega ao host, mas isso não significa que o jogo esteja inicializando ou que o layout tenha sido validado com uma sessão de Platinum.

Esta etapa é uma fundação integrada/testável, não o modo Remaster completo. Ainda faltam:

1. Identificar Field/Battle e as páginas de menu a partir do process stack, BattleSystem e estado real de Platinum.
2. Ligar os eventos de ponteiro do host e o ciclo de publicação/amostragem de entrada do GameRuntime ao adaptador de stylus; hoje `set_battle_touch_from_window` atualiza o ponto pendente, mas não é chamado automaticamente pelo loop da janela nem avança VBlank/ADC.
3. Obter a posição do jogador e a transformação do mapa antes de iniciar o combate; calibrar e revisar pontos por mapa e por formação com capturas verificáveis.
4. Alimentar `render_unified_with_main_3d` com a saída do renderer GX de Platinum: interpretar FIFO/display list, executar transformações/clipping/rasterização e produzir o buffer 256×192 de BG0. A inserção do framebuffer pré-rasterizado e a composição de prioridades já estão conectadas.
5. Fornecer receitas para menus, Bolsa, equipe, Pokédex, Pokétch, diálogos, transições e overlays; até lá, usar DualScreenFallback.
6. Validar a apresentação com dados/capturas de Platinum em batalhas Single e Double, incluindo treinadores, encontros selvagens, animações e mudanças de página.

Não se afirma que o jogo já dá boot, que a detecção de cena esteja ligada ao runtime real, que ações de toque já sejam despachadas ao jogo, que a câmera Remaster esteja calibrada ou que uma batalha jogável já use o novo HUD. A lógica de combate continua no código original do jogo; esta etapa conecta a composição 2D, o HUD geométrico e uma entrada opcional para o framebuffer BG0 3D ao host, mas ainda não consome os dados semânticos de BattleSystem nem cria esse framebuffer a partir dos comandos GX reais.

## Testes adicionados

Os testes cobrem a preservação do modo dual, seleção de receitas, fallback, posições de comando, slots de golpe, alvos por formação, validação de câmeras, escolha do ponto aprovado mais próximo, composição do frame 2D host em canvas 640×360, overlay de comandos, hit testing semântico, BG0 3D pré-rasterizado e prioridade BG1 sobre BG0 3D. Continuam sendo fixtures sintéticas; não substituem capturas e testes de uma sessão real de Platinum.

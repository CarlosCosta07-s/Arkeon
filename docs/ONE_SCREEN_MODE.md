# Modo uma tela "Remaster"

Meta do Arkeon: oferecer em Pokémon Platinum o mesmo tipo de modo que o Eidos oferece em Black, chamado lá de **Remaster**: uma visão unificada widescreen no lugar das duas telas do DS, com interface refeita e batalhas dentro do mapa real. Este documento registra o desenho próprio do Arkeon, inspirado na documentação do Eidos (MIT): `unified-view.md`, `unified-view-plan.md` e `battle-backdrop.md`. Nenhum código, receita ou inventário de cenas de Black foi copiado; as cenas e a arte de Platinum são outras e serão inventariadas separadamente.

## O que o modo Remaster é

1. **Layout adicional, não substituto.** As duas telas (empilhadas ou lado a lado) permanecem como opção permanente. A uma tela é um terceiro layout.
2. **Receita por cena.** Não há "tela base". Cada cena escolhe, deliberadamente, quais elementos das duas telas do DS aparecem na visão única: recortes de uma tela, camadas de hardware (BG, OBJ, janela, vista 3D), janelas de texto do jogo ou widgets desenhados pelo port com a fonte e os dados do jogo.
3. **Fallback por cena.** Cena sem receita mostra o layout de duas telas escalado. Isso é operação normal, não erro. A troca usa o fade do próprio jogo.
4. **O canvas preenche a janela.** Não mantém o 4:3 do DS. O 3D (campo e batalha) é renderizado na forma da janela: alarga-se o campo de visão horizontal e mantém-se o vertical, sem esticar nem dar zoom.
5. **Escalas independentes.** O gameplay renderiza na resolução total da janela; a arte 2D original de Platinum preserva sua grade de pixels do DS; a interface redesenhada do Remaster usa uma grade lógica própria de 640×360. Essa última é apresentada em múltiplos inteiros de 2× em 1280×720, 3× em 1920×1080 e 4× em 2560×1440, sem esticar a composição. Em proporções diferentes, o maior múltiplo inteiro que cabe é centralizado; janelas menores recorrem ao ajuste proporcional.
6. **Arte: cortar, não escalar.** Pixel art não sobrevive a escala fracionária. Painéis encolhem removendo pixels sem informação e reaproximando peças, nunca redimensionando.
7. **Interface refeita onde a segunda tela tinha conteúdo** (menu, mochila, Pokédex, comandos de batalha, opções, cartão do treinador, PC, salvar), com as cores, a fonte e os ícones do próprio jogo.
8. **Batalhas Remaster.** A batalha acontece no mapa 3D real onde começou, com a câmera da própria batalha; o cenário padrão do jogo (plataformas, disco, domo do céu) não é desenhado. Exige tabela de pontos de batalha por local, regras de posicionamento (inimigo na direção do olhar, nada removido da vista, chão nivelado) e ajuste das câmeras de introdução.
9. **Mods caem no fallback**, a menos que tragam uma receita em arquivo de dados.

## Implementado (`arkeon_engine::display_layout`)

- `Layout::dual`, `Layout::single` e `Layout::new` (receitas arbitrárias, validadas).
- `widescreen_canvas`: canvas lógico com altura 192 e largura pela proporção da janela (mínimo 256).
- `horizontal_widening`: fator exato (fração) de alargamento do 3D em relação ao 4:3.
- `ui_scale`: maior múltiplo inteiro do pixel do DS para a interface.
- `REMASTER_UI_LOGICAL_WIDTH`, `REMASTER_UI_LOGICAL_HEIGHT` e `remaster_ui_viewport`: viewport independente para a grade redesenhada 640×360, com escala inteira, centralização e mapeamento janela → coordenadas lógicas. A função é matemática pura; ainda não está ligada ao compositor ou a uma tela renderizada.
- `Viewport::fit` (bordas, escala fracionária ou inteira) e mapeamento janela → canvas → painel de toque, inclusive com camadas esticadas.
- Testes de bordas, camadas sobrepostas, receitas inválidas, overflow e canvas widescreen.

## Dependências que ainda não existem

| Peça do Remaster | Depende de |
| --- | --- |
| Compositor de receitas | Compositor 2D que gere camadas separadas (BG/OBJ/janelas) |
| 3D alargado | Pipeline 3D (geometria, câmeras, modelos, texturas) |
| Batalha no mapa real | 3D do mapa de Platinum, grade de caminhada, tabela de pontos, ganchos na batalha |
| Interface refeita | Fonte, ícones e dados do jogo carregados; kit de interface do Arkeon |
| Todas as receitas | Boot e cenas de Platinum rodando, para poder inventariá-las |

## Ordem de trabalho

1. Boot e compositor 2D das duas telas (modo dual como referência de correção).
2. Pipeline 3D do campo.
3. Layout uma tela simples com fallback por cena e canvas widescreen.
4. Inventário das cenas de Platinum e receitas unificadas: campo e menus primeiro.
5. Interface refeita (kit) para menu, mochila, Pokédex e batalha.
6. Batalhas Remaster no mapa real, com editor de pontos.

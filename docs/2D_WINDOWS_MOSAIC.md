# Janelas 2D e mosaico

## Referência e escopo

A implementação segue o comportamento documentado no Eidos HEAD `44ce859d5039dd8f17afd01de1aa5b829b4a0331`, especialmente `docs/engine-2d.md`, `engine/g2d/window.c`, `engine/g2d/hwcompose.c` e os testes de hardware compositor em `tests/test_hwcompose.c`. Nenhum código ou asset foi copiado; as APIs e os testes de Arkeon são independentes.

## WIN0, WIN1, OBJ window e outside

`arkeon_renderer::windows::WindowSystem` resolve a máscara de cada pixel na ordem de prioridade:

1. WIN0, se habilitada e dentro do retângulo;
2. WIN1, se habilitada e dentro do retângulo;
3. OBJ window, quando há máscara fornecida e o pixel pertence a ela;
4. outside, para todos os pixels restantes.

Os retângulos são semiabertos `[x1, x2) × [y1, y2)`. Se o limite direito/inferior ultrapassar o quadro ou ficar antes do início correspondente, ele é tratado como a borda da tela. Quando WIN0, WIN1 e OBJ window estão desativadas, todas as camadas e o efeito de cor ficam liberados, independentemente da máscara outside.

Cada região mantém os seis bits: BG0..BG3, OBJ e EFFECT. `ObjWindowMask` recebe um byte por pixel. `ObjLayer::render_frame_with_mosaic` agora retorna `ObjRenderResult`, separando o buffer de cor do OBJ e a máscara união dos sprites mode OAM 2. Pixels de índice zero ficam transparentes; pixels não-zero marcam a máscara sem entrar no buffer de cor. Passe `frame.obj_window_mask` a `WindowSystem::new` como `ObjWindowMask.pixels`.

## Composição com janelas

`compose_rgba_with_windows` recebe um `RgbaComposeScene` com BG indexado, BG rasterizado RGBA, OBJ e paletas. A máscara é consultada antes de montar a pilha de candidatos; uma camada escondida não pode virar primeiro nem segundo alvo. O compositor preserva a prioridade DS: OBJ vence o empate com BG, e entre BGs vence o menor índice.

`compose_rgba_with_windows_and_effects` usa a mesma pilha filtrada. Além das máscaras de camada, o bit EFFECT da região ativa decide se BLDCNT pode atuar naquele pixel. Quando alpha blend é permitido, o segundo alvo é somente a camada visível diretamente abaixo do primeiro alvo; um alvo dois níveis abaixo não participa.

## Registrador MOSAIC e grade de amostragem

`MosaicRegisters::from_register` decodifica o registrador `MOSAIC` (0x0400004C / 0x0400104C):

- bits 0..3 e 4..7: largura/altura de mosaico BG, cada tamanho codificado como valor mais um;
- bits 8..11 e 12..15: largura/altura de mosaico OBJ, também valor mais um;
- cada eixo resulta em 1..=16 pixels.

`MosaicSize::apply_indexed` e `apply_rgba` aplicam a grade global a qualquer raster BG já resolvido. Para o pixel da tela `(x, y)`, a amostra vem de `(x - x % H, y - y % V)`. O formato original é preservado, inclusive banco/index e transparência alpha zero. Por ser um estágio pós-rasterização, a mesma operação serve para BG texto, affine e bitmap, sem duplicar as regras de amostragem de cada formato.

Para OBJ, attr0 bit 12 agora é decodificado como `mosaic`, sem rejeitar o sprite. `ObjLayer::render_with_mosaic` aplica a fase da grade em coordenadas de tela, antes de buscar o pixel de origem; assim sprites deslocadas da origem da célula mantêm a fase global. Se a célula começar antes do canvas do OBJ, a amostra é limitada à primeira coluna/linha da própria sprite. O inverse-map affine usa a coordenada de canvas já mosaificada, mantendo a matriz e o double-size.

## Verificação sintética

Os testes cobrem prioridade das regiões, retângulos semiabertos e limites que representam a borda da tela, ausência total de janelas, dimensão de máscara OBJ inválida, filtragem de BG e efeito por pixel, decode dos quatro tamanhos MOSAIC, amostragem de buffers indexados/RGBA e grade global de OBJ em x=1 (quando a primeira célula começa antes do sprite).

A validação CI 1785 passou em Linux e Windows (formatação, workspace tests, SaveTable, ABI C/Rust, Clippy e SVG) e em Android arm64 (cross-compilação/link de runtime e crates ABI). A implementação de MOSAIC passou integralmente na CI 1799 em Linux/Windows e no cross-compile Android arm64. A geração OBJ mode 2 foi acrescentada depois; CI 1800 está verificando esse último incremento. Nenhum teste usa ROM, NARC, NCGR/NCLR ou dado de jogo de Pokémon Platinum.

## Limites

As APIs são host-side e headless. Ainda não leem WIN0H/WIN0V, WIN1H/WIN1V, WININ/WINOUT, MOSAIC ou DISPCNT da memória de registradores/VRAM do jogo. A máscara OBJ window é gerada por `ObjLayer::render_frame_with_mosaic`; o chamador só conecta o buffer retornado ao `WindowSystem`. Também permanecem pendentes OBJ semitransparente, bitmap OBJ, extended affine BG com mapa de 16 bits, paletas estendidas e o caminho integrado de estado VRAM → compositor → apresentação. Portanto, windows/mosaic por APIs não significam renderer 2D completo nem primeiro boot visual.

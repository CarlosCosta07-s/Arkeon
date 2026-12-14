# Janelas 2D e mosaico

## Referência e escopo

A implementação segue o comportamento documentado no Eidos HEAD `c2624cf264163c4746adf4f370f443485cc692a9`, consultado em 13/12/2026, especialmente `docs/engine-2d.md`, `engine/g2d/window.c`, `engine/g2d/hwcompose.c` e os testes do compositor. A referência foi usada para validar a prioridade de WIN0/WIN1/OBJ/outside, as máscaras de seis bits e os efeitos por pixel. Nenhum código ou asset foi copiado; as APIs e os testes do Arkeon são independentes.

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

## Integração com os registradores do DS

`render_display_engine_with_3d` já lê `DISPCNT`, `WIN0H/WIN0V`, `WIN1H/WIN1V`, `WININ/WINOUT`, `MOSAIC` e `MASTER_BRIGHT` dos snapshots dos registradores de cada engine e aplica essas configurações no compositor host.

`arkeon_engine::gx_bg_ffi` agora fornece as entradas C ABI `GX_SetVisibleWnd`/`GXS_SetVisibleWnd`, `G2/G2S_SetWnd0/1InsidePlane`, `G2/G2S_SetWndOutsidePlane` e `G2/G2S_SetWnd0/1Position`. As rotinas atualizam os bits WIN0/WIN1/OBJ de `DISPCNT`, as máscaras de região e os limites de 8 bits dos retângulos, preservando os demais campos e o outro engine. Testes sintéticos verificam o packing de coordenadas, o isolamento dos dois engines, as máscaras de efeitos e a rejeição de entradas inválidas.

A unidade original `hardware_window.c` já está compilada no arquivo estático separado. Suas funções de escrita direta usam os providers de janela. As funções `Request*` chamam o wrapper C ABI `SysTask_ExecuteAfterVBlank`; o build host liga esse wrapper aos quatro managers do `gSystem` por um hook executado dentro de `InitSystem`, depois da quarta inicialização e antes da habilitação de VBlank. Assim, as solicitações podem ser enfileiradas no manager post-VBlank original. A execução efetiva continua pendente porque `NitroMain` ainda não está ligado ao runtime ativo; o caminho de VBlank também deve respeitar que `DummyVBlankIntr` não executa tarefas VBlank.

O módulo `arkeon_engine::platinum_gx_ffi`, que usa o mesmo binding de sessão instalado pelo bootstrap original, fornece `GX_HBlankIntr`/`GX_VBlankIntr`, que atualizam somente os bits HBI/VBI de `DISPSTAT` e devolvem o estado anterior, e os getters `GX_IsHBlank`/`GX_GetVCount`, que leem os bits/contadores do backing guest. Isso fecha o acesso C ABI aos registradores, não o sinal temporal: nenhum produtor de scanlines atualiza HBLK/VCOUNT nem gera os eventos HBlank/VCount no dispatcher host.

O novo módulo `arkeon_engine::scanline_clock` calcula a fase temporal a partir de uma época monotônica e do clock exato DS: frame, linha 0..262, dot 0..354, início de HBlank no dot 256 e início de VBlank na linha 192. Ele também calcula o prazo absoluto da próxima borda HBlank ou início de scanline, com arredondamento para cima. Essa peça é pura e testada; ainda não está ligada ao `IdleFramePump`, não atualiza DISPSTAT/VCOUNT e não dispara IRQ.

## Limites

As APIs de janela/mosaico e o compositor continuam headless: a leitura dos registradores e a composição de frames sintéticos não equivalem a uma janela de jogo ou a um boot de Platinum. O produtor de scanlines, o despacho temporal HBlank/VCount, a integração dos handlers IRQ e a execução de `ExecScreenFade` no loop original continuam pendentes. Também permanecem pendentes OBJ semitransparente, bitmap OBJ, extended affine BG com mapa de 16 bits, paletas estendidas e a apresentação integrada do frame do runtime. Portanto, suporte a janelas/mosaico nos registradores não significa renderer 2D completo nem primeiro boot visual.

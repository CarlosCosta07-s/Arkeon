# Extended affine e paletas BG estendidas

## Referência e escopo

O comportamento de referência foi conferido no Eidos HEAD 44ce859d5039dd8f17afd01de1aa5b829b4a0331, especialmente em engine/g2d/hwcompose.c, engine/g2d/g2d.h, engine/g2d/bg.c e tests/test_hwcompose.c. Nenhum código, asset ou fixture do Eidos foi copiado.

Esta etapa acrescenta duas leituras host-side:
- BG extended affine com mapa de 16 bits e tiles 8bpp;
- BG texto 8bpp com um slot de paleta estendida de 16 linhas por 256 cores.

Não acrescenta ainda a leitura do estado real de registradores, o mapeamento de bancos VRAM nem a construção automática de todos os layers do engine.

## BG extended affine

O módulo crates/renderer/src/extended_affine_bg.rs fornece ExtendedAffineBg e ExtendedAffinePixel. Ele reutiliza AffineBgSize e AffineBgTransform, de modo que tamanho, matriz e referência mantêm o contrato das camadas affine já existentes.

Cada entrada do mapa tem dois bytes little-endian:
- bits 0..9: número do tile 8bpp;
- bit 10: espelhamento horizontal;
- bit 11: espelhamento vertical;
- bits 12..15: linha da paleta, entre 0 e 15.

O mapa é linear row-major, com width / 8 entradas em cada linha. Os tamanhos suportados são 128x128, 256x256, 512x512 e 1024x1024. Cada tile tem 8x8 pixels e 64 bytes. O índice de pixel zero é transparente.

A transformação inversa usa PA/PB/PC/PD assinados em 8.8 e BGxX/BGxY assinados em 20.8, com sign-extension de 28 bits. O bit wrap escolhe entre repetição dentro da dimensão de potência de dois e transparência fora do mapa.

ExtendedAffineBg.render_rgba recebe a paleta BG normal de 256 cores e uma paleta estendida opcional com 16 x 256 cores BGR555. Quando a paleta estendida está presente, a cor é palette_row * 256 + pixel_index. Sem ela, a linha do mapa é ignorada e o índice consulta a paleta normal, preservando a distinção entre o modo base e o caminho de extended palette.

## BG texto 8bpp e slots estendidos

TextBg.render_rgba_with_extended_palette aceita um slot estendido com 4096 entradas BGR555. A entrada do mapa continua selecionando tile, H/V flip e linha de paleta; no modo 8bpp, os quatro bits superiores selecionam a linha de 256 cores. Índice zero continua transparente. A API rejeita explicitamente BG 4bpp, pois esse formato usa bancos convencionais de 16 cores e não este caminho 256-colour.

A função text_extended_palette_slot resolve o slot de BG texto:
- BG0 usa slot 0 por padrão e slot 2 com o seletor alternativo;
- BG1 usa slot 1 por padrão e slot 3 com o seletor alternativo;
- BG2 e BG3 usam os slots 2 e 3, sem alteração pelo seletor alternativo.

O seletor alternativo corresponde ao bit 13 de BGxCNT para BG0/BG1. DISPCNT bit 30 ainda precisa habilitar o uso global de extended palettes; a API recebe o slot já escolhido pelo chamador e não lê esse registrador.

Para o caminho extended affine, o slot estendido segue o índice BG da camada (BG0..BG3), como no contrato verificado em hwcompose.c. A função de renderização recebe diretamente o slot selecionado.

## Verificação

Os testes sintéticos cobrem:
- decodificação do mapa de 16 bits, número do tile, H-flip e linha de paleta;
- transformação de referência negativa, wrap e coordenada fora do mapa;
- escolha de uma linha estendida específica e fallback para a paleta BG normal;
- validação de mapas curtos, tiles ausentes, paletas curtas e formato inválido no caminho de texto;
- seleção dos slots 0/1 versus 2/3 para BG0/BG1 e comportamento fixo de BG2/BG3.

A CI 1814 passou em Linux e Windows (formatação, workspace tests, SaveTable, ABI C/Rust, Clippy e SVG) e no cross-compile/link Android arm64. A CI 1816 está verificando também o helper de seleção de slots. Nenhum teste utiliza ROM, NARC, NCGR/NCLR ou dado extraído de Pokémon Platinum.

## Limites atuais

As camadas recebem mapas, tiles e paletas lineares, já resolvidos pelo chamador. Ainda não leem BGxCNT, DISPCNT, PA/PB/PC/PD, BGxX/BGxY, VRAMCNT nem os bancos E/F/G/H/I; tampouco escolhem e copiam os slots físicos de extended palette a partir do mapeamento de VRAM. A integração com compositor é possível pela saída RGBA, mas falta o adaptador que converte o estado do jogo em buffers e camadas para o compositor. Extended affine e extended palettes por API não significam renderer 2D completo nem primeiro boot visual.

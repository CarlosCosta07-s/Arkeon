# Camadas BG afins do Arkeon

## Referência e escopo

Esta etapa adiciona duas famílias de BG que usam a matriz affine do DS: BG tiled regular e bitmap affine. O comportamento de referência do Arkeon é consultado no Eidos em HEAD `44ce859d5039dd8f17afd01de1aa5b829b4a0331`, especialmente `docs/engine-2d.md`, `engine/g2d/bg_affine.c`, `engine/g2d/hwcompose.c` e `tests/test_bg_affine.c`. A referência é funcional; nenhum código ou asset foi copiado.

Contratos complementares de hardware consultados: [GBATEK — DS LCD I/O / BG modes](https://archive.ph/Ws1cO) e [libnds — background.h](https://github.com/blocksds/libnds/blob/master/include/nds/arm9/background.h).

## BG affine tiled regular

`arkeon_renderer::affine_bg::AffineBg` lê mapa de uma entrada de 8 bits por tile, tiles de 8x8 em 8bpp e quatro mapas quadrados: 128x128, 256x256, 512x512 e 1024x1024. O mapa é linear row-major, com `width / 8` entradas por linha; cada byte seleciona um dos 256 tiles disponíveis, sem flip ou banco de paleta.

`AffineBgTransform` mantém PA/PB/PC/PD em signed 8.8 e as referências BGxX/BGxY em signed 20.8, no domínio de 28 bits do registrador. Para cada pixel de saída:

```text
source_x = floor((reference_x + PA*x + PB*y) / 256)
source_y = floor((reference_y + PC*x + PD*y) / 256)
```

A fração é descartada por shift aritmético, inclusive para coordenadas negativas. Com wrap habilitado, os dois eixos são repetidos no tamanho quadrado da área; sem wrap, uma coordenada fora da área resulta em pixel transparente. O índice 0 é transparente. A API também converte os índices para RGBA8 usando uma paleta BGR555 de 256 entradas.

## Bitmap affine

`arkeon_renderer::bitmap_bg::AffineBitmapBg` lê um framebuffer linear row-major sob a mesma matriz e referência affine.

| Formato | Leitura do pixel | Transparência |
|---|---|---|
| `Indexed8` | índice de 8 bits na paleta BG de 256 cores | índice 0 |
| `DirectColor16` | BGR555 little-endian nos 15 bits inferiores | bit 15 limpo |

Os quatro tamanhos bitmap padrão são 128x128, 256x256, 512x256 e 512x512. O direct-color 16bpp usa BGR555, com bit 15 ativo indicando pixel opaco.

O código também cobre os dois modos large bitmap — 512x1024 e 1024x512 — somente no engine A e em Indexed8. Eles correspondem ao modo 6 do engine principal; o modo 6 não existe no engine B. Esta é uma extensão além da implementação do Eidos consultada, que marca large bitmap como não suportado em seu caminho de BG. A regra foi implementada a partir das descrições públicas de GBATEK e libnds, não atribuída à referência Eidos.

## Verificação

Os testes são sintéticos e cobrem:

- identidade affine, rotação de 90 graus, translação e escala;
- coordenadas de referência negativas, sinal de 28 bits e wrap/recorte;
- tamanho de mapa, índice de tile e paleta fora dos limites;
- bitmap indexado, paleta BGR555 e índice zero transparente;
- bitmap direct-color, BGR555 e bit 15 como alpha;
- tamanhos padrão e large bitmap;
- restrições de large bitmap ao engine A e formato Indexed8.

Nenhum teste utiliza ROM, NARC, NCGR/NCLR, SDAT ou dados extraídos de Pokémon Platinum.

## Limites atuais

As duas APIs são host-side e headless. Recebem mapas, tiles e buffers já lineares e não leem DISPCNT, BGxCNT, BGxX/BGxY a partir de memória de registradores nem resolvem bancos de VRAM. O resultado do BG affine tiled é indexado; o bitmap produz RGBA. Ainda não há uma abstração comum de raster RGBA integrada à ordenação de prioridade e aos efeitos de cor do compositor.

Permanecem pendentes o extended affine com entradas de mapa de 16 bits e paletas estendidas, janelas WIN0/WIN1/OBJ, mosaico, composição unificada das camadas RGBA e leitura do estado completo de hardware/VRAM. O caminho OBJ afim foi implementado separadamente em `docs/OBJ_AFFINE.md`. Portanto, esta etapa não deve ser descrita como renderer 2D completo nem como primeiro boot visual.

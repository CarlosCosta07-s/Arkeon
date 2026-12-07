# Construção de BG texto diretamente da VRAM

## Caminho vertical implementado

O módulo `arkeon_renderer::background_builder` implementa caminhos verticais
para BG texto, affine tiled, extended affine e bitmap:

1. recebe DISPCNT/BGxCNT e, para BG affine, PA/PB/PC/PD/BGxX/BGxY já lidos pelo runtime;
2. decodifica engine, tipo, prioridade, bases, profundidade, tamanho e opções;
3. lê mapas, tiles ou pixels pela janela Main BG ou Sub BG construída a partir de VRAMCNT;
4. lê paleta estendida do slot VRAM selecionado ou recebe a paleta normal de palette RAM;
5. instancia os rasterizadores existentes (`TextBg`, `AffineBg`, `ExtendedAffineBg`, `AffineBitmapBg`) e produz 256×192 RGBA.

As funções principais são `render_text_background`,
`render_affine_background`, `render_extended_affine_background` e
`render_bitmap_background`. Elas não acessam diretamente registradores MMIO;
a camada chamadora passa os valores atuais de cada registrador.

## Paletas

A paleta normal é fornecida como BGR555 pelo runtime, porque palette RAM é uma
região separada da VRAM. Quando a camada é BG texto 8bpp e DISPCNT bit 30
habilita as paletas estendidas, o descritor seleciona um dos quatro slots
lógicos BG0–BG3 no slot físico de paletas estendidas do engine.

## Testes

Os testes sintéticos cobrem:

- BG texto 4bpp, mapa e tile data em bancos VRAM diferentes, paleta normal e saída RGBA;
- BG affine tiled 8bpp com matriz identidade;
- BG extended affine, entrada de mapa com linha de paleta e paleta estendida;
- bitmap direct-color16 com bit de opacidade;
- prioridade, scroll, seleção de paleta, rejeição de tipos incompatíveis e índice inválido.

## O que ainda falta

Os quatro caminhos cobrem os rasterizadores BG, mas não selecionam nem compõem
automaticamente todas as camadas do engine. Próximas integrações:

- leitura automática de DISPCNT/BGxCNT/HOFS/VOFS pelo runtime DS;
- BG affine tiled, BG extended affine e bitmap affine a partir de VRAM;
- OBJ a partir de OAM, OBJ VRAM e OBJ palette RAM;
- janelas, mosaico, efeitos e composição de prioridades sobre o estado do
  hardware em cada engine;
- renderização/captura 3D em BG0 e apresentação sincronizada das duas telas.

A existência deste caminho vertical não significa que o renderer 2D completo
esteja concluído.

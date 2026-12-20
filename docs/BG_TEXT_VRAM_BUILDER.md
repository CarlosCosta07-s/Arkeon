# Construção de BG texto diretamente da VRAM

## Caminho vertical implementado

`arkeon_renderer::background_builder` implementa construtores de BG texto,
affine tiled, extended affine e bitmap. O coordenador
`arkeon_renderer::hardware_2d` chama esses construtores automaticamente a
partir dos snapshots de display e VRAM para cada engine:

1. recebe DISPCNT/BGxCNT e, para BG affine, PA/PB/PC/PD/BGxX/BGxY já lidos pelo runtime;
2. decodifica engine, tipo, prioridade, bases, profundidade, tamanho e opções;
3. lê mapas, tiles ou pixels pela janela Main BG ou Sub BG construída a partir de VRAMCNT;
4. lê paleta estendida do slot VRAM selecionado ou recebe a paleta normal de palette RAM;
5. instancia os rasterizadores existentes (`TextBg`, `AffineBg`, `ExtendedAffineBg`, `AffineBitmapBg`) e produz 256×192 RGBA.

As funções principais são `render_text_background`,
`render_affine_background`, `render_extended_affine_background` e
`render_bitmap_background`. Elas não acessam diretamente registradores MMIO;
o coordenador lê os descritores/registradores do snapshot e passa os valores
para os construtores. Os fundos RGBA retornados entram na mesma pilha de
prioridade do compositor.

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

A seleção e composição das camadas BG texto/affine/extended/bitmap já foram
ligadas ao coordenador de hardware. A mesma cena também integra OBJ normal e
affine, OBJ window, janelas retangulares, mosaico, prioridade, efeitos de cor e
o canvas dual-screen.

Próximas integrações:

- conectar as chamadas reais GX/G2 do jogo aos registradores e backings guest;
- implementar OBJ semitransparente, bitmap OBJ e OBJ extended palette;
- implementar display capture e display modes VRAM/Main Memory;
- conectar a camada 3D a BG0 após o pipeline GX;
- executar a ponte `Hardware2dHostSession` no loop real de Platinum e validar
  cenas reais em comparação com um oracle reproduzível.

O caminho integrado ainda usa snapshots/fixures sintéticos para os testes; não
declara boot jogável nem paridade pixel-a-pixel com hardware.

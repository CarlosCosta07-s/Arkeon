# Construção de BG texto diretamente da VRAM

## Caminho vertical implementado

O módulo `arkeon_renderer::background_builder` implementa o primeiro caminho
vertical de uma camada 2D do hardware para o framebuffer:

1. recebe DISPCNT, BGxCNT, HOFS e VOFS já lidos pelo runtime;
2. decodifica o engine, tipo, prioridade, bases, profundidade, tamanho, scroll e
   seleção de paleta por `arkeon_renderer::display`;
3. lê o screen block e a região de tiles pela janela Main BG ou Sub BG que foi
   construída a partir de VRAMCNT;
4. lê a paleta estendida do slot VRAM selecionado ou recebe a paleta normal do
   estado de palette RAM;
5. instancia o rasterizador `TextBg` já existente e produz 256×192 RGBA.

A função principal é `render_text_background`. Ela não acessa diretamente os
registradores MMIO; a camada chamadora passa os valores atuais de cada
registrador.

## Paletas

A paleta normal é fornecida como BGR555 pelo runtime, porque palette RAM é uma
região separada da VRAM. Quando a camada é BG texto 8bpp e DISPCNT bit 30
habilita as paletas estendidas, o descritor seleciona um dos quatro slots
lógicos BG0–BG3 no slot físico de paletas estendidas do engine.

## Testes

Os testes sintéticos constroem um mapa e tile data por duas janelas de bancos
VRAM diferentes, rasterizam a tela e verificam a cor RGBA. Também cobrem
prioridade, scroll, rejeição de tipos BG incompatíveis, índice BG inválido e
leitura de uma cor do slot de paleta estendida.

## O que ainda falta

Este caminho ainda cobre somente BG texto. Próximas integrações:

- leitura automática de DISPCNT/BGxCNT/HOFS/VOFS pelo runtime DS;
- BG affine tiled, BG extended affine e bitmap affine a partir de VRAM;
- OBJ a partir de OAM, OBJ VRAM e OBJ palette RAM;
- janelas, mosaico, efeitos e composição de prioridades sobre o estado do
  hardware em cada engine;
- renderização/captura 3D em BG0 e apresentação sincronizada das duas telas.

A existência deste caminho vertical não significa que o renderer 2D completo
esteja concluído.

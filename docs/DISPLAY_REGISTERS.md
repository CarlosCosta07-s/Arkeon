# Decodificação de registradores de display e BG

## Objetivo

O módulo `arkeon_renderer::display` converte DISPCNT e BGxCNT em descritores
tipados que serão consumidos pelo construtor automático de camadas. Ele não
lê os registradores do runtime, não consulta VRAM e não compõe os framebuffers.
A integração com essas camadas ainda é uma etapa separada.

## DISPCNT

A decodificação contempla:

- BG mode (bits 0–2) e habilitação individual de BG0–BG3 (bits 8–11);
- habilitação de OBJ, WIN0, WIN1 e OBJ window (bits 12–15);
- modo de saída (bits 16–17);
- mapeamento OBJ 1D/2D (bit 4) e boundary 1D (bits 20–21);
- base alta de caracteres e mapas para o engine principal (bits 24–29);
- habilitação global das paletas BG estendidas (bit 30);
- BG0 3D no engine principal quando DISPCNT bit 3 está ativo.

## Tabela de BG mode

A tabela segue a classificação utilizada pelo compositor de hardware de
referência Eidos:

| Mode | BG0 | BG1 | BG2 | BG3 |
|---:|---|---|---|---|
| 0 | Text | Text | Text | Text |
| 1 | Text | Text | Text | Affine |
| 2 | Text | Text | Affine | Affine |
| 3 | Text | Text | Text | Extended |
| 4 | Text | Text | Affine | Extended |
| 5 | Text | Text | Extended | Extended |
| 6 | Text | Disabled | Large (main only) | Disabled |
| 7 | Unsupported | Unsupported | Unsupported | Unsupported |

O BG0 3D substitui o tipo tabulado de BG0 somente no engine principal, com BG0
habilitado. Mode 6 do engine secundário não é considerado uma combinação
gráfica suportada.

## BGxCNT

O descritor registra prioridade, character base, screen/map base, bitmap base,
mosaic, profundidade 4/8 bpp, campo de tamanho, affine wrap, seleção da paleta
alternativa e scroll X/Y (9 bits).

- Character base: base alta do engine principal + bits 2–5 em unidades de 16 KiB.
- Screen/map base: base alta do engine principal + bits 8–12 em unidades de 2 KiB.
- Bitmap base: bits 8–12 em unidades de 16 KiB.
- Text size: 256x256, 512x256, 256x512 ou 512x512.
- Extended BG palette: resolvida somente para BG texto 8bpp quando DISPCNT bit 30
  está ativo; BG0/BG1 podem selecionar slot alternativo via BGxCNT bit 13.

Para camadas affine e extended, o descritor preserva o código de tamanho e os
bits crus; a interpretação final depende do subtipo selecionado pelo BG mode.

## OBJ

A configuração OBJ decodifica habilitação, mapeamento 1D/2D e granularidade
1D de 32/64/128/256 bytes a partir de DISPCNT.

## Limites atuais

Esta implementação é somente o decodificador de registradores. Permanecem
pendentes:

1. ligar a escrita de DISPCNT/BGxCNT/HOFS/VOFS/VRAMCNT ao runtime DS;
2. construir TextBg/AffineBg/ExtendedAffineBg/BitmapBg a partir das regiões
   físicas mapeadas pela VRAM;
3. ligar OAM, tiles OBJ e paletas ao mesmo estado do engine;
4. compor as quatro BGs, OBJ, janelas, mosaico e efeitos em cada engine;
5. aplicar sincronização de frame, display capture, 3D em BG0 e apresentação
   dos dois engines na saída host/Remaster.

O módulo não significa que o renderer 2D de Platinum esteja concluído.

## Testes

Os testes unitários cobrem a tabela completa de BG modes, exceção de BG0 3D,
restrições do engine secundário, display modes, habilitações de BG/OBJ/windows,
bases altas main/sub, prioridade, scroll, mosaic, profundidade de cor, tamanho
de BG texto, seleção de paleta estendida e configuração de mapeamento OBJ.

## Referência

- Eidos `engine/g2d/hwcompose.c`: tabela `k_bg_kind` e construção de camadas
  em `build_bgs`.
- Eidos `engine/g2d/hwcompose.c`: leitura de DISPCNT, BGxCNT e registradores
  associados.
- Eidos `docs/engine-2d.md`: arquitetura do compositor 2D.

A referência serve para comparar comportamento e contratos; o Arkeon mantém
implementação própria em Rust.

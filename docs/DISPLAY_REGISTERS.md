# Decodificação de registradores de display e BG

## Objetivo

`arkeon_ds_services::DsDisplayMemory` mantém as janelas de registradores 2D
dos dois engines, palette RAM e OAM. `GuestMemorySession` despacha os acessos
guest a esses backings e publica um snapshot imutável. O módulo
`arkeon_renderer::display` decodifica DISPCNT/BGxCNT, e
`hardware_2d::Hardware2dRenderer` usa esses descritores para selecionar e
construir as camadas, compor janelas/efeitos e produzir uma tela RGBA8.
`platform-host::Hardware2dHostSession` faz a ponte entre a sessão guest e o
renderer persistente; o loop real de Platinum ainda precisa chamar essa ponte
no limite correto do frame.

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

A captura e a composição dos snapshots host já estão integradas, mas não
existe ainda uma ABI GX ligada às chamadas do código original de Platinum.
Permanecem pendentes:

1. fazer as chamadas NitroSDK/GX reais atualizarem esses backings por uma
   interface C/Rust de sessão;
2. implementar display mode VRAM/Main Memory e display capture;
3. conectar o resultado 3D a BG0, usando a pipeline GX;
4. validar pixels de cenas reais de Platinum, além das fixtures sintéticas;
5. chamar a ponte de apresentação a partir do loop real de frames do jogo.

O caminho 2D funciona sobre snapshots sintéticos do estado de hardware; ainda
não é uma sessão jogável de Platinum.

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

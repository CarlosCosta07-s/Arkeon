# OBJ afim do Arkeon

## Referência e escopo

Esta etapa adiciona rotação/escala de sprites OBJ a partir da OAM, preservando o caminho de sprites normais já existente. A referência comportamental é o Eidos em HEAD `44ce859d5039dd8f17afd01de1aa5b829b4a0331`, especialmente `docs/engine-2d.md`, `engine/g2d/affine.c` e `tests/test_affine.c`. O contrato de bits e os parâmetros compartilhados da OAM são conferidos na documentação pública GBATEK: [DS LCD / OAM](https://archive.ph/Ws1cO). Nenhum código ou asset foi copiado.

## Campos OAM

A camada lê as 128 entradas OAM de 8 bytes:

- attr0 bit 8 habilita o modo affine;
- attr0 bit 9 desabilita um OBJ normal, mas em OBJ affine seleciona a caixa double-size;
- attr1 bits 0..8 continuam sendo a coordenada X de nove bits;
- attr1 bits 9..13 selecionam um dos 32 índices de matriz;
- em OBJ normal, attr1 bits 12/13 continuam sendo H-flip/V-flip;
- attr3 nos quatro slots OAM do grupo armazena PA, PB, PC e PD, respectivamente.

A matriz de índice `m` é lida dos campos attr3 das entradas `4*m`, `4*m+1`, `4*m+2` e `4*m+3`. Cada coeficiente é signed 8.8. Os parâmetros estão separados dos três atributos de cada sprite e são compartilhados pelo grupo de OAM.

## Inverse-map e double-size

Para cada pixel da caixa de saída, o renderer calcula a coordenada relativa ao centro do canvas e aplica a matriz inversa:

```text
dx = canvas_x - canvas_width / 2
dy = canvas_y - canvas_height / 2

source_x = floor((PA * dx + PB * dy) / 256) + source_width / 2
source_y = floor((PC * dx + PD * dy) / 256) + source_height / 2
```

A parte fracionária é descartada em direção a menos infinito, inclusive para coordenadas negativas. Amostras que caem fora da imagem original são transparentes.

Quando attr0 bit 9 seleciona double-size, a caixa de destino passa a ter duas vezes a largura e a altura originais. O centro de referência da imagem fonte não muda; a posição superior/esquerda da caixa expande pela metade das dimensões originais. A coordenada Y resultante continua respeitando o wrap de 8 bits da OAM. Sem double-size, a caixa de destino mantém o tamanho normal e as partes rotacionadas que ultrapassam seus limites são cortadas, como no hardware.

O acesso aos tiles reutiliza o caminho 4bpp/8bpp e os modos de endereçamento 1D/2D existentes. H/V flip só é aplicado para sprites não afins, porque os mesmos bits de attr1 selecionam a matriz quando affine está habilitado. O desempate por prioridade continua favorecendo o menor índice OAM quando duas sprites possuem a mesma prioridade.

## Verificação

Os testes sintéticos cobrem:

- decodificação do índice de matriz e do sinal double-size;
- leitura de PA/PB/PC/PD dos quatro slots attr3;
- matriz de quarto de volta e inverse-map em pixels conhecidos;
- caixa double-size preservando o centro do sprite;
- manutenção dos testes anteriores de posição, wrap Y, X assinado, flips, profundidade, tile mapping e prioridades.

Os testes usam somente uma OAM e tiles gerados na memória. Nenhum ROM, NCGR/NCLR, NARC ou recurso extraído de Pokémon Platinum é necessário.

## Limites atuais

O renderer recebe OAM e memória de tiles como buffers lineares fornecidos pelo chamador. Ainda não lê a VRAM real, mapeamento de bancos, parâmetros de hardware escritos pelo jogo ou a sincronização de affine slots com o display. Também continuam pendentes: OBJ semitransparente, janela OBJ, bitmap OBJ, mosaico, janelas WIN0/WIN1, composição completa de raster/efeitos e apresentação da tela. Portanto, esta etapa adiciona o caminho de transformação affine do OBJ, não o subsistema 2D completo.

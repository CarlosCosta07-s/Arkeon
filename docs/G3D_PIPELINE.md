# Pipeline 3D do Arkeon

## Escopo do primeiro núcleo

O núcleo `arkeon_renderer::g3d` mantém uma implementação própria em Rust para
matrizes fx32, transformação/projeção, clipping homogêneo, rasterização de
triângulos e teste de profundidade.

O renderer é independente da janela host: recebe vértices e dados de frame e
escreve em `G3dFrameBuffer`. O backend da janela pode apresentar o resultado
mais tarde, sem alterar a matemática do pipeline.

## Clipping homogêneo

`clip_triangle_homogeneous` recorta um triângulo nos seis planos:

- `-W <= X <= W`
- `-W <= Y <= W`
- `-W <= Z <= W`

O algoritmo é Sutherland–Hodgman. As distâncias são calculadas em i128 a
partir das coordenadas fx32; as interseções interpolam XYZW e RGBA. O retorno
é um polígono de 0 a 9 vértices em ordem de contorno, para triangulação como
fan antes da divisão por W e projeção.

A função não descarta vértices só porque um deles está atrás da câmera. Ela
recorta o polígono e mantém a parte que cruza o volume de visão. Um vértice
degenerado na origem homogênea pode chegar com W zero e será recusado pela
projeção.

## Rasterização

`G3dFrameBuffer` possui alvo RGBA8 e buffer de profundidade u32. O rasterizador
usa coordenadas Q4, interpolação barycêntrica de cor/profundidade e teste Z.
O bounding box é limitado ao framebuffer, evitando acessos fora do alvo.

## Testes

Os testes cobrem matrizes fx32, transformação e composição, centro da
projeção, clipping dos seis planos pelo caso de triângulo que cruza o limite,
interpolação dos atributos, rejeição de polígonos totalmente fora, preservação
de triângulos totalmente dentro, rasterização e oclusão por profundidade.

## Limites atuais

Os módulos `gx_fifo`, `gx_matrix` e `gx_vertex` formam agora uma cadeia de APIs puras: command words delimitadas são decodificadas; as matrizes e um subconjunto de comandos de vértice são executados; primitivas são montadas; e os triângulos podem ser recortados, projetados e rasterizados por cor em `G3dFrameBuffer`. Essa cadeia ainda recebe dados sintéticos/fornecidos pelo chamador e não está conectada à memória de registradores nem ao fluxo real de Platinum.

Continuam pendentes:

1. ingestão da FIFO/PIPE real e das portas indiretas de comando, conexão a MMIO/display lists, DMA e sincronização/timing;
2. integrar os ponteiros/flag de erro já calculados por gx_matrix ao GXSTAT guest; modelar matrix-stack busy, níveis e flags de FIFO;
3. POLYGON_ATTR, TEXIMAGE_PARAM, PLTT_BASE, materiais e comandos de luz;
4. transformação de normais, iluminação, fog, edge marking e translucência;
5. interpolação perspective-correct de UV e sampler/paletas DS;
6. culling real, viewport GX e polygon/vertex RAM com dupla bufferização;
7. NSBMD/NSBTX e recursos de modelos/texturas do Pokémon Platinum;
8. produção automática do framebuffer BG0 e ligação ao ciclo de apresentação.

O clipping e rasterizador aceitam triângulos produzidos pelo executor, mas a cadeia ainda não lê comandos diretamente da sessão guest, não recebe display lists reais e não é invocada automaticamente por SWAP_BUFFERS. Normais e UV são preservados nos vértices, porém ainda não participam da interpolação/saída.

## Referência de comportamento

O Eidos `engine/g3d/hw3d.c` e `docs/engine-3d.md` servem como referência
para o pipeline de hardware, a divisão entre comandos GX e rasterização e os
estágios ainda ausentes. O código Rust é uma implementação independente.

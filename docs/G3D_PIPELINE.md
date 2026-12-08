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

## Estado atual e trabalho pendente

Os módulos gx_fifo, gx_matrix e gx_vertex já cobrem a decodificação estrutural, o estado matricial, um subconjunto de comandos de vértice, as quatro topologias, clipping homogêneo e rasterização de cor/profundidade. Em paralelo, ds-services::geometry_fifo mantém o transporte MMIO direto/indireto, a Command FIFO de 256 entradas e o PIPE de quatro entradas. GuestMemorySession despacha GXFIFO, portas, GXSTAT e RAM_COUNT.

GxGeometryHostSession consome a fila por orçamento, agrega parâmetros, executa os comandos suportados e trata SWAP_BUFFERS com rasterização e troca de framebuffers de software. PlatinumFrameHostSession entrega o framebuffer frontal à composição 2D como BG0. PlatinumFrameCallbacks liga essa operação ao FrameDriver na ordem step -> VBlank/commit -> render, tanto para renderização headless quanto para submissão ao presenter.

O limite estrutural principal agora é a execução guest: o callback de step ainda é fornecido pelo host, pois o Arkeon não possui um processador ARM9/NitroMain executando o código do cartucho. Portanto, os comandos MMIO podem ser enfileirados e consumidos quando o chamador os produz, mas display lists reais de Platinum ainda não são geradas por uma CPU guest.

Continuam pendentes:

1. CPU ARM9 e caminho de boot/execução de NitroMain, com leitura/escrita de memória e MMIO integradas ao ciclo real do jogo;
2. display lists, DMA/NDMA, backpressure e temporização do barramento, além da entrega de IRQ21 ao dispatcher ARM9;
3. sincronização automática de todos os campos de estado matricial e consumo integral do reset W1C, além dos registradores de resultado de BOX/POS/VEC tests;
4. POLYGON_ATTR, TEXIMAGE_PARAM, PLTT_BASE, materiais, comandos de luz e transformação/normalização de normais;
5. iluminação, fog, edge marking, translucência e modos de culling/viewport;
6. interpolação perspective-correct de UV e sampler/paletas DS;
7. Polygon/Vertex RAM com dupla bufferização fiel ao hardware;
8. NSBMD/NSBTX e recursos de modelos/texturas do Pokémon Platinum, além do refinamento do renderer GPU.

O pipeline é funcional como uma cadeia host de subconjunto GX, mas ainda não é uma Geometry Engine completa nem um remaster jogável. Normais e UV são preservados nos vértices, porém ainda não alimentam iluminação ou amostragem de textura. SWAP_BUFFERS troca os framebuffers de software e não representa todos os efeitos/registradores físicos do DS.

## Referência de comportamento

O Eidos `engine/g3d/hw3d.c` e `docs/engine-3d.md` servem como referência
para o pipeline de hardware, a divisão entre comandos GX e rasterização e os
estágios ainda ausentes. O código Rust é uma implementação independente.

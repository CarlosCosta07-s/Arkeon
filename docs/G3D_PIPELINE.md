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

Os módulos `gx_fifo`, `gx_matrix` e `gx_vertex` executam uma cadeia de APIs de renderer: command words podem ser decodificadas, matrizes e um subconjunto de comandos de vértice podem ser executados e triângulos podem ser recortados/rasterizados por cor. Em paralelo, `ds-services::geometry_fifo` mantém o transporte MMIO direto/indireto e a FIFO/PIPE; `GuestMemorySession` despacha GXFIFO, portas indiretas, GXSTAT e RAM_COUNT para esse serviço. A ligação já alcança escritas reais no mapa de memória ARM9, mas o consumidor host ainda não drena a fila nem executa os comandos recebidos.

Continuam pendentes:

1. consumidor host que drene o PIPE, monte comandos completos e encaminhe-os a gx_matrix/gx_vertex; integrar depois display lists, DMA/NDMA, backpressure e timing de barramento;
2. sincronizar automaticamente os ponteiros/flag do executor matricial com GXSTAT; consumir o pedido W1C de reset das pilhas; conectar IRQ21 ao dispatcher ARM9;
3. POLYGON_ATTR, TEXIMAGE_PARAM, PLTT_BASE, materiais e comandos de luz;
4. transformação de normais, iluminação, fog, edge marking e translucência;
5. interpolação perspective-correct de UV e sampler/paletas DS;
6. culling real, viewport GX e polygon/vertex RAM com dupla bufferização;
7. NSBMD/NSBTX e recursos de modelos/texturas do Pokémon Platinum;
8. produção automática do framebuffer BG0 e ligação ao ciclo de apresentação.

A sessão guest já recebe escritas nos registradores de comando, mas não existe ainda um consumidor que retire suas entradas e as envie ao executor; por isso, o pipeline não processa display lists reais e SWAP_BUFFERS ainda não aciona automaticamente a rasterização. Normais e UV são preservados nos vértices, porém ainda não participam da interpolação/saída.

## Referência de comportamento

O Eidos `engine/g3d/hw3d.c` e `docs/engine-3d.md` servem como referência
para o pipeline de hardware, a divisão entre comandos GX e rasterização e os
estágios ainda ausentes. O código Rust é uma implementação independente.

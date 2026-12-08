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

A primeira leitura dos comandos GX e um subconjunto matricial já existem,
mas ainda não estão conectados à memória de registradores nem ao fluxo real
de Platinum. Continuam pendentes:

1. ingestão da FIFO/PIPE real, display lists, MMIO, DMA e sincronização/timing;
2. pilhas de matrizes, ponteiros, STORE/RESTORE, limites e flags GXSTAT;
3. comandos VTX, BEGIN/END, atributos, primitivas, culling e regras de winding;
4. clipping/triangulação integrado ao caminho de vértices GX;
5. coordenadas de textura, interpolação perspective-correct e sampler DS;
6. materiais, iluminação, fog, edge marking, alpha/depth/translucency e
   clear-image/depth behavior;
7. NSBMD/NSBTX e recursos de modelos/texturas do Pokémon Platinum;
8. produção automática do framebuffer BG0, display capture e backend GPU/host.

O decodificador e o executor matricial continuam sendo APIs puras isoladas.
Ainda não leem comandos diretamente da sessão guest, não recebem display lists
reais e não alimentam automaticamente G3dFrameBuffer. O clipping permanece
como primitiva reutilizável, sem estar ligado à geometria de Platinum.

## Referência de comportamento

O Eidos `engine/g3d/hw3d.c` e `docs/engine-3d.md` servem como referência
para o pipeline de hardware, a divisão entre comandos GX e rasterização e os
estágios ainda ausentes. O código Rust é uma implementação independente.

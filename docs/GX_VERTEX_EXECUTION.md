# Execução de vértices GX

O módulo `arkeon_renderer::gx_vertex` executa um subconjunto dos comandos de atributos e posição da Geometry Engine DS. Ele consome `GxCommand` do decodificador FIFO, mantém o último vértice e produz triângulos clip-space com as matrizes mantidas por `gx_matrix`.

## Posições

| Comando | Formato de entrada | Conversão |
|---|---|---|
| `VTX_16` | X/Y/Z signed 16-bit, 12 bits fracionários | preserva FX12 |
| `VTX_10` | X/Y/Z signed 10-bit, 6 bits fracionários | desloca 6 bits para FX12 |
| `VTX_XY` | X/Y signed 16-bit FX12 | preserva Z anterior |
| `VTX_XZ` | X/Z signed 16-bit FX12 | preserva Y anterior |
| `VTX_YZ` | Y/Z signed 16-bit FX12 | preserva X anterior |
| `VTX_DIFF` | três deltas signed de 10 bits | sign-extends diretamente para FX12 (sem shift); alcance efetivo de aproximadamente ±0,125 |

Os três comandos parciais e `VTX_DIFF` reusam o último vértice. Os três campos de `VTX_DIFF` são sign-extended diretamente para o registrador de posição FX12; não há shift adicional, e cada delta fica no intervalo aproximado de ±0,125. Os novos valores são validados antes de alterar a posição armazenada. Coordenadas fora do intervalo signed de 16 bits são rejeitadas.

Cada comando VTX emite um vértice. Comandos `COLOR`, `NORMAL` e `TEXCOORD` atualizam os atributos correntes, que permanecem entre vértices. A cor RGB555 é expandida para RGBA8 com alpha opaco nesta etapa; a normal permanece como três valores signed de 10 bits e UV como dois valores signed 12.4. A normal ainda não passa pela matriz direcional, nem é usada em iluminação.

## Primitivas

`BEGIN_VTXS` seleciona uma das quatro formas:

| Valor | Primitiva | Conversão para triângulos |
|---:|---|---|
| 0 | Triângulos separados | grupos de três vértices |
| 1 | Quads separados | cada quad é dividido em dois triângulos |
| 2 | Triangle strip | alterna o winding em cada novo triângulo |
| 3 | Quad strip | cada novo par completa um quad |

`END_VTXS` é tratado como no-op, conforme o comportamento do DS real. `SWAP_BUFFERS` fecha a lista atual no estado de software; a troca real de buffers do hardware ainda não está implementada.

## Transformação, clipping e rasterização

Ao emitir cada vértice, o executor aplica primeiro a matriz de posição e depois a matriz de projeção, preservando XYZW por meio de `transform_homogeneous`. O resultado fica em clip-space.

`rasterize_into` percorre os triângulos acumulados, faz clipping homogêneo contra os seis planos, projeta os polígonos resultantes para o tamanho do alvo, triangula polígonos recortados em leque e usa `G3dFrameBuffer::draw_triangle` para interpolar cor/profundidade e testar Z. O framebuffer não é limpo automaticamente; o chamador controla clear e ordem da cena.

O clipping e o rasterizer atuais só recebem posição e cor. Normais e UV não são interpolados depois do clipping, portanto não há ainda texturização nem iluminação correta do DS. O rasterizer também ainda não aplica culling baseado em `POLYGON_ATTR`.

## Testes

A suíte cobre:

- coordenadas FX12 e signed extension;
- conversão VTX10 e VTX_DIFF, incluindo o intervalo FX12 reduzido do delta;
- atualização parcial e persistência dos atributos;
- modos de primitivas e alternância de winding;
- no-op de END_VTXS;
- rejeição de vértices fora de lista e overflow;
- decodificação e execução de uma lista compactada;
- clipping, projeção e rasterização de uma face colorida;
- descarte de triângulos totalmente fora do volume de clip.

## Limites de integração com o jogo

O módulo recebe command words já organizadas. Ainda não lê escritas nos registradores MMIO, FIFO/PIPE real, DMA, display lists de NSBMD/Platinum, nem implementa backpressure/timing. `SWAP_BUFFERS` não aciona o pipeline de buffers físico e o framebuffer resultante ainda precisa ser passado explicitamente à API de apresentação BG0 3D do host.

Permanecem pendentes: execução de `POLYGON_ATTR`, TEXIMAGE_PARAM/PLTT_BASE, materiais e luzes, matriz direcional para normais, interpolação perspective-correct de UV, sampler/paletas DS, culling, polygon/vertex RAM, translucência e sincronização de frame. Este incremento é uma etapa inicial de software GX, não a emulação completa da Geometry Engine nem um remaster jogável.

## Referências

- [ndsdoc — Vertex and Polygon Commands](https://ndsdoc.gbadev.net/3d_vertex_polygon_commands.html)
- [ndsdoc — Geometry Engine](https://ndsdoc.gbadev.net/3d_geometry_engine.html)
- [GBATEK — Vertex Commands and Geometry Engine](https://archive.ph/Ws1cO)

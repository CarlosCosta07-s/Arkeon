# Decodificador do FIFO GX

O \`arkeon_renderer::gx_fifo\` implementa a primeira camada de ingestão dos comandos da Geometry Engine do Nintendo DS. Ele converte a sequência de command words e palavras de parâmetro em \`GxCommand\` tipados por opcode, preservando os valores originais e validando os limites antes de expor a saída.

## Formato de entrada

Cada command word contém até quatro bytes de opcode, do byte menos significativo para o mais significativo. Depois da command word vêm todas as palavras de parâmetro dos comandos presentes nela, na ordem dos slots. Só então começa a próxima command word. Um byte zero encerra os slots usados da command word; não pode existir um opcode não nulo depois desse preenchimento. No FIFO direto, quando o último opcode da command word não consome parâmetros, o hardware exige uma palavra de dados dummy igual a zero antes da próxima command word. O decoder reconhece e consome essa palavra, e rejeita a sequência quando ela falta.

\`decode_gx_command_stream\` recebe essa sequência já limitada aos dados do FIFO. Não recebe o cabeçalho opcional de tamanho de uma display list. A camada que lê uma display list deverá validar esse cabeçalho e entregar somente a faixa de palavras declarada.

OpCodes indefinidos são representados como NOP e consomem zero parâmetros, preservando o byte original em \`GxCommand::raw_opcode\`. Uma sequência truncada ou com slot vazio interno retorna erro; nenhum comando parcial é devolvido.

## Largura dos comandos suportados

| Opcode | Comando | Palavras de parâmetro |
|---|---|---:|
| \`0x10–0x15\` | Modo, pilha, identidade | 0–1 |
| \`0x16, 0x18\` | Load/Multiply 4×4 | 16 |
| \`0x17, 0x19\` | Load/Multiply 4×3 | 12 |
| \`0x1A\` | Multiply 3×3 | 9 |
| \`0x1B–0x1C\` | Scale/Translate | 3 |
| \`0x20–0x22\` | Cor, normal e coordenadas UV | 1 |
| \`0x23\` | Vertex 16-bit | 2 |
| \`0x24–0x2B\` | Posições e atributos de vértice/polígono/textura | 1 |
| \`0x30–0x33\` | Materiais e luzes | 1 |
| \`0x34\` | Shininess table | 32 |
| \`0x40–0x41\` | Início/fim de lista de vértices | 0–1 |
| \`0x50, 0x60\` | Swap buffers e viewport | 1 |
| \`0x70–0x72\` | Box, position e vector tests | 1–3 |

A quantidade de palavras é validada por opcode, não inferida dos dados seguintes. Entre os casos mais importantes para geometrias: \`VTX_16\` consome duas palavras; \`BEGIN_VTXS\`, uma; \`END_VTXS\`, nenhuma; \`BOX_TEST\`, três; \`POS_TEST\`, duas; e \`VEC_TEST\`, uma.

## Testes

A cobertura sintética verifica:

- quatro comandos compactados em uma única command word, incluindo \`BEGIN_VTXS\` + três \`VTX_16\`;
- parâmetros de matrizes de tamanhos distintos antes da leitura da command word seguinte;
- todos os comprimentos registrados na tabela de comandos;
- rejeição de slots vazios internos, parâmetros truncados e ausência da palavra dummy zero;
- tratamento de opcode desconhecido como NOP sem perder o byte original;
- command words totalmente vazias.

## Limites atuais

Este incremento é somente um decodificador estrutural. Ele ainda não reproduz o estado de FIFO/PIPE, fila de 256 entradas, latência/sincronização, execução dos comandos, pilhas de matrizes, transformação de vértices, topologia, materiais, iluminação, texturas, rasterização ou SWAP_BUFFERS. A saída ainda não alimenta \`G3dFrameBuffer\` automaticamente e não está ligada aos registradores GX escritos por Platinum.

O próximo passo é um executor incremental com estado próprio da Geometry Engine: começar pelos comandos de matriz e posição de vértice, testar os resultados em fixtures independentes e só então triangular/recortar/rasterizar. Texturas e luzes continuam como capacidades separadas, sem serem simuladas por cores arbitrárias.

## Referências técnicas

- [ndsdoc — 3D Geometry Engine / FIFO](https://ndsdoc.gbadev.net/3d_geometry_engine.html)
- [ndsdoc — Matrix Commands](https://ndsdoc.gbadev.net/3d_matrix_commands.html)
- [ndsdoc — Vertex and Polygon Commands](https://ndsdoc.gbadev.net/3d_vertex_polygon_commands.html)
- [ndsdoc — Vital Commands](https://ndsdoc.gbadev.net/3d_vital_commands.html)
- [ndsdoc — Test Commands](https://ndsdoc.gbadev.net/3d_test_commands.html)
- [GBATEK — GBA/NDS Technical Info](https://archive.ph/Ws1cO)

As referências descrevem o hardware e os formatos do fluxo. A implementação do Arkeon é própria; nenhum código ou asset do Eidos foi copiado.

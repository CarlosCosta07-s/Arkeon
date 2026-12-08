# Execução matricial GX

O módulo arkeon_renderer::gx_matrix consome comandos já decodificados por gx_fifo e aplica a primeira parte das operações matriciais da Geometry Engine.

## Modos

| Valor | Estado atualizado |
|---:|---|
| 0 | Projeção |
| 1 | Posição |
| 2 | Posição e direcional |
| 3 | Coordenadas de textura |

O modo 2 atualiza a matriz de posição e a matriz direcional ao mesmo tempo. A exceção já modelada é SCALE, que modifica somente a matriz de posição. As operações matriciais comuns do modo 1 modificam apenas posição. Os comandos de pilha têm uma exceção própria: no hardware, PUSH/POP/STORE/RESTORE sincronizam as matrizes de posição e direcional mesmo no modo 1; essa execução ainda está pendente.

## Convenção e ordem

O GX fornece valores de matriz em linhas, na convenção de vetores-linha. O Arkeon mantém seu núcleo G3D com vetores-coluna. Por isso, cada carga de 4×4, 4×3 ou 3×3 é transposta ao entrar no estado do Arkeon.

O hardware documenta a atualização como C = M × C. Depois da transposição, a forma equivalente para o núcleo por vetores-coluna é Cᵀ = Cᵀ × Mᵀ; o executor usa, portanto, a multiplicação da matriz corrente pelo operando transposto.

A forma GX 4×3 é preenchida sem alterar W e a forma 3×3 preserva a componente homogênea. A translação usa a mesma convenção depois da transposição, ficando na última coluna do estado interno do Arkeon.

## Implementado nesta etapa

- seleção de matriz pelos quatro modos;
- identidade;
- carga 4×4 e 4×3;
- multiplicação 4×4, 4×3 e 3×3;
- escala e translação;
- atualização de posição/direcional segundo os modos e a exceção de SCALE;
- validação explícita do número de parâmetros;
- erros de overflow herdados das operações fx32;
- testes para transposição, ordem de produto, modos e matrizes homogêneas.

## Não implementado

PUSH/POP/STORE/RESTORE ainda retornam erro explícito. Os ponteiros, profundidades, áreas válidas, endereçamento de STORE/RESTORE, espelhamento, flags de overflow e compartilhamento do ponteiro posição/direcional ainda precisam de um modelo próprio. O estado de pilha não deve ser substituído por um Vec com limites inventados.

O executor também não interpreta VTX, BEGIN/END, atributos de polígono, cores, normais, iluminação, textura, viewport ou SWAP_BUFFERS. Não processa FIFO/PIPE com temporização e não recebe diretamente escritas de MMIO ou display lists de Platinum. Ainda não produz vértices nem G3dFrameBuffer.

## Referências

- ndsdoc — Matrix Commands: https://ndsdoc.gbadev.net/3d_matrix_commands.html
- ndsdoc — Geometry Engine: https://ndsdoc.gbadev.net/3d_geometry_engine.html
- GBATEK — Matrix load/multiply e convenção do DS: https://archive.ph/Ws1cO

A implementação é código próprio do Arkeon. Essas referências são usadas para o contrato de hardware, não como fonte para copiar código.

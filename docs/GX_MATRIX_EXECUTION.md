# Execução matricial GX

O módulo arkeon_renderer::gx_matrix consome comandos já decodificados por gx_fifo e aplica a primeira parte das operações matriciais da Geometry Engine.

## Modos

| Valor | Estado atualizado |
|---:|---|
| 0 | Projeção |
| 1 | Posição |
| 2 | Posição e direcional |
| 3 | Coordenadas de textura |

O modo 2 atualiza a matriz de posição e a matriz direcional ao mesmo tempo. A exceção já modelada é SCALE, que modifica somente a matriz de posição. As operações matriciais comuns do modo 1 modificam apenas posição. Os comandos de pilha têm uma exceção própria: PUSH/POP/STORE/RESTORE salvam e restauram posição e direcional em conjunto, inclusive quando MTX_MODE=1; esse comportamento está implementado.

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
- pilhas de projeção e textura com um slot e pilhas de posição/direcional compartilhadas com 32 slots;
- PUSH, POP, STORE e RESTORE, incluindo POP com parâmetro signed de seis bits e endereçamento STORE/RESTORE de cinco bits;
- sincronização de posição/direcional nas operações de pilha, inclusive no modo 1;
- flag sticky de overflow/underflow e acesso mascarado ao slot mesmo após sinalizar erro;
- leitura parcial de GXSTAT por gx_status_bits(): ponteiro posição/direcional, ponteiro de projeção e flag de erro;
- validação explícita do número de parâmetros;
- erros de overflow herdados das operações fx32;
- testes para transposição, ordem de produto, modos, matrizes homogêneas, profundidades, ponteiros, pop assinado, slots e flag de erro.

## Não implementado

A API gx_status_bits() expõe somente os campos já modelados: bits 8–12 (ponteiro posição/direcional), bit 13 (ponteiro de projeção) e bit 15 (erro sticky). Ela não fornece matrix-stack busy (bit 14), nível/limiar da FIFO, FIFO-empty, nem general-busy; tampouco está ligada ao registrador guest 0x04000600. O ponteiro da pilha de textura é mantido internamente, mas não possui campo próprio em GXSTAT. O estado de stack ainda vive no executor matricial chamado pelo host, não no espaço MMIO da sessão.

O executor também não interpreta atributos de polígono, cores, normais, iluminação, textura, viewport ou SWAP_BUFFERS. O decodificador ainda recebe command words fornecidas pelo chamador: não existe FIFO/PIPE com temporização, captura das portas diretas/indiretas, DMA ou ingestão automática de display lists de Platinum. A execução de vértices e a rasterização por cor estão no módulo gx_vertex, mas ainda não são acionadas por esse fluxo guest.

## Referências

- ndsdoc — Matrix Commands: https://ndsdoc.gbadev.net/3d_matrix_commands.html
- ndsdoc — Geometry Engine: https://ndsdoc.gbadev.net/3d_geometry_engine.html
- GBATEK — Matrix load/multiply e convenção do DS: https://archive.ph/Ws1cO

A implementação é código próprio do Arkeon. Essas referências são usadas para o contrato de hardware, não como fonte para copiar código.

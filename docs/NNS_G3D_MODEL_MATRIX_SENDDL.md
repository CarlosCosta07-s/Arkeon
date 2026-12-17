# NNS G3D: matrizes de modelo e SendDL

**Data:** 17/12/2026  
**Escopo:** adaptador host NitroSystem de Platinum; primeira implementação síncrona; ainda não é prova de primeiro boot.

## Estado implementado

O adaptador `crates/pokeplatinum/src/nns_g3d_global.c` mantém agora a transformação SRT base do modelo:

- rotação 3×3 em `fx32`, row-major;
- translação `VecFx32`;
- escala `VecFx32`;
- inicialização e reset com identidade;
- setters NNS `NNS_G3dGlbSetBaseRot/Trans/Scale`;
- snapshot C/Rust por `Arkeon_NNS_G3dGlbGetBaseState`.

Os três modos de flush não são aliases:

| API | Pilha de projeção | Pilha de posição/vetor |
|---|---|---|
| `NNS_G3dGlbFlushP` | P | view da câmera seguida da SRT base |
| `NNS_G3dGlbFlushVP` | V×P | SRT base |
| `NNS_G3dGlbFlushWVP` | W×V×P | identidade |

A composição SRT usa a ordem de operações GX R, S, T; com a semântica de multiplicação da Geometry Engine examinada no Eidos, a matriz base resultante é T×S×R. A matriz W×V×P é calculada em `fx32` com acumulação intermediária de 64 bits e redução para 20.12.

## SendDL síncrono

`NNS_G3dGeSendDL` percorre o formato de display list GX: cada palavra de comando contém até quatro opcodes compactados e os parâmetros correspondentes seguem em palavras de 32 bits, em ordem. A aridade de cada opcode é validada contra a tabela DS GX usada pelo parser.

O processamento tem duas passagens:

1. validar o fluxo inteiro antes de emitir o primeiro comando;
2. decodificar little-endian e encaminhar comandos, na ordem original, pelo mesmo sink de `NNS_G3dGeBufferOP_N`.

Slots vazios são permitidos somente no fim de cada command word; um opcode não vazio depois de um slot vazio é rejeitado, em conformidade com o parser de FIFO direta de `DsGeometryFifo`. Um fluxo não alinhado, nulo com tamanho diferente de zero, excessivamente grande, truncado ou com opcode reservado também é rejeitado sem emissão parcial durante a validação. Se o sink falhar durante a segunda passagem, comandos anteriores já encaminhados não podem ser desfeitos; o contador de falhas é incrementado.

Este backend é deliberadamente síncrono: `NNS_G3dGeIsSendDLBusy` retorna falso, `NNS_G3dGeWaitSendDL` chama a barreira NNS e `NNS_G3dGeIsImmOK` só retorna verdadeiro quando há um sink de sessão instalado. Não existe DMA real, buffer NNS adiado nem sobreposição entre CPU e DMA nesta etapa.

## Fronteira de memória

O parâmetro `source` deve ser um ponteiro host válido para os bytes da display list. O adaptador **não** converte nem dereferencia um endereço guest numérico como se fosse ponteiro de processo. Quando o callsite original recebe um endereço guest, a camada de integração precisa resolvê-lo por meio da `GuestMemorySession` e então passar o slice/ponteiro host validado ao adaptador. A resolução de endereço guest e a semântica de DMA permanecem pendentes para o fechamento completo dos callsites originais.

## Testes adicionados

`Arkeon_Pokeplatinum_NnsG3dMatrixSendDlProbe`, exercitado por Rust em `camera_abi_tests.rs`, usa apenas dados sintéticos e um sink de captura. Verifica:

- round-trip dos campos SRT;
- opcodes, aridades, parâmetros e ordem para FlushP;
- caminho VP com SRT separado;
- diferença entre a matriz de projeção VP e WVP com SRT não identidade;
- oito comandos de uma display list compactada e sua ordem;
- rejeição de display list truncada antes de qualquer emissão;
- estados Busy/ImmOK e a barreira síncrona.

O probe troca temporariamente o callback e restaura o sink anterior no bloco de cleanup, inclusive em falhas de asserção. Isso evita contaminar o callback global usado pelo runtime.

## O que ainda bloqueia game_opening e o primeiro boot

Esta etapa fecha somente a primeira camada de matrizes globais e transporte CPU de display list. Ainda é necessário:

1. executar o build/testes Linux e Windows e confirmar ABI C/Rust e Clippy;
2. ligar o sink ao ciclo de vida da sessão persistente, garantindo instalação e remoção no teardown;
3. resolver endereços guest dos buffers enviados pelo código original e testar display lists provenientes de NSBMD real, não apenas fixtures sintéticas;
4. confrontar a composição das matrizes com chamadas/cenas originais do Platinum;
5. fechar o restante da closure de serviços, símbolos transitivos e reset do overlay 77;
6. somente então registrar, carregar, executar e descarregar `game_opening` e tentar o primeiro boot visual.

Compilar as fontes do overlay, passar probes sintéticos ou enviar comandos GX sintéticos não prova que o overlay inicia nem que um frame real do jogo foi produzido.

## Referências técnicas

- `Project-Holon/eidos`, revisão consultada `c2624cf264163c4746adf4f370f443485cc692a9`: parser GX, aridades de comandos e semântica da pilha de matrizes.
- `pret/pokeplatinum`, revisão upstream fixada no projeto `79f40c44924565dc1e88a498db9728f633dabe01): contratos e callsites originais NitroSystem/NitroSDK.
- Implementação Arkeon: `crates/pokeplatinum/src/nns_g3d_global.c`, `nns_g3d_global.rs`, `shims/nnsys.h` e os probes C/Rust de câmera/G3D.

A implementação upstream mantém seus créditos e licenças; este adaptador host é código de integração do Arkeon.

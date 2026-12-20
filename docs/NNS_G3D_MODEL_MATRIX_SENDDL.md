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

A composição SRT segue a convenção row-vector do Nitro/Eidos: a matriz local é S×R×T. Como a Geometry Engine pré-multiplica cada comando, o flush envia T, depois R, depois S, produzindo S×R×T. A matriz W×V×P é calculada em `fx32` com acumulação intermediária de 64 bits e redução para 20.12.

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


## Ligação com o caminho real de game_opening

A revisão de pret/pokeplatinum confirma que a função de desenho usada pelo overlay segue esta ordem:

`Easy3D_DrawRenderObj` em `src/easy3d.c` chama `NNS_G3dGlbSetBaseTrans`, `NNS_G3dGlbSetBaseRot`, `NNS_G3dGlbSetBaseScale`, `NNS_G3dGlbFlush` e, por fim, `NNS_G3dDraw(renderObj)`. Como `NNS_G3dGlbFlush` do Arkeon delega para `FlushP`, a implementação SRT desta etapa cobre diretamente o prefixo usado por esse caminho original.

O overlay 77 carrega os recursos de abertura de `/demo/title/op_demo.narc`: modelos nos membros 100–101, 103–108 e 110–111; texturas nos membros 102, 109 e 112. Os membros foram identificados no ROM de Platinum fornecido para esta tarefa e não foram copiados para o repositório.

**O próximo bloqueio não é outro setter de matriz.** A sequência original exige que `NNS_G3dDraw` percorra o `NNSG3dRenderObj`, o conjunto de modelos, a árvore de nós, os vínculos de material/shape e então encaminhe as display lists. O Arkeon já incorpora o parser NSBMD/NSBTX do Eidos (`third_party/eidos/engine/g3d/nsbmd.c`) e uma ponte Rust/VFS (`crates/renderer/src/eidos_native.rs`, `crates/platform-host/src/eidos_model_host.rs`), mas isso é um caminho de cena/renderização host, não uma implementação automática do ABI de `NNSG3dRenderObj` ou de `NNS_G3dDraw`. A busca no código atual não encontrou esses entry points NNS prontos para os callsites compilados.

A próxima subetapa precisa escolher e implementar uma ponte explícita: compatibilidade de ABI NNS para criação/desenho de RenderObj usando o parser Eidos, ou uma ligação controlada para o pipeline GX existente que percorra os metadados do NSBMD e envie as shapes pela rota `SendDL`. Em ambos os casos, deve respeitar o VFS, o lifecycle dos recursos, o estado de materiais/texturas e a hierarquia dos nós. Até isso existir e ser validado com os membros reais do NARC, `game_opening` não deve ser registrado nem executado.


## Primeira ponte NNS de modelo — adaptação Eidos (17/12/2026)

Foi adicionada uma ponte inicial entre os callsites NNS originais de Platinum e o parser NSBMD do Eidos:

- `NNS_G3dGetMdlSet` identifica e devolve o bloco MDL0 original dentro do recurso recebido, preservando o dicionário que o código Platinum consulta.
- `NNS_G3dGetMdlByIdx` resolve o único modelo do recurso. O overlay de abertura verifica explicitamente que cada membro carregado contém exatamente um modelo; índices diferentes de zero ou conjuntos com mais modelos são recusados.
- `NNS_G3dRenderObjInit` inicializa o adaptador host transitório `NNSG3dRenderObj`, com `resMdl` apontando para o modelo registrado.
- `NNS_G3dDraw` percorre as ocorrências shape/node na ordem do render-command stream do Eidos, obtém a matriz world do node, faz push/multiply/pop da pilha GX e envia a display list original pelo `NNS_G3dGeSendDL`.
- O parser agora conserva o offset/tamanho exatos do stream GX validado de cada shape dentro do seu buffer NSBMD próprio. A API de acesso verifica novamente os limites antes de devolver o span.
- Sidecars Eidos são associados ao ponteiro do recurso original e liberados pelo observer de `Heap_Free`; o reset de máquina também os descarta.

O adaptador `NNSG3dRenderObj` atual é uma estrutura transitória **host-side** recompilada junto com o código original. Não é declarado como layout NitroSystem ARM9 nem pode ser usado em SaveTable ou dados persistidos. O modelo `NNSG3dResMdl` também é um handle host opaco; o dicionário MDL0 retornado por `GetMdlSet`, por outro lado, aponta para o bloco de recurso original.

### Limites ainda abertos

Esta etapa ainda não equivale à renderização completa de game_opening. Permanecem pendentes:

1. vínculo de material/shape (SBC) e compatibilidade exata de todos os recursos do MDL0;
2. upload e associação das texturas TEX0, paletas e chaves GFD/VRAM;
3. aplicação funcional das flags `NNS_G3dMdlUseGlb*`, alpha/polygon ID e estados de material por modelo;
4. validação da ordem das matrizes de node com modelos reais do NARC e comparação com a cena original;
5. suporte a outros padrões de coleção/model-set, animações e recursos multi-modelo fora da precondição confirmada pelo overlay 77;
6. validação no Windows/Android depois que o C NNS adapter estiver compilado em todos os alvos.

O probe novo usa apenas um cabeçalho NSBMD deliberadamente inválido para verificar rejeição segura, `RenderObj` nulo e ausência de sidecars órfãos. Ele **não** é um teste de renderização real de modelo. Até validar os membros reais 100–101, 103–108 e 110–111 e fechar as texturas 102, 109 e 112 de `/demo/title/op_demo.narc`, o overlay 77 permanece sem registro/execução e não há primeiro boot visual.


## Transporte de textura e paleta NNS (18/12/2026)

A camada host agora expõe as chamadas síncronas `GX_BeginLoadTex`, `GX_LoadTex`, `GX_EndLoadTex` e seus equivalentes de paleta. Como a sessão mantém backing físico compartilhado entre bancos e vistas de motor, o host copia diretamente para a vista 3D já mapeada; não simula DMA nem remapeia bancos para LCDC durante a transferência.

Foram implementados em `crates/pokeplatinum/src/nns_g3d_model.c`:

- `NNS_G3dTexLoad`: carrega a região de textura normal e, para TEX4x4, também a região auxiliar de índices no segundo destino calculado pela regra Nitro;
- `NNS_G3dPlttLoad`: carrega a região de paleta no endereço obtido da chave GFD;
- ambas validam o tamanho do bloco TEX0, offsets/tamanhos de origem e o mapeamento integral da região de destino antes da cópia;
- as flags de recurso carregado só são marcadas após a validação da transferência.

O teste integrado em `crates/engine/src/gx_vram_ffi.rs` vincula uma sessão ARM9, mapeia A/B como textura e E/G como paleta, chama os entry points C NNS e verifica os bytes gravados nos offsets normal, TEX4x4, índice auxiliar e paleta. Também cobre offsets de origem inválidos e confirma que não há gravação nem flag de carregamento nesses casos.

### Limite desta entrega

O transporte dos bytes agora existe, mas isto **não** completa `NNS_G3dResDefaultSetup` nem a associação visual do modelo. Continuam pendentes:

1. alocação/liberação GFD real por sessão para produzir `NNSGfdTexKey` e `NNSGfdPlttKey` sem colisões;
2. `NNS_G3dBindMdlTex` / `NNS_G3dBindMdlPltt`, vínculo SBC material/shape, chaves de textura/paleta e magnificação UV;
3. emissão de estado de material, iluminação, alpha e polygon ID antes de cada shape;
4. validação com os BMD0/BTX0 reais de `/demo/title/op_demo.narc` e só então registro/execução do overlay 77.

Os offsets e a remapagem TEX4x4 foram confrontados com os callsites e corpos NitroSystem reconstruídos em Aletheia e com as estruturas NNS usadas por Platinum. A transferência host permanece síncrona; não representa o pipeline GX completo nem prova primeiro boot.


## Integração de materiais, GFD e setup de recursos (17/12/2026)

Esta atualização substitui os limites de material/VRAM descritos nas seções anteriores. O adaptador agora implementa a sequência usada pelo Easy3D de Platinum para recursos BMD0/BTX0:

1. NNS_G3dGetTex localiza o bloco TEX0 pela tabela de offsets do contêiner Nitro, sem procurar tags arbitrariamente no payload.
2. NNS_G3dResDefaultSetup obtém os tamanhos normal, TEX4x4 e paleta, aloca chaves GFD na VRAM mapeada da sessão, grava as chaves nos campos NNS, executa os uploads e associa os dicionários do modelo aos dicionários de textura/paleta.
3. Em caso de falha de alocação, upload ou binding, as chaves obtidas nessa chamada são liberadas e os campos de recurso carregado são limpos. Chamadas repetidas reaproveitam recursos totalmente carregados em vez de alocar novamente.

A alocação GFD foi movida para GfdVramAllocator, propriedade de cada GuestMemorySession. As chaves mantêm o packing Nitro; o caminho comprimido reserva também a região de índices TEX4x4 no endereço remapeado. As rotinas de liberação rejeitam chaves desconhecidas e a verificação de mapeamento exige que toda a extensão esteja conectada a bancos VRAM ativos. Isto implementa o subconjunto de alocação necessário ao caminho de abertura; não é ainda a implementação integral de todos os modos e heaps do gerenciador GFD original.

### Binding de material e estado GX

NNS_G3dBindMdlTex, NNS_G3dBindMdlPltt e NNS_G3dBindMdlSet agora percorrem as listas de vínculo do material e resolvem os nomes nos dicionários TEX0 e de paleta. Os campos texImageParam, escala S/T e texPlttBase são atualizados nos NNSG3dResMatData originais. Os cabeçalhos e offsets dos dicionários são validados antes de qualquer registro ser alterado.

As chamadas NNS_G3dMdlUseGlbDiff/Amb/Spec/Emi, NNS_G3dMdlUseGlbLightEnableFlag, NNS_G3dMdlUseMdlAlpha e NNS_G3dMdlUseMdlPolygonID também alteram os flags/máscaras dos materiais reais. Antes da display list de cada shape, o adaptador combina os valores de material locais com os registradores globais de iluminação e POLYGON_ATTR, seguindo as máscaras Nitro. Materiais cujo alpha efetivo é zero são tratados como ocultos.

NNS_G3dDraw1Mat1Shp agora interpreta shapeIndex como índice direto de shape e materialIndex como índice de material. sendMaterial controla a emissão do pacote de estado; o helper não confunde o índice de shape com a lista de draws do parser.

### Verificações e dados de abertura

Foram acrescentados probes para:
- chaves GFD normais, comprimidas e de paleta, com liberação e rejeição de double-free;
- binding sintético de textura/paleta e atualização dos campos de material;
- flags globais/local de material e máscara de atributos;
- NNS_G3dResDefaultSetup sobre um BTX0/TEX0 sintético, verificando os bytes no snapshot da VRAM da sessão;
- transferência normal, TEX4x4, índices auxiliares e paleta com cobertura de regiões mapeadas/não mapeadas.

Além disso, a análise do /demo/title/op_demo.narc do ROM fornecido confirmou correspondência por nome entre as listas TexToMat/PlttToMat de todos os modelos de abertura e os respectivos conjuntos de textura: modelos 100–101 com BTX0 102; modelos 103–108 com BTX0 109; modelos 110–111 com BTX0 112. Isso confirma a compatibilidade dos nomes nos recursos examinados, mas ainda não prova um frame visual do jogo.

### O que permanece antes do primeiro boot visual

- A execução completa do SBC ainda não está fechada: callbacks, comandos de material, hierarquia de nós, seleção de shape e display lists estão conectados, mas faltam a paridade de todos os comandos SBC, animações e estados especiais.
- As flags globais de material/atributo já são aplicadas, mas a composição completa de iluminação, toon/highlight, fog, transparência, culling e modos especiais precisa ser confrontada com cenas reais.
- O pipeline GX host ainda usa transporte síncrono. Não reproduz DMA assíncrono do hardware nem sobreposição CPU/GX.
- A closure de serviços e símbolos transitivos do overlay 77 (game_opening), incluindo a inicialização da aplicação, deve ser concluída antes do registro/execução do overlay.
- A execução no PC e Android e a comparação de imagem do primeiro frame ainda não foram demonstradas por esta atualização.

O estado de CI deve ser consultado no workflow do commit mais recente; uma compilação ou suíte de probes aprovada não deve ser descrita como boot jogável.

## Correção do interpretador SBC (18/12/2026)

O parser Eidos agora lê o fluxo SBC na ordem Nitro: byte de comando primeiro, seguido dos argumentos. A antiga heurística que procurava pares de bytes e inferia opcode no segundo byte foi removida. O novo leitor valida o comprimento de cada comando e reconhece NODE, MAT, SHP, NODEDESC, BB, BBY, NODEMIX, CALLDL, POSSCALE, ENVMAP, PRJMAP, NOP e RET no enquadramento do fluxo.

Cada G3dModelDraw mantém separadamente shape, node e material ativos naquela ocorrência. O bridge Eidos exporta o material por draw; NNS_G3dDraw deixa de inferi-lo apenas do shape, evitando perda de material quando a mesma geometria é instanciada em contextos diferentes.

A leitura independente dos dez modelos BMD0 de /demo/title/op_demo.narc foi refeita com a ordem correta dos comandos. Foram encontradas 199 ocorrências SHP; todos os índices de shape, node e material estavam dentro dos limites declarados pelos modelos, sem opcode desconhecido no fluxo inspecionado. O probe determinístico do CI também alterna dois materiais e dois nós, verificando que as duas ocorrências preservam o material e a hierarquia corretos.

O interpretador ainda não executa todos os efeitos dos comandos SBC: em particular, cálculo de billboard BB/BBY, escala de posição POSSCALE, composição de NODEMIX/animação, callbacks CALLDL e mapeamento ambiental/projetivo ainda precisam ser executados no pipeline de renderização. A leitura e retenção dos metadados não equivalem à reprodução visual completa desses efeitos.


## Billboards BB e BBY no caminho de desenho (18/12/2026)

O adaptador de Platinum agora aplica os estados BB e BBY preservados por ocorrência SBC antes de enviar a matriz do nó à Geometry Engine:

- BB substitui a orientação do nó pelos eixos da câmera, mantendo posição e magnitudes de escala da hierarquia.
- BBY calcula a direção horizontal entre objeto e câmera, mantém o eixo vertical do mundo e usa o eixo traseiro da câmera como fallback quando a direção horizontal fica degenerada.
- Os eixos da câmera são convertidos pelo inverso da transformação base global S*R*T. A orientação final continua correta quando a cena usa rotação, escala não uniforme e translação globais.
- Matrizes e vetores permanecem em fx32 20.12; não há ponto flutuante. Hierarquias espelhadas preservam o sinal do determinante e uma transformação base singular é rejeitada sem emitir a display list.

O probe C/Rust cobre BB, BBY, preservação de escala/translação, base SRT rotacionada/não uniforme e rejeição de base singular. Isso fecha a aplicação dos dois efeitos SBC no adaptador de modelo, mas **não comprova uma captura visual real do overlay 77**. NODEMIX, animações, callbacks CALLDL, ENVMAP/PRJMAP e a validação do primeiro frame continuam pendentes.

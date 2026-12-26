# NNS g2d no host (imagem, paleta, OAM e transferência de células)

Registro do incremento de 19/12/2026. Código: `crates/pokeplatinum/src/nns_g2d_host.c`,
shims em `crates/pokeplatinum/shims/nnsys.h` e `nitro/gx.h`, destinos de hardware em
`crates/engine/src/gx_obj_transfer_ffi.rs`, `gx_vram_ffi.rs` e `platinum_gx_ffi.rs`.

## 1. Referência Eidos
Eidos `main` em `b9e2d43d909d74c1f309ec883ae74d66a7245073` (consulta de 19/12/2026): não há módulo
equivalente (nenhum NNS g2d/Gfd; o port de Black não usa o pipeline de OBJ/OAM do NitroSystem de
Platinum). A referência aqui é arquitetural: serviços de plataforma isolados atrás de ABI C, escrita
em memória de sessão do guest e recusa explícita do que não é suportado.

## 2. Comportamento esperado
- Os módulos originais de Platinum `char_transfer.c`, `pltt_transfer.c` e `cell_transfer.c`
  (pret `79f40c44924565dc1e88a498db9728f633dabe01`, incluídos sem alteração) funcionam sobre o heap
  real e gravam em OBJ VRAM, paleta OBJ e OAM da sessão ARM9.
- `GX_Set/GetOBJVRamModeChar` (e `GXS_`) leem/escrevem DISPCNT (bit 4 e bits 20-21); valores fora das
  cinco codificações e o modo 256K da sub são recusados e contados.
- `GX_GetBankFor{OBJ,OBJExtPltt,SubOBJ,SubOBJExtPltt,BG,...}` devolvem a máscara de bancos de VRAMCNT.
- Destinos sem implementação real (3D, paletas estendidas) são recusados e contados em
  `Arkeon_NNS_G2dRejectedCount`, nunca ignorados em silêncio.

## 3. Adaptação Platinum
NitroSystem é fechado e não está no checkout pret; os layouts de `NNSG2dImageProxy`,
`NNSG2dImagePaletteProxy`, `NNSG2dCharacterData` e `NNSG2dCellTransferState` são do host, com os
campos que Platinum lê. O comportamento inferido do uso (e não de documentação) é:
mapeamento 1D = cópia linear em `baseAddr`; 2D = linhas de tiles com passo 0x400 bytes;
`LoadImageVramTransfer` só registra o destino (os dados seguem pela fila Gfd); coordenadas afins
do OAM usam fx32>>4 (8.8), como o caminho afim de BG; o grupo afim `n` escreve o attr3 das linhas
`4n..4n+3`; linhas gerenciadas e não usadas são escondidas (attr0 = 0x0200); um pedido de célula
recusado pela fila fica pendente e é repetido no quadro seguinte.

## 4. Origem
Código próprio do Arkeon (sem cópia de NitroSystem nem do Eidos). Unidades pret incluídas sem
alteração por `*_upstream.c` com supressão local de avisos legados e funções de reset.

## 5. Verificação (19/12/2026, Linux x64)
- `platinum_g2d_transfer_tests`: `CharTransfer_*`, `PlttTransfer_*`, `CellTransfer_*` originais,
  `VramTransfer_Process`, mapeamento 2D, recusa de destino 3D, OAM com grupos afins e linhas ocultas,
  heap restaurado ao final.
- `platinum_gx_ffi::obj_vram_mode_round_trips_*` e `gx_vram_ffi::bank_getters_*`.
- Guarda `every_writable_c_global_has_a_machine_reset_classification` atualizada.
- Não verificado: Windows x64, Android arm64, execução com dados reais de jogo.

## 6. Incremento 2: render_view e render_oam (19/12/2026)
`render_view.c` (pret `79f40c4`) compila sem alteração sobre o núcleo de renderer do host
(`NNSG2dRendererInstance`, `NNSG2dRenderSurface`, `NNSG2dViewRect`, `NNSG2dCellData` com layouts
do host; até 4 superfícies por renderer, a quinta é recusada e contada). `render_oam.c` também
compila sem alterações. Os providers host de `Utility_Clear2DMainOAM/SubOAM` agora escrevem o
padrão original de OAM (`0x02C0` em todos os halfwords) diretamente na sessão ARM9, sem precisar
de um heap temporário ou flush de cache host. O teste de integração chama `RenderOam_Init`,
`RenderOam_Transfer` e `RenderOam_Free` originais e verifica os dois motores, os intervalos
gerenciados, a limpeza integral e o retorno da alocação do manager.

## 7. Pendências
- `sprite.c` (929 linhas): exige animação de células e multicélulas (NCER/NANR/NMCR: controlador de
  animação, banco de células, `NNS_G2dDrawCellAnimation`, pilha de matrizes do renderer, flags de
  sobrescrita). É um subsistema grande e deve ser feito em fatias próprias, começando pelos
  controladores de animação e pela pilha de matrizes, com formatos binários definidos pelo Arkeon.
- Paletas OBJ estendidas (bancos F/G/I) e registro de transferências dentro de
  `NNS_G2dInitCellAnimationVramTransfered`.
- `NNS_G2dSetupSoftwareSpriteCamera` e demais símbolos da auditoria de game_opening.


## 8. Incremento 3: ciclo original de RenderOam (20/12/2026)

- Referência Eidos: HEAD `4a47c47056efea8d4fbbba332773ed689255e03a` (20/12/2026). Há renderer 2D genérico, mas não um equivalente do manager NitroSystem OBJ/OAM de Platinum; a adaptação permanece própria do Arkeon.
- Origem: providers próprios para `Utility_Clear2DMainOAM` e `Utility_Clear2DSubOAM` em `nns_g2d_host.c`. Cada rotina gera os 128 registros com o valor halfword `0x02C0` e envia os 1 KiB completos pela ABI `Arkeon_GX_CopyOAM` (engine principal/secundário). A memória temporária é stack-local; cache flush não tem equivalente no host.
- Código upstream: `render_oam.c` segue compilado sem alterações; não foi copiado o `sprite.c` de pret.
- Teste `original_render_oam_lifecycle_transfers_and_clears_both_engines` executa Init/Transfer/Free originais com dados sintéticos: verifica os intervalos gerenciados, preserva conteúdo fora deles antes do Free, confere todos os halfwords dos dois bancos OAM após a limpeza e exige que o heap retorne ao tamanho inicial.
- Limite: isso fecha o ciclo de manager/limpeza, não o renderer de sprites. Animação NCER/NANR/NMCR, desenho de células, multicélulas, matriz/flags de sprite e a ligação da cena de título ainda não estão implementados.


## 9. Incremento 4: leitor de animacao NANR (20/12/2026)

O crate arkeon-cartridge agora expoe NanrFile, parser de RNAN/KNBA, e tipos para sequencias, frames e propriedades. A implementacao e zero-copy para o payload: valida offsets relativos ao ABNK, limites de tabelas, faixa de frames e alinhamento das propriedades antes de permitir a leitura tipada. Os tipos de animacao suportados sao indice de celula, translacao e transformacao afim; valores de enum nao reconhecidos sao preservados como Other e nao sao convertidos silenciosamente.

Os testes sinteticos cobrem os tres formatos, duracao/metadata, enums desconhecidos, indices fora do limite e offsets/propriedades malformados. A referencia de formato usada para este incremento e a secao ABNK do NANR; os campos desconhecidos continuam explicitos e sem semantica assumida.

Limite: este parser nao implementa ainda o relogio/controlador de animacao, nem desenha as celulas referenciadas. O proximo bloco e o controlador temporal, seguido do parser NCER/CEBK e da emissao OAM.


## 10. Incremento 5: relogio de reproducao NANR (20/12/2026)

O novo NanrPlayer calcula a posicao de uma sequencia a partir do tempo decorrido, respeitando a duracao individual de cada frame. Implementa os quatro modos descritos para ABNK: parar no fim, repetir, ida-e-volta uma vez e ping-pong continuo. No ping-pong continuo, o ciclo omite a repeticao dos frames das pontas; no modo de ida-e-volta unico, termina no primeiro frame. Valores desconhecidos seguem o comportamento de parar no ultimo frame, sem descartar o valor bruto mantido no parser.

Frames de duracao zero sao instantaneos; sequencias sem duracao positiva sao rejeitadas para impedir ciclos sem progresso. Os testes cobrem transicoes, repeticao, direcao, conclusao, modo desconhecido e overflow de tempo.

Limite: o player e um relogio puro. A ligacao ao objeto Sprite, a consulta NCER e a emissao OAM ainda estao pendentes.


## 11. Incremento 6: parser NCER/CEBK (20/12/2026)

O crate de formatos agora expoe NcerFile para RECN/KBEC. Ele interpreta o cabecalho CEBK, a tabela de celulas com ou sem bounds, os offsets relativos da area de objetos e os atributos OAM de seis bytes. A API devolve um iterador zero-copy por celula e decodifica os campos comuns do OAM por mascaras, inclusive coordenadas assinadas e dimensoes obtidas pelos codigos shape/size.

Os campos desconhecidos sao preservados; a forma reservada nao recebe dimensoes inventadas. Os testes usam bancos sinteticos com e sem bounds, multiplos objetos, offsets invalidos e codigos reservados.

Limite: ainda nao ha composicao NCGR/NCLR nem envio dos objetos decodificados para o renderer. A proxima ligacao e validar cell_index do NANR contra NcerFile, depois emitir a lista de objetos pelos callbacks OAM ja testados.


## 12. Incremento 7: resolucao NANR -> NCER

NanrPlayer agora consegue resolver a propriedade do frame atual contra NcerFile. O resultado entrega o indice de celula, o registro CEBK, um iterador dos atributos OAM e a propriedade NANR original (index, translation ou affine). Uma sequencia marcada como MultiCell e recusada explicitamente ate existir parser NMCR; isso evita interpretar incorretamente um banco multicelula como uma tabela NCER.

O teste de integracao monta NANR e NCER sinteticos independentes, resolve a celula do frame inicial e confirma os atributos do primeiro objeto. Outro teste garante que o caminho multicelula nao e aceito como NCER.

Limite: ainda nao ha aplicacao das transformacoes ao objeto, nem emissao dos atributos pelos callbacks RenderOam.


## 13. Incremento 8: rasterizacao de celula NCER com OBJ

Foi adicionado o modulo arkeon-renderer::ncer_obj. Ele converte uma celula validada do parser NCER em uma OAM temporaria de 128 entradas, escreve os quatro halfwords de cada matriz afim nos grupos OBJ compartilhados e delega a rasterizacao para ObjLayer. A entrada aceita tiles OBJ ja carregados em ordem de VRAM, definicao 1D/2D, matrizes explicitas e tamanho de mosaic.

Os testes sinteticos cobrem pixels 4bpp e bancos de paleta, prioridade, objeto afim com indice de matriz de cinco bits, matriz ausente, indices fora de faixa e definicoes duplicadas. O resultado continua indexado, pronto para ser combinado com paletas NCLR e o compositor existente.

Limite: ainda nao ha carregamento automatico de NARC/NCGR/NCLR, sequencia de cena, multicelulas ou primeiro boot visual.

## 14. Incremento 9: renderizacao de frames NANR sobre celulas NCER

O modulo `arkeon-renderer::ncer_obj` agora expoe `render_nanr_cell_frame`. A chamada recebe um `NanrPlayer`, o banco `NcerFile` e os tiles OBJ ja mapeados pelo chamador; resolve o frame temporal atual, seleciona a celula NCER e passa seus objetos pelo rasterizador OBJ existente.

As propriedades `CellIndex` e `Translation` sao renderizadas. A translacao desloca tanto o buffer de pixels quanto a mascara OBJ Window e recorta os pixels fora do quadro. O teste de integracao usa arquivos NANR/NCER sinteticos independentes e verifica o deslocamento aplicado ao pixel indexado, banco de paleta e prioridade.

Limites explicitos: propriedades `Affine` retornam erro ate a integracao da pilha de matrizes de sprite; sequencias `MultiCell` continuam recusadas ate existir parser NMCR. O chamador ainda controla o avanco do `NanrPlayer` pelo relogio do jogo. Esta API nao foi ligada a `sprite.c`, a `game_opening` nem a uma cena executavel, e nao constitui evidencia de primeiro boot jogavel.


## 15. Views binárias NCGR/NSCR/NCLR no host

O incremento atual implementa os quatro acessos NNS que transformam recursos gráficos Nitro em estruturas consumíveis pelo renderer:

- `NNS_G2dGetUnpackedBGCharacterData` e `NNS_G2dGetUnpackedCharacterData` validam RGCN/RAHC, dimensões, formato de pixel, tamanho e offset dos bytes CHAR. Como o offset do arquivo é relativo e o host usa ponteiros de 64 bits, a função cria uma view temporária `NNSG2dCharacterData` sem modificar o payload original.
- `NNS_G2dGetUnpackedScreenData` valida RCSN/NRCS e retorna a view inline NSCR com dimensões, formato e área de tilemap.
- `NNS_G2dGetUnpackedPaletteData` valida RLCN/TTLP, os quatro layouts de paleta conhecidos, a faixa de dados BGR555 e o comprimento físico ou complementar; a view host aponta para os bytes originais e não copia as cores.

O parser comum limita o contêiner a 64 MiB e 64 blocos, valida byte order, tamanho do cabeçalho, tamanho de cada bloco e os limites de cada payload. Recursos desconhecidos, offsets sobrepostos e dados truncados são recusados.

As views host de NCGR/NCLR são associadas ao endereço do buffer original. O observador compartilhado de `Heap_Free` chama a limpeza G3D e G2D antes de liberar o recurso; o reset completo da máquina também descarta todas as views temporárias. O teste C/Rust usa NCGR, NSCR e NCLR sintéticos, valida campos/pointers e verifica rejeição de blocos truncados.

Limites: ainda não conectei `graphics.c` original a essas funções; não há expansão LZ dentro desses quatro acessos, PMCP/NCLR palette remapping, paletas OBJ estendidas nem execução de cena. O carregamento de NARC e a descompressão permanecem responsabilidade do caminho de archive/graphics acima destes parsers.


## 16. Loader upstream de gráficos no host

O arquivo original `src/graphics.c` de `pret/pokeplatinum` agora é incluído no archive C de Platinum por `graphics_upstream.c`; o build gera `graphics_host.c` a partir da revisão upstream fixada, sem modificar a cópia descompilada.

A adaptação host é limitada a correções necessárias para a ABI de 64 bits e para entradas não suportadas:

- O offset de paleta em `Graphics_LoadPaletteWithSrcOffset` usa `uintptr_t`, valida `srcOffset` e `size` contra `palette->szByte` antes de deslocar o ponteiro.
- Índices de `PaletteLoadLocation`, `DSScreen` e `ImageMappingLayout` são validados antes de acessar tabelas de função.
- `LoadImageMappingAndSetVramMode` só aceita os destinos OBJ 2D principal e secundário. Tipos 3D, combinados e sentinela são recusados, sem dispatch para uma função de upload não correspondente.
- Os três caminhos LZ8 liberam o buffer comprimido mesmo quando a reserva do destino falha.

O carregador agora compila como unidade host junto das views NCGR/NSCR/NCLR descritas na seção anterior. Os caminhos básicos de tiles, tilemap e paleta podem usar as APIs NNS G2D implementadas; a inclusão no archive não significa que a tela de abertura já esteja ligada ao loop jogável.

Os contratos `NNS_G2dGetUnpackedCellBank`, `NNS_G2dLoadPaletteEx`, `NNS_G2dGetUnpackedAnimBank` e `NNS_G2dGetUnpackedPaletteCompressInfo` já têm providers host-native e probes sintéticos nos incrementos 12–15. Permanecem pendentes os caminhos de paleta estendida F/G/I, atributos estendidos de célula, transferência de caracteres por célula e a integração completa de `sprite.c`/`game_opening`.


## 17. Incremento 10: transformação afim NANR no renderer OBJ

O método render_nanr_cell_frame agora aplica as propriedades NANR Affine depois de rasterizar a célula NCER. A transformação interpreta escala em ponto fixo 20.12 e rotação como uma volta de 16 bits; deslocamento horizontal/vertical é aplicado no mesmo estágio. O reamostramento usa mapeamento inverso por pixel e preserva os pixels indexados, a prioridade OBJ e a máscara OBJ window. Escalas nulas são recusadas explicitamente, pois não possuem transformação inversa.

Os testes sintéticos verificam escala horizontal 2x combinada com translação e a recusa de escala nula. A implementação é uma primeira integração host do resultado afim: ainda precisa ser comparada com o comportamento de NitroSystem em cenas reais e com os limites de precisão/ordem de transformação do jogo.

Limites: a transformação afim já é aplicada pelo renderer host, mas não substitui a pilha de matrizes e os flags de override de `sprite.c`. O parser NMCR e a resolução de dados da multicélula foram adicionados no incremento 11; a composição e a execução das animações-filhas continuam pendentes. Isso ainda não conecta a cena completa `game_opening` nem comprova primeiro boot jogável.


## 18. Incremento 11: parser NMCR e resolução do nível multicélula (21/12/2026)

O crate `arkeon-cartridge` agora reconhece a assinatura RCMN como `NitroResourceKind::MultiCell` e interpreta a seção KBCM/MCBK. O parser usa o cabeçalho MCBK de 20 bytes, valida os offsets relativos ao payload, mede a tabela de registros de 8 bytes e resolve cada intervalo de propriedades de 8 bytes a partir do offset relativo ao registro MultiCell. Preserva os campos de cabeçalho ainda não interpretados, os contadores exibido/carregado, o offset original e valores desconhecidos de `frameMode`.

As propriedades são decodificadas como `sequence_index`, translação X/Y assinada, `frameMode` e `uniqueID`. Os modos documentados `0x20` (reiniciar ao retomar) e `0x21` (continuar enquanto oculto) recebem variantes tipadas; outros valores permanecem em `Other(raw)`. O parser recusa IDs duplicados dentro da mesma multicélula, contadores exibidos maiores que os carregados, tabelas/intervalos fora da seção, offsets antes da área de dados e alinhamento inválido. Bancos vazios sem uma área de propriedades também são aceitos.

`NanrPlayer::current_nmcr_multi_cell` agora valida que a sequência atual é do tipo multicélula, resolve o índice do frame para o banco NMCR e expõe as propriedades de sequência/posicionamento. Isso fornece a ponte de dados entre o relógio NANR e os recursos MCBK, sem assumir que as sequências-filhas já foram desenhadas.

Origem: implementação própria do Arkeon; nenhum código ou asset do Eidos foi reutilizado. Referência funcional Eidos consultada em 21/12/2026: HEAD `330f1208166e2a4653d13ce599992c9c3037a9fe`; não há equivalência direta para o formato NitroSystem NMCR específico de Platinum. Estrutura MCBK conferida na especificação pública do Nitro Multi Cell Bank: https://ds-pokemon-hacking.github.io/docs/universal/resources/nitro/graphics_2d/section_mcbk/.

Testes sintéticos adicionados para assinatura, campos de propriedade, modos conhecidos/desconhecidos, multicélulas vazias, offsets e contagens malformadas, IDs duplicados, cabeçalho truncado e resolução NANR→NMCR. Não foi possível executar `cargo fmt`, `cargo test` nem `cargo clippy` neste ambiente; estes testes estão escritos, mas ainda não foram executados.

Limite: não há ainda composição dos filhos NANR em um único frame, execução real dos modos `0x20/0x21` com foco/ocultação, parsing NMAR nem integração com `sprite.c`/`NNS_G2dDrawMultiCellAnimation`. Isso não comprova o primeiro boot jogável nem o funcionamento nas plataformas Windows, Linux ou Android.


## 19. Incremento 12: view host do banco de animações NANR

O provider C NNS_G2dGetUnpackedAnimBank agora reconhece o recurso RNAN/KNBA e valida o cabeçalho ABNK, os offsets e limites das tabelas de sequências e frames, os modos de reprodução, o tipo de propriedade e cada intervalo de conteúdo antes de publicar qualquer ponteiro. Os registros em disco continuam sendo tratados como offsets de 32 bits; o host recebe arrays próprios de NNSG2dAnimSequenceData e NNSG2dAnimFrameData, com ponteiros relocados para o payload original. NNSG2dCellAnimBankData é alias do mesmo tipo, como no header NitroSystem consultado.

As arrays host-native ficam em sidecars vinculados à alocação original e são liberadas pelo observador de Heap_Free ou pelo reset do módulo. A prova sintética cobre sequências INDEX, SRT e T, ponteiros relocados, durações, offsets inválidos e bloco truncado. NNS_G2dGetAnimSequenceByIdx está implementado sobre essa view e testa o índice zero, o último válido, o primeiro inválido e 0xFFFF. O teste C/Rust existente chama o probe junto das verificações dos recursos NCGR, NSCR, NCLR, NCER, PCMP e NANR.

Limite histórico atualizado pelos incrementos 23 e 24: o controlador temporal NNS e a aplicação de propriedades `INDEX`, `INDEX_SRT` e `INDEX_T` à célula host já estão implementados e cobertos por probes. Ainda faltam a pilha de matrizes/overrides de sprite, a integração completa de `sprite.c`, o fluxo de OAM da cena e a execução de `game_opening`. Isso não comprova primeiro boot jogável.


## 20. Incremento 13: view host do índice de paletas PCMP

O provider C NNS_G2dGetUnpackedPaletteCompressInfo agora lê o bloco PMCP de um recurso RLCN/NCLR. Valida o cabeçalho, a contagem, o alinhamento e o intervalo da tabela de índices u16; rejeita valores fora do intervalo de 16 slots de paleta usados pelo contrato 2D deste caminho. O retorno é uma estrutura host-native com uma cópia da tabela, nunca um cast dos offsets de 32 bits do arquivo para ponteiros de 64 bits.

A tabela copiada usa um sidecar associado ao buffer de origem e é liberada pelo observador de Heap_Free ou no reset do módulo. O probe sintético verifica a contagem, os índices 2/5/7, um offset inválido e um bloco truncado.

Limite: este incremento implementa somente o unpack de PCMP. NNS_G2dLoadPaletteEx, upload para VRAM e integração com o renderizador continuam pendentes; a implementação ainda depende da validação CI.

## 21. Incremento 14: upload de paletas compactadas PCMP

O provider NNS_G2dLoadPaletteEx agora percorre os índices relocados pelo provider PCMP e envia cada paleta para o slot OBJ indicado. O tamanho por paleta é determinado pelo formato PLTT16 (32 bytes) ou PLTT256 (512 bytes). Antes de escrever, valida o número de paletas, as tabelas/dados de origem, o tamanho total disponível, cada índice e o intervalo destino dentro dos 512 bytes de OBJ palette RAM. Uma requisição inválida é recusada antes de qualquer escrita, evitando upload parcial.

Os destinos 2DMAIN e 2DSUB usam as primitivas GX_LoadOBJPltt e GXS_LoadOBJPltt existentes, que escrevem na sessão ARM9. Paletas estendidas continuam recusadas explicitamente. O probe C usa duas paletas PLTT16 destinadas aos slots 3 e 7; o teste Rust verifica os 32 bytes de cada slot nos dois engines e exige que o contador de falhas da ponte GX permaneça inalterado.

Limite: ainda não há upload de paleta estendida por VRAM F/G/I. O teste valida o caminho compactado PLTT16 nos dois engines, mas não representa execução da cena de abertura nem primeiro boot jogável.

## 22. Incremento 15: view host do banco de células NCER/CEBK

O provider NNS_G2dGetUnpackedCellBank agora localiza RECN/KBEC e valida a tabela de células, o modo de mapeamento, os offsets OAM relativos ao array que sucede os registros, e a tabela opcional de transferência VRAM. A saída é host-native: células com ou sem bounding rectangle, atributos OAM copiados/relocados e descritores de transferência em sidecars associados à alocação original. Os offsets OAM são preservados na view, inclusive quando duas células compartilham o mesmo trecho. Cada célula resultante usa o layout já consumido pelo renderer Arkeon (`NNSG2dCellData`/`GXOamAttr`); o bit host `NNS_G2D_CELLATTR_HAS_BR` é normalizado a partir do atributo do banco, e o raio de bounding sphere é extraído dos seis bits inferiores do atributo de origem.

O probe sintético verifica os dois layouts de célula (com e sem bounding rectangle), múltiplos OAMs, retângulos com coordenadas negativas, o descritor/tabela de transferências, offsets inválidos e bloco truncado. NNS_G2dGetCellDataByIdx também valida o banco e o índice, retornando as duas células de teste e recusando o primeiro índice após o fim e 0xFFFF. A liberação dos sidecars está ligada ao observador Heap_Free e ao reset de recursos G2D.

Limite: blocos `pExtendedData` de atributos adicionais de célula ainda são recusados em vez de expor offsets sem relocação. A seleção da célula por frame e a atualização SRT agora são cobertas pelo incremento 24, mas isso não implementa o upload de caracteres por célula, a pilha de matrizes, os overrides de sprite, o ciclo de OAM integrado nem a cena de abertura. O provider ainda precisa passar no CI e ser exercitado com recursos reais.

## 23. Incremento 16: controlador temporal de animação NNS

O host agora fornece o controlador NNS usado por NANR: inicialização, vínculo de sequência, seleção de frame, avanço por delta FX32, restart, velocidade negativa, modos forward/reverse e loop, callback de frame e callback de última passagem. O cursor de frame é validado contra a sequência antes de cada operação; a multiplicação de tempo usa intermediário de 64 bits, o avanço excessivo é limitado e sequências com durações zero não podem criar loop infinito.

O contrato de callback de último frame preserva o instante acumulado da sequência, enquanto callbacks por frame recebem o índice do frame alcançado. A direção `bReverse` é preservada ao vincular outra sequência, como no código Nitro de referência; testes que desejam iniciar em forward depois de uma reprodução reversa limpam esse estado explicitamente.

O probe C/Rust verifica bind inicial, limites temporais, forward/reverse loop, término de sequência forward, callbacks, velocidade negativa, frames de duração zero e sequência inválida. A execução CI que contém essas alterações ainda precisa ser validada em Linux e Windows.

## 24. Incremento 17: ponte entre NANR e célula NCER

O host agora implementa `NNS_G2dInitCellAnimation`, `NNS_G2dSetCellAnimationSequence`, `NNS_G2dTickCellAnimation`, `NNS_G2dSetCellAnimationCurrentFrame`, `NNS_G2dRestartCellAnimation` e `NNS_G2dSetCellAnimationSpeed`. Ao mudar o frame ativo, o bridge interpreta a propriedade NANR, resolve o índice pelo `NNS_G2dGetCellDataByIdx` e atualiza `pCurrentCell` e `NNSG2dSRTControl`.

Os três elementos suportados pelo parser — `INDEX`, `INDEX_SRT` e `INDEX_T` — são tratados separadamente. O caso simples mantém escala unitária; `INDEX_SRT` aplica escala, rotação e translação; `INDEX_T` aplica apenas translação. Índices de célula fora do banco resultam em `pCurrentCell == NULL`, sem leitura fora da tabela. O init comum mantém o handle inválido. Há também `NNS_G2dInitCellAnimationVramTransfered`, que inicializa o handle com destinos 3D/OBJ e fontes NCGR/NCBR; cada novo frame registra o intervalo de caracteres indicado pelo NCER. A gravação só é enfileirada depois que o engine correspondente marca a célula como desenhada. O probe desse fluxo roda junto ao teste integrado de transferências do engine, sob o lock de estado global, para não disputar o manager C com probes executados em paralelo.

O probe C/Rust cobre seleção de célula, avanço de frame, seleção manual, restart, escala/rotação/translação, índice inválido, sequência nula e alteração de velocidade. Isso valida a ponte de dados entre relógio NANR e célula NCER; não liga ainda o resultado à pilha de matrizes, ao upload VRAM ou ao pipeline OAM completo.

## 25. Incremento 18: estado de transferência de célula por engine

O antigo estado host guardava apenas um par destino/fonte e não representava a semântica Nitro de três engines. Ele foi substituído por um slot por handle com três endereços (3D main, 2D main OBJ e 2D sub OBJ), fontes distintas NCGR/NCBR, tamanho de origem/destino, máscara de engines desenhados e máscara de pedidos pendentes.

`NNSi_G2dInitCellTransferState` inicializa fontes e destinos; `NNS_G2dSetCellTransferStateRequested` valida o intervalo de origem e ativa apenas os engines configurados; `Arkeon_NNS_G2dMarkCellTransferStateDrawn` registra que uma célula foi realmente desenhada por um engine. `NNS_G2dUpdateCellTransferStateManager` então mapeia 3D para `NNS_GFD_DST_3D_TEX_VRAM` usando NCBR, main OBJ para `NNS_GFD_DST_2D_OBJ_CHAR_MAIN` usando NCGR e sub OBJ para `NNS_GFD_DST_2D_OBJ_CHAR_SUB` usando NCGR. Um callback que recusa a fila mantém o bit solicitado, mas o engine precisa desenhar a célula novamente para haver retry, como no fluxo Nitro.

O probe C/Rust valida fontes e destinos diferentes, a espera até o desenho, dispatch por engine, recusa seguida de retry, rejeição de faixa fora do buffer e rejeição de handle/engine inválido. O manager reutiliza o callback de `CellTransfer_New` e a fila de `VramTransfer_Request` do Platinum.

Limite atual: o draw host 2D já chama a marcação do engine depois de ativar a superfície e passar pelo culling, e usa `RenderOam_InitSurface` para as callbacks OBJ main/sub. O fluxo 3D ainda não desenha a célula nem consome NCBR; a integração integral de `NNS_G2dRndCoreDrawCellVramTransfer`/`sprite.c`, a validação com NARC/NCGR/NCBR reais e a cena completa continuam pendentes.

## 26. Incremento 19: ABI do renderer e draw 2D host main/sub

As estruturas transitórias `NNSG2dRendererInstance`, `NNSG2dRndCoreInstance`, `NNSG2dRenderSurface`, `NNSG2dRndCoreSurface`, `NNSG2dViewRect` e callbacks foram alinhadas à ordem de campos do NitroSystem. A lista de superfícies é ligada por `pNextSurface`, não por um array host arbitrário. `NNS_G2dInitRenderer`, `NNS_G2dInitRenderSurface` e `NNS_G2dAddRendererTargetSurface` inicializam e montam esse contrato; o reset de máquina limpa o renderer ativo, stack de matrizes e callbacks temporários de cópia.

O renderer host implementa `BeginRendering/EndRendering`, `PushMtx/PopMtx`, translação, escala e rotação Z FX32; `NNS_G2dDrawCell` e `NNS_G2dDrawCellAnimation` percorrem as superfícies 2D main/sub, executam culling, aplicam transformações/overrides, emitem cada `GXOamAttr` pelos callbacks da superfície e marcam a transferência do handle somente depois do culling. O caminho aplica também o offset de caracteres derivado de `NNSG2dImageAttr.mappingType`, e a origem `viewRect` é descontada da coordenada OAM. O offset 1D usa a máscara Nitro `0x00700000` (EXOBJ bits 20–22), convertida em unidades de tile com shift `EXOBJ + 5`; o probe usa endereço `0x800` e verifica o incremento de 16 tiles. `NNS_G2dPopMtx(num)` remove exatamente até `num` níveis, sem ultrapassar o nível raiz.

`render_view_upstream.c` e `render_oam_upstream.c` agora incluem probes C usando os tipos nativos completos, em vez de estruturas Rust `repr(C)` simplificadas. Os probes verificam superfície/lista ligada, culling por bounding rectangle, `RenderOam_InitSurface` main/sub, transformações afins, emissão OAM e leitura de volta dos bytes da RAM guest pelo teste Rust. As cópias OBJ/OAM para a sessão ARM9 passam por trampolins C com callbacks Rust instalados quando o `GuestMemorySession` é vinculado, para que o crate Platinum isolado continue linkável.

Limites: esse draw é 2D e host-side; não implementa o pipeline de geometria/texture GX 3D nem o draw NCBR em 3D. Também não significa que o `sprite.c` original inteiro foi importado ou que `game_opening` está registrado/executando no loop de jogo. A validação do CI após os ajustes de EXOBJ, stack de matrizes e callback installer precisa concluir para confirmar os probes e o build Windows.
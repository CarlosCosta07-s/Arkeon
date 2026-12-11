# Runtime de overlays: preparação, memória guest e vínculo por sessão

## Referência funcional consultada

Em 03/12/2026, o HEAD observado de Project-Holon/eidos/main era b0038b993a1e2d64ff01796bb6674c3201c92bb0. Foram consultados somente os contratos públicos descritos em docs/files.md, docs/runtime.md e docs/boot.md.

A revisão atual de files.md descreve overlays compilados para o host e um registro gerado no build a partir do inventário de símbolos/funções e das unidades incluídas na compilação. A documentação também especifica diagnóstico explícito para símbolos ausentes, restauração da imagem e BSS por um hook de carga, execução dos inicializadores e residência com substituição de overlays que compartilham RAM. Arkeon usa esses comportamentos como referência, mas adapta os contratos ao layout e aos callsites de Pokémon Platinum com arquitetura, código e formato de manifesto próprios; nenhum código, ferramenta, asset ou estrutura interna do Eidos foi reutilizado.

## ApplicationManager original de Platinum

O build host agora inclui a implementação upstream de `src/overlay_manager.c` da revisão pinada. A declaração host de `ApplicationManagerTemplate` remove apenas o qualificador `const` de `overlayID`, porque o próprio `ApplicationManager_New` copia o struct por atribuição; a mudança não altera a disposição dos campos. O código das funções do manager continua sendo o original C de Platinum.

A fixture chama `ApplicationManager_New`, `ApplicationManager_NewData`, `ApplicationManager_Args`, `ApplicationManager_Data`, `ApplicationManager_FreeData`, cinco passos de `ApplicationManager_Exec` e `ApplicationManager_Free`. Ela confirma duas etapas INIT, duas MAIN, uma EXIT, a passagem LOAD→INIT→MAIN→EXIT, identidade do argumento e liberação de dados. Os callbacks de teste recebem seus contadores por `ApplicationManager_Args`, evitando novas globais C mutáveis.

O primeiro probe usa `FS_OVERLAY_ID_NONE`. Um segundo probe (`Arkeon_ApplicationManager_RunOverlayProbe`) usa o FSOverlayID real de `game_start` e exercita os ramos LOAD/EXIT originais por meio do loader descrito na seção seguinte.

CI: [#48681680169](https://github.com/CarlosCosta07-s/Arkeon/actions/runs/48681680169), Linux, Windows, SDL3/OpenGL e Android arm64 passaram por compilação/testes. O APK gerado continua sendo apenas o shell NativeActivity diagnóstico.

## Primeiro algoritmo de overlay portado para Rust

O módulo `arkeon_pokeplatinum::size_contest` agora contém quatro helpers matemáticos isoláveis de `src/overlay005/size_contest.c`: `calc_size_factor` combina personalidade e os seis IVs para produzir o fator uniforme de 16 bits; `calc_multiplier_from_size_factor` converte esse fator no multiplicador inteiro aproximado; `calc_millimeter_size` aplica o multiplicador à altura armazenada pela Pokédex; e `millimeters_to_tenth_of_inches` reproduz a conversão arredondada da macro do jogo. A implementação preserva as máscaras de quatro bits dos IVs, os 16 bits inferiores da personalidade, as operações XOR, as 16 faixas, os pontos de transição, a divisão inteira truncada, o produto intermediário sem sinal de 64 bits e o wrap-around u64/u32 usado pelo código C.

`evaluate_size_contest` agora compõe essas operações e reproduz a regra de `SizeContest_CalcResultForPartyMon`: compara as medidas em décimos de polegada, retornando `SameSize`, `Larger` ou `Smaller`. A avaliação expõe os fatores e as medidas intermediárias em milímetros e décimos de polegada para diagnóstico, mas não lê nem altera o save. `evaluate_size_contest_for_attributes` também aceita diretamente a personalidade e os seis IVs do Pokémon candidato, calcula o fator internamente e passa a avaliação para a mesma regra de comparação. Isso preserva um detalhe funcional: medidas em milímetros diferentes podem ser classificadas como iguais depois do arredondamento usado pelo jogo.

Os testes verificam os bits ignorados, cada fronteira e cada base da tabela e comparam a conversão do multiplicador com uma referência por busca reversa em todo o domínio de 16 bits (65.536 entradas). Também cobrem medidas, arredondamento e os três resultados da comparação, incluindo um caso de medidas em milímetros diferentes que produzem o mesmo valor arredondado. Isso valida somente os helpers matemáticos e a decisão pura: não significa que `overlay005` esteja portado por completo, nem que os callsites do FieldSystem, a leitura da tabela de altura da Pokédex, o save ou o fluxo visual do concurso já estejam integrados ao runtime Rust.

## Implementação do Arkeon

OverlaySourceCatalog valida o inventário simbólico ARM9 da revisão fixada. `OverlayIdMap::from_makelcf_order` deriva agora a correspondência dos 122 símbolos para IDs FSOverlayID pela semântica comprovada do NitroSDK usado pelo Platinum: `AddOverlay` atribui `list->num++` em ordem de declaração e o template ARM9 grava esse valor no símbolo `SDK_OVERLAY_<nome>_ID`. O `tools/debug/overlay_mapper.py` upstream confirma a mesma enumeração para depuração. O parser de manifesto sidecar permanece disponível para mapas importados e valida proveniência, unicidade e cobertura. Os IDs derivados são consumidos pelo caminho de resolução tabela Nitro→símbolo; isso ainda não significa que os módulos host dos overlays existam ou possam ser executados.

NdsOverlayImagePlan valida a imagem descomprimida, o tamanho RAM, o BSS e os offsets de inicialização estática. map_staged_overlay continua disponível para backings emprestados e registra a imagem + BSS no GuestMemoryMap.

GuestMemorySession mantém domínios ARM9 e ARM7 separados, compartilhando limites de capacidade da sessão. map_staged_overlay_in_session seleciona o mapa a partir do processador do overlay, valida o estágio antes de alocar, cria uma região zerada no endereço guest declarado, copia os bytes preparados e devolve OverlayMemoryBinding. O vínculo guarda o processador e só pode liberar a região no domínio correspondente. replace_resolved_cartridge_overlay_in_session substitui o backing de uma região residente sem trocar seu ID: valida identidade, processador, layout, AUTH, limites, capacidade e sobreposição, reserva o novo armazenamento e só então troca os bytes e atualiza o vínculo. Se qualquer validação falhar, a região antiga permanece intacta.

OverlayResidencyManager mantém o inventário dos vínculos residentes por par processador/ID. reside adiciona um overlay quando sua faixa está livre; quando o mesmo ID já existe ou outro overlay do mesmo processador ocupa uma faixa sobreposta, atualiza aquela região e mantém o ID de região. O método reside usa a rota resolvida e preserva o símbolo de linker quando o catálogo o fornece; reside_staged_overlay_in_session aceita dados Nitro validados sem inventar um símbolo, o que permite administrar dados ARM7 mesmo enquanto o catálogo de fontes Platinum cobre somente ARM9. resident_at consulta qual overlay ocupa um endereço, considerando a faixa semiaberta de imagem + BSS e o domínio de cada processador; o limite final exclusivo não pertence à janela.

Ambos os caminhos compartilham a mesma validação:
- recusam a flag AUTH enquanto o verificador HMAC exigido pelo perfil não existir;
- conferem o tamanho exato de imagem + BSS;
- validam a faixa BSS e exigem que ela contenha somente zeros;
- validam os offsets estáticos dentro da imagem inicializada e alinhados a quatro bytes;
- validam o endereço guest e rejeitam sobreposição no mapa do processador;
- no caminho de sessão, aplicam limites de memória antes da alocação;
- na substituição residente, mantém o mapeamento anterior até que a nova imagem seja validada e reservada.

## Associação da tabela do cartucho ao catálogo de fontes

`resolve_overlay_sources` cruza a tabela Nitro já extraída do cartucho com `OverlayIdMap` e `OverlaySourceCatalog`. Para cada entrada real da tabela, resolve ID numérico → símbolo de linker → seção de fontes e preserva o `NdsOverlayEntry` original. Processador, repositório e revisão precisam coincidir; um ID de cartucho sem símbolo é recusado.

Símbolos presentes no mapa de linker mas ausentes da tabela do cartucho são listados separadamente em `linker_only_sections`. Eles permanecem metadados e não viram overlays carregáveis. Isso permite representar placeholders ou diferenças de composição sem inferir entradas inexistentes. Os testes usam IDs e tabelas sintéticos; ainda não validam o mapa real de Platinum nem o carregamento de módulos nativos.

## Leitura e staging de um overlay resolvido

ResolvedOverlaySource agora mantém uma cópia do registro de 32 bytes da tabela e uma referência à seção do catálogo. Isso libera a tabela emprestada do NitroFs para operações mutáveis de leitura, sem perder a identidade que foi validada.

stage_resolved_cartridge_overlay lê a entrada FAT pelo processador e ID resolvidos, aplica limites separados para payload armazenado, imagem expandida e imagem + BSS, compara novamente todos os campos do registro NitroFS com a cópia previamente resolvida, valida o layout e materializa o staging. O resultado preserva o nome simbólico e o payload de cartucho; pode ser entregue a map_staged_overlay_in_session, que continua mantendo os bytes como dados guest não executáveis.

A suíte sintética agora cobre o fluxo inteiro: tabela NitroFS → resolução de símbolo → leitura FAT → staging de imagem/BSS → mapeamento em memória guest. Um segundo teste troca os metadados da tabela entre resolução e leitura e confirma a recusa antes do staging. O caminho preferencial `map_resolved_cartridge_overlay_in_session` consome o estágio resolvido, verifica sua identidade interna, transfere o símbolo de linker para `OverlayMemoryBinding` e libera o buffer temporário depois da cópia. O caminho `replace_resolved_cartridge_overlay_in_session` mantém o ID de região residente e faz a substituição depois de todas as verificações e da reserva de memória; os testes cobrem a troca do overlay sintético `alpha` pelo `beta` e preservam os bytes antigos quando uma troca falha por sobreposição. O novo gerente é testado com substituição na mesma janela, manutenção do identificador da região, descarregamento explícito, consulta do proprietário por endereço (incluindo o último byte válido e o limite final exclusivo) e independência entre ARM9 e ARM7 no mesmo endereço numérico. O teste ARM7 usa staging Nitro genérico e confirma que o vínculo não recebe um nome de linker fictício. O vínculo preserva processador, ID, faixa guest e símbolo até o descarregamento; o caminho genérico de estágio continua retornando `None` para a identidade simbólica. O registro de funções nativas tem cobertura de entrada ARM/Thumb, resolução pelo overlay ativo, substituição do residente, ausência de símbolo, endereço em BSS, colisões e identidade de linker.

## Registro de funções nativas

OverlayFunctionRegistry associa entradas de código guest a nomes de símbolos do executável nativo. A entrada wire separa o bit Thumb do endereço; entradas ARM precisam de alinhamento de quatro bytes. A resolução cruza processador, overlay atualmente residente, ID, endereço, estado ARM/Thumb e identidade de linker. Endereços localizados no BSS são recusados como entradas de código, e endereços residentes sem associação nativa retornam um erro identificável.

O importador `OverlayFunctionManifest::parse` estabelece o formato `ARKEON_OVERLAY_FUNCTION_MANIFEST\t1`. Após os metadados `upstream`, `revision` e `processor`, cada linha usa `function\t<ID decimal>\t<nome LSF>\t<entrada wire hexadecimal de oito dígitos>\t<símbolo host>`. O parser exige proveniência idêntica ao catálogo e ao `OverlayIdMap`, confere o ID com o nome LSF exato e reutiliza as validações de alinhamento, identificador de símbolo e unicidade do registro. O formato atual cobre ARM9, pois a origem simbólica auditada disponível é o `main.lsf.in` ARM9. Os testes exercitam somente manifestos sintéticos; nenhum manifesto com endereços ou símbolos reais de Platinum foi criado.

A presença dos símbolos também pode ser conferida com `OverlayHostSymbolTable::parse_posix_nm` e `OverlayFunctionManifest::verify_host_symbols`. O primeiro importa a saída POSIX de `nm` ou `llvm-nm` (nome, tipo, valor e tamanho opcional); o segundo exige que cada nome do manifesto esteja definido com tipo `T`, indicando código/texto. Registros malformados, nomes duplicados, símbolos ausentes e símbolos de dados são recusados. Essa checagem não prova assinatura, convenção de chamada, layout de argumentos, retorno, semântica ou compatibilidade ABI, e ainda não está ligada automaticamente ao build do jogo porque os módulos Platinum correspondentes não foram compilados para host.

A ferramenta `arkeon-overlay-audit` integra essas etapas em uma única execução. Ela recebe, nessa ordem, o mapa de IDs, o manifesto de funções e o inventário POSIX extraído do artefato host. O catálogo ARM9 fixado é carregado do próprio crate, e a ferramenta confere a proveniência completa, a cobertura do mapa, as associações do manifesto e a presença de cada símbolo como código global. Os arquivos são lidos com limites de tamanho antes da análise.

Exemplo para um artefato que já contenha as funções nativas portadas:

```sh
nm --extern-only --defined-only --format=posix caminho/do/artefato-host |
  cargo run -p arkeon-engine --bin arkeon-overlay-audit -- \
    overlay-id-map.tsv overlay-function-manifest.tsv -
```

O terceiro argumento aceita `-` para ler o inventário POSIX diretamente da entrada padrão, sem arquivo intermediário. Os dois primeiros argumentos continuam sendo caminhos para o mapa de IDs e o manifesto de funções. O `llvm-nm` da toolchain LLVM pode ser usado no lugar de `nm` quando produzir o mesmo formato POSIX aceito pelo parser. A ferramenta retorna código de saída diferente de zero para entradas ausentes, incompatíveis ou malformadas e limita os bytes lidos mesmo quando usa um pipe. Os testes da ferramenta constroem mapas e manifestos temporários a partir do catálogo fixado; eles não são dados reais de Platinum. Ainda não há um mapa de IDs nem um manifesto de funções real extraído do link do jogo, então a auditoria só poderá validar um build real depois que esses artefatos e os módulos correspondentes existirem.



O registro ainda não guarda ponteiros de função nem chama o símbolo do host. host_symbol é o nome esperado do link nativo, para permitir que uma etapa futura valide o símbolo real e implemente um trampoline com assinatura/ABI conhecida. Chamadas com assinatura desconhecida não são convertidas em fn() genérico. Também não há execução de bytes ARM, alteração de permissões de memória ou conversão de endereço guest em ponteiro do host. Os nomes host usados nos testes são fixtures sintéticas; ainda não existe um manifesto de entradas de função real gerado pelo link de Platinum nem uma checagem de que esses símbolos já existem no executável.

## Loader de overlays nativo (11/12/2026)

**Referência Eidos:** `Project-Holon/eidos` main `c2624cf264163c4746adf4f370f443485cc692a9` (10/12/2026), `sdk/overlay.c` e `sdk/overlay.h`. Comportamento adotado: a entrada da tabela y9 descreve a janela de RAM do overlay; um overlay compilado no executável fica residente depois de restaurar suas globais graváveis e executar seus inicializadores estáticos; overlays que compartilham RAM se expulsam; carregar um overlay ausente do build para na carga com diagnóstico, nunca salta para código inexistente.

**Adaptação Platinum e origem:**
- `src/game_overlay.c` original (Overlay_LoadByID, Overlay_UnloadByID, Overlay_GetLoadDestination, tabelas de 8 slots por região Main/ITCM/DTCM) é compilado sem alterações por `src/game_overlay_upstream.c`. O caminho `OVERLAY_LOAD_ASYNC`, usado pelo ApplicationManager, abre um FSFile para a leitura assíncrona da imagem; como não há imagem a copiar, nesta unidade apenas `FS_InitFile`/`FS_LoadOverlayImageAsync`/`FS_WaitAsync`/`FS_CloseFile` são ligados a um contrato de arquivo exclusivo de overlay, cuja "leitura" é `FS_LoadOverlayImage` concluída antes do retorno. O FS da ROM não é substituído.
- `src/nitro_fs_overlay.c` (código próprio do Arkeon) implementa a superfície libfs: `FS_LoadOverlayInfo`, `FS_LoadOverlayImage`, `FS_StartOverlay`, `FS_EndOverlay`, `FS_UnloadOverlayImage`, `FS_LoadOverlay`, `FS_UnloadOverlay`, `FS_SetDefaultDMA`/`FS_GetDefaultDMA`. A tabela y9 ARM9 é preservada por `NitroFsRuntime` a partir do parser do mesmo cartucho e instalada automaticamente em `GameRuntime::attach_platinum_nitro_fs`, antes de publicar a sessão. `arkeon_pokeplatinum::nitro_overlay` converte cada registro validado para o wire ABI de 32 bytes e chama `Arkeon_NitroOverlay_InstallTable`; IDs precisam estar contíguos e em ordem, e a tabela deve caber na capacidade de 256 entradas. O loader C copia os registros, não retém ponteiro para o buffer Rust. Falhas (sem tabela, ID inexistente, ARM7, overlay fora do build) retornam FALSE com código e diagnóstico em `Arkeon_NitroOverlay_LastError/LastDiagnosis`. O reset de máquina chama `Arkeon_NitroOverlay_Reset` depois de interromper o uso do jogo.
- `src/native_overlay_modules.c` lista os overlays cujas unidades estão no executável. Hoje: `game_start` (ID 57), sem globais graváveis nem NitroStaticInit. Um overlay só entra na lista quando todas as unidades da seção LSF estiverem compiladas e seu `reset_globals` restaurar todas as globais graváveis.
- `FS_OVERLAY_ID(nome)` expande para `ARKEON_FS_OVERLAY_ID_<nome>`, gerado pelo `build.rs` em `arkeon/platinum_overlay_ids.h` a partir de `overlay_sources.tsv` (ordem makelcf). É uma constante inteira, válida nos templates `static const` de 64 bits. `FS_GetOverlayAddress` devolve o endereço DS como `u32`: endereços guest nunca são ponteiros host.
- Reset de máquina: `Unk_021BF370` (BSS de game_overlay.c) e o estado do registro são restaurados por `reset_unit_globals_for_machine_reset`.

**Verificação:** `nitro_overlay_tests` cobre cópia da entrada y9 e do FSFileID, recusa sem tabela/ID inexistente/ARM7, recusa de `game_opening` (77) por não estar no build, validação de instalação, conversão pela ponte Rust dos oito words do registro, preservação de tamanho/flags, rejeição de processador incorreto e IDs fora de ordem, carga/descarga/recarga de `game_start` pelo `game_overlay.c` original, classificação ITCM/DTCM/Main e o ciclo completo do `ApplicationManager` original com o overlay residente em INIT/MAIN/EXIT e descarregado após EXIT. `NitroFsRuntime` também testa a retenção da tabela y9; `GameRuntime` testa sua instalação no momento do attach. A fixture ainda é sintética e a validação da imagem física completa permanece uma etapa separada.

**Pendente:** compilar `game_opening` (ov77) e os demais overlays da aplicação inicial, fechar a closure transitiva de `NitroMain` e integrar `SaveData_Init` com todos os serviços e inicializadores necessários.

## Limites explícitos

A substituição e o registro implementados são somente de dados residentes. Eles não executam hooks nem chamam inicializadores/destrutores antes ou depois da troca; por isso não devem ser confundidos com o ciclo completo de carga do jogo. Esta etapa é propriedade e residência de dados por sessão, não um loader executável. Ela ainda não:
- escolhe o mapa físico completo ou as capacidades de Main RAM/MainEx de cada processador;
- compila as unidades C dos overlays de Platinum para o host nem liga um manifesto real de entradas de função aos módulos resultantes; o mapa simbólico→ID já é derivado do `makelcf`, mas isso não cria código executável;
- executa ARM9/ARM7 ou interpreta instruções;
- verifica HMAC de overlays AUTH;
- chama inicializadores ou destrutores estáticos;
- aplica relocations, permissões de execução, cache de instruções/dados, DMA ou sincronização de código;
- implementa callbacks FS de carga/descarga, NitroMain, scheduler ou produtor de VBlank da plataforma.

A suíte sintética também comprova a residência simultânea de overlays ARM9 e ARM7 no mesmo endereço numérico: ambos podem compartilhar o mesmo ID local de região, conservar bytes distintos e ser liberados independentemente sem afetar o outro processador.

A presença de uma região de dados residente não significa que o overlay possa ser chamado. O próximo marco depende do perfil de memória Platinum auditado, da integração das fontes autorizadas de overlay compiladas para host e do ciclo de vida Nitro completo. O boot só será considerado iniciado depois que o fluxo real de NitroMain avançar por chamadas nativas verificadas e serviços host testados.

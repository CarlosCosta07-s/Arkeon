# Persistência de arquivos de save

## Responsabilidades

O Arkeon separa duas camadas:

- `arkeon_pokeplatinum::save_data_file` interpreta o formato do jogo: setores, cópias primária/backup, footers, contadores, checksums e as regras de SaveData de Pokémon Platinum.
- `arkeon_engine::save_file_store::SaveFileStore` trata somente do arquivo completo no armazenamento privado escolhido pelo host/perfil.

O serviço de arquivo não interpreta bytes como SaveData. A camada `arkeon_engine::save_data_session::SaveDataFileSession` conecta esse arquivo ao leitor real de Platinum: monta o mapa com as 38 `sizeFunc` originais e reconstrói as cópias Normal/Boxes. A sessão preserva o relatório de integridade e não confunde leitura estrutural com uma partida saudável.

## Contrato implementado

- `read(maximum_bytes)` retorna `None` quando o arquivo não existe e recusa arquivos acima do limite informado pelo chamador. O limite também é verificado durante a leitura para detectar crescimento concorrente.
- `write_atomic(image)` cria o diretório pai, grava um temporário exclusivo ao lado do destino, escreve todos os bytes e chama `sync_all` antes de substituir o arquivo ativo.
- Antes de escrever, o Arkeon adquire um bloqueio exclusivo do sistema operacional em um arquivo lateral estável, `.<nome-do-save>.arkeon-lock`. O arquivo lateral permanece vazio no diretório após o uso; o bloqueio é liberado pelo sistema quando o handle fecha ou o processo termina.
- `write_atomic_if_unchanged(snapshot, image)` mantém esse bloqueio durante a comparação byte a byte do arquivo atual com o snapshot e durante a substituição. Se outra sessão Arkeon já gravou uma versão nova, a operação retorna conflito em vez de sobrescrever essa versão.
- Linux e Android usam `rename` POSIX no mesmo diretório. Windows usa `MoveFileExW` com `MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH`.
- Um temporário que falha antes da troca é removido. O arquivo anterior não é aberto para escrita nem truncado durante a preparação.
- A camada não cria um segundo arquivo de backup: as cópias e footers redundantes internas de Platinum são responsabilidade do formato SaveData; backups e slots de usuário pertencem ao futuro gerenciador do aplicativo.

## Sessão de SaveData ligada ao arquivo

`SaveDataFileSession::open(path)` e `open_with_limit(path, maximum_bytes)`:

- lê o arquivo com limite defensivo;
- executa `build_upstream_save_data_page_map()`, que mede as 38 `sizeFunc` da revisão fixada de `pret/pokeplatinum`;
- chama o leitor `load_save_image` para selecionar as cópias e reconstruir Normal/Boxes;
- expõe `save_data()` e `into_save_data()`, permitindo transferir o corpo reconstruído para `GameRuntime`. Os testes exercitam a leitura de Coins pela página Player usando somente uma imagem sintética.

`persist_validated_image(candidate)` decodifica novamente a imagem candidata e só chama a substituição atômica quando o resultado de Normal/Boxes é `SaveDataLoadResult::Ok`. A troca usa compare-and-replace sob bloqueio exclusivo: a imagem original ainda precisa corresponder ao snapshot que a sessão abriu. Uma imagem ausente, truncada, vazia, parcialmente válida ou incoerente não substitui o arquivo anterior.

`persist_block(reconstructed, block_id)` implementa a gravação incremental de um bloco Normal (0) ou Boxes (1) já existente e íntegro, conforme `SaveData_SaveBlock` do upstream:

- relê o arquivo no disco e compara byte a byte com a imagem capturada na abertura da sessão; se o arquivo já mudou, recusa a gravação;
- preserva `saveCounter` global e incrementa somente `blockCounter` do bloco solicitado, com wrap u32;
- recalcula o footer e o CRC16 do bloco modificado;
- escreve apenas esse bloco na cópia inativa (a oposta à cópia selecionada na abertura), mantendo o outro bloco e os saves extras inalterados;
- relê a imagem candidata com o mesmo `load_save_image` e exige resultado `Ok`, com o bloco alterado selecionado, antes da substituição atômica.

Esse caminho destina-se a saves já existentes. Ele não representa a gravação completa de um save novo (`fullSaveRequired`), nem uma transação conjunta de múltiplos blocos ou dos arquivos extras.

`persist_full_save_recovery(reconstructed)` cobre a recuperação completa de um save existente e reconstruível, quando o relatório do leitor é `Ok` ou `Corrupt`:

- confirma novamente que a imagem em disco corresponde ao snapshot aberto;
- preserva a semântica de `SaveDataState_Init`: incrementa o contador global e os contadores de Normal e Boxes;
- prepara os dois blocos com novos footers/CRC16 e grava cada um na cópia inativa em relação à cópia selecionada pelo leitor;
- relê a imagem candidata e exige `SaveDataLoadResult::Ok`, com os dois blocos apontando para a nova geração, antes da troca atômica.

Isso também permite reconciliar uma gravação de bloco interrompida que deixou Normal/Boxes em gerações diferentes. A API recusa imagens `Empty` ou `Error` e não cria um save do primeiro jogo.

`persist_hall_of_fame_save(payload)` persiste a entrada não espelhada de Hall of Fame (ID 0) de `gExtraSaveTable`:

- localiza setor e tamanho pela tabela e pelas `sizeFunc` originais medidas no build;
- exige uma cópia extra atual íntegra para selecionar o lado ativo; usa o contador do footer extra escolhido, que `SaveDataExtra_Get` propaga para `SaveData.sectorCounter` antes da gravação;
- prepara as duas cópias com o próximo contador, relê o candidato e verifica payload, contador e integridade de ambas;
- valida novamente Normal/Boxes e substitui a imagem completa por gravação atômica.

O caminho não aceita IDs 1..=5: essas entradas usam `SaveDataExtra_Mirror`, cuja escrita altera uma cópia por vez e exige coordenar `currKey`, `oldKey`, `keyFlag` e a página `MiscSaveBlock` na mesma transação. Não se deve usar a API de Hall of Fame para essas entradas.

`persist_mirrored_extra_save(extra_save_id, payload)` cobre os IDs 1..=5 em uma única transação de arquivo:

- carrega e valida o payload espelhado usando o estado atual de `MiscSaveBlock`;
- aplica a seleção/recuperação das chaves original e prepara a nova chave e o `keyFlag`;
- grava somente a cópia extra inativa;
- serializa a página `MiscSaveBlock` modificada no bloco Normal/Boxes que a contém;
- relê o bloco principal e a entrada espelhada, exigindo payload, cópia e chaves correspondentes ao staging antes da substituição atômica.

A chave de quatro bytes no início do payload é escrita pelo protocolo original; os demais bytes são preservados do buffer fornecido pelo chamador. IDs 1..=5 não passam pelo método de Hall of Fame.



## Referência de comportamento

Na revisão de 07/12/2026, Eidos HEAD `0c81629e7cc720aa484e047ae3275cbe0351fdd0`, foram consultados `sdk/plat_save.h` e `sdk/plat_save.c`. O comportamento observado mantém a gravação em temporário irmão, sincronização e substituição em uma única operação, com implementação específica por sistema operacional. O Eidos também oferece um bloqueio de diretório para operações de organização em `bw_plat_lock_folder`; seu comentário documenta que o sistema libera o bloqueio quando o processo termina.

O Arkeon implementa uma solução própria em Rust: bloqueio exclusivo por arquivo de save e compare-and-replace do snapshot durante a seção protegida, além da troca atômica já existente. Não copia código, estruturas, scripts ou ferramentas do Eidos. A lógica de arquivo também não substitui as regras de salvamento de Pokémon Platinum.

## Limites atuais

- A sessão e o staging incremental são headless e testados com imagens/blocos sintéticos; não foram confrontados com um `.sav` real nem com uma sessão real do jogo/`FieldSystem`.
- O fluxo incremental cobre `SaveData_SaveBlock` e a recuperação completa cobre estados existentes `Ok`/`Corrupt`. O primeiro save de um jogo realmente novo (`Empty`/`fullSaveRequired`) ainda não foi implementado. A sequência original é `SaveData_Clear → SaveTable_Clear`: zerar o corpo e executar, em ordem, as 38 `initFunc` de `gSaveTable`. O build extrai e valida os 38 nomes e tamanhos originais. Agora também executa sete initFuncs originais com dependências diretas auditadas (`VarsFlags_Init`, `PalPad_Init`, `RegulationBattles_Init`, `Journal_Init10`, `ChatotCry_Init`, `Ribbons_Init` e `GlobalTrade_Init`). As duas últimas usam `MI_CpuClear32` e `MI_CpuClearFast` do crate `arkeon-ds-sdk-compat`, ligado ao C original; a API valida o alinhamento antes da chamada. As outras 31 falham explicitamente como não suportadas. Isso não equivale ainda a `SaveTable_Clear` nem permite criar um save novo.
- `SaveDataExtra_Init` é um passo separado: se o flag de inicialização em `MiscSaveBlock` estiver ausente, percorre as seis entradas de `gExtraSaveTable`, ignora Hall of Fame (ID 0) e inicializa os cinco saves restantes. O build também registra e valida essas seis associações de `initFunc`. A execução real ainda depende de compilar e ligar a cadeia de dependências de cada inicializador e os serviços DS que eles consultam.
- A entrada extra não espelhada de Hall of Fame (ID 0) e as entradas espelhadas (IDs 1..=5) já possuem rotas de persistência na sessão: `persist_hall_of_fame_save` e `persist_mirrored_extra_save`. A rota espelhada coordena payload, `currKey`, `oldKey`, `keyFlag` e a página `MiscSaveBlock` na mesma imagem transacional que Normal/Boxes. Ainda falta ligar essas rotas ao ciclo real de SaveData/FieldSystem.
- As gravações Arkeon por um mesmo caminho são serializadas por um bloqueio exclusivo do sistema operacional; o compare-and-replace verifica novamente o snapshot já dentro da seção protegida. Outros programas que modifiquem o arquivo sem respeitar o arquivo de lock não podem ser serializados pelo Arkeon, embora uma alteração detectada antes da troca seja recusada. O adaptador deve manter os saves em diretórios privados da aplicação.
- O arquivo lateral de lock não deve ser removido durante a execução: processos que aguardam nele precisam continuar referenciando o mesmo objeto de bloqueio.
- A seleção do caminho, diretório privado e perfil é responsabilidade do futuro adaptador de plataforma/launcher.
- A API ainda não está ligada ao bootstrap do jogo, ao `FieldSystem` ou a um ciclo automático de carregamento/gravação durante gameplay.
- Não há ainda gerenciador visual de perfis, slots, backups, importação ou organização dos saves.

## Verificação

Os testes sintéticos cobrem arquivo ausente, arquivo vazio, leitura dentro/fora do limite, duas substituições consecutivas, preservação do destino quando a troca falha, remoção do temporário, rejeição de snapshot obsoleto e disputa concorrente entre dois escritores que tentam gravar a mesma versão. A sessão também cobre staging/persistência da entrada Hall of Fame ID 0, validação das duas cópias e preservação do save principal. A CI run 1675 passou integralmente: Linux e Windows validaram formatação, testes do workspace (incluindo recuperação full-save), SaveTable, ABI C/Rust, Clippy e SVG; Android arm64 passou na configuração do NDK e na compilação cruzada do runtime e dos crates de compatibilidade. Nenhuma ROM, save real ou dado extraído é usado como fixture.

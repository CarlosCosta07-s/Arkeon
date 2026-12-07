# Persistência de arquivos de save

## Responsabilidades

O Arkeon separa duas camadas:

- `arkeon_pokeplatinum::save_data_file` interpreta o formato do jogo: setores, cópias primária/backup, footers, contadores, checksums e as regras de SaveData de Pokémon Platinum.
- `arkeon_engine::save_file_store::SaveFileStore` trata somente do arquivo completo no armazenamento privado escolhido pelo host/perfil.

O serviço de arquivo não interpreta bytes como SaveData. A camada `arkeon_engine::save_data_session::SaveDataFileSession` conecta esse arquivo ao leitor real de Platinum: monta o mapa com as 38 `sizeFunc` originais e reconstrói as cópias Normal/Boxes. A sessão preserva o relatório de integridade e não confunde leitura estrutural com uma partida saudável.

## Contrato implementado

- `read(maximum_bytes)` retorna `None` quando o arquivo não existe e recusa arquivos acima do limite informado pelo chamador. O limite também é verificado durante a leitura para detectar crescimento concorrente.
- `write_atomic(image)` cria o diretório pai, grava um temporário exclusivo ao lado do destino, escreve todos os bytes e chama `sync_all` antes de substituir o arquivo ativo.
- Linux e Android usam `rename` POSIX no mesmo diretório. Windows usa `MoveFileExW` com `MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH`.
- Um temporário que falha antes da troca é removido. O arquivo anterior não é aberto para escrita nem truncado durante a preparação.
- A camada não cria um segundo arquivo de backup: as cópias e footers redundantes internas de Platinum são responsabilidade do formato SaveData; backups e slots de usuário pertencem ao futuro gerenciador do aplicativo.

## Sessão de SaveData ligada ao arquivo

`SaveDataFileSession::open(path)` e `open_with_limit(path, maximum_bytes)`:

- lê o arquivo com limite defensivo;
- executa `build_upstream_save_data_page_map()`, que mede as 38 `sizeFunc` da revisão fixada de `pret/pokeplatinum`;
- chama o leitor `load_save_image` para selecionar as cópias e reconstruir Normal/Boxes;
- expõe `save_data()` e `into_save_data()`, permitindo transferir o corpo reconstruído para `GameRuntime`. Os testes exercitam a leitura de Coins pela página Player usando somente uma imagem sintética.

`persist_validated_image(candidate)` decodifica novamente a imagem candidata e só chama a substituição atômica quando o resultado de Normal/Boxes é `SaveDataLoadResult::Ok`. Uma imagem ausente, truncada, vazia, parcialmente válida ou incoerente não substitui o arquivo anterior.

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

Na revisão de 04/12/2026, Eidos HEAD `44ce859d5039dd8f17afd01de1aa5b829b4a0331`, foram consultados `sdk/save.h`, `sdk/plat_save.h`, `sdk/plat_save.c` e `sdk/save.c`. O comportamento observado é a gravação do arquivo inteiro em um temporário irmão, sincronização e substituição em uma única operação, com implementação de troca específica por sistema operacional.

O Arkeon implementa essa propriedade com Rust e uma chamada Win32 mínima isolada; não copia código, estruturas, scripts ou ferramentas do Eidos. A lógica de arquivo também não substitui as regras de salvamento de Pokémon Platinum.

## Limites atuais

- A sessão e o staging incremental são headless e testados com imagens/blocos sintéticos; não foram confrontados com um `.sav` real nem com uma sessão real do jogo/`FieldSystem`.
- O fluxo incremental cobre `SaveData_SaveBlock` e a recuperação completa cobre estados existentes `Ok`/`Corrupt`. O primeiro save de um jogo realmente novo (`Empty`/`fullSaveRequired`) ainda não foi implementado: é necessário executar as 38 `initFunc` originais de `gSaveTable` para preencher o corpo inicial antes de gerar os blocos.
- A entrada extra não espelhada de Hall of Fame (ID 0) já pode ser persistida pela sessão. Os IDs 1..=5 de `gExtraSaveTable` continuam pendentes: precisam de uma transação coordenada entre o payload espelhado, `currKey`, `oldKey`, `keyFlag` e a página `MiscSaveBlock`, junto com Normal/Boxes quando alterados.
- A comparação byte a byte detecta alterações que já ocorreram antes da checagem, mas ainda não há lock interprocesso. O host deve garantir um único escritor por caminho; uma escrita concorrente que aconteça entre a checagem e a troca atômica requer uma camada de coordenação.
- A seleção do caminho, diretório privado e perfil é responsabilidade do futuro adaptador de plataforma/launcher.
- A API ainda não está ligada ao bootstrap do jogo, ao `FieldSystem` ou a um ciclo automático de carregamento/gravação durante gameplay.
- Não há ainda gerenciador visual de perfis, slots, backups, importação ou organização dos saves.

## Verificação

Os testes sintéticos cobrem arquivo ausente, arquivo vazio, leitura dentro/fora do limite, duas substituições consecutivas, preservação do destino quando a troca falha e remoção do temporário. A sessão também cobre staging/persistência da entrada Hall of Fame ID 0, validação das duas cópias e preservação do save principal. A CI run 1675 passou integralmente: Linux e Windows validaram formatação, testes do workspace (incluindo recuperação full-save), SaveTable, ABI C/Rust, Clippy e SVG; Android arm64 passou na configuração do NDK e na compilação cruzada do runtime e dos crates de compatibilidade. Nenhuma ROM, save real ou dado extraído é usado como fixture.

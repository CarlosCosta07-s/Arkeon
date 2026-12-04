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

## Referência de comportamento

Na revisão de 04/12/2026, Eidos HEAD `44ce859d5039dd8f17afd01de1aa5b829b4a0331`, foram consultados `sdk/save.h`, `sdk/plat_save.h`, `sdk/plat_save.c` e `sdk/save.c`. O comportamento observado é a gravação do arquivo inteiro em um temporário irmão, sincronização e substituição em uma única operação, com implementação de troca específica por sistema operacional.

O Arkeon implementa essa propriedade com Rust e uma chamada Win32 mínima isolada; não copia código, estruturas, scripts ou ferramentas do Eidos. A lógica de arquivo também não substitui as regras de salvamento de Pokémon Platinum.

## Limites atuais

- A sessão de arquivo já entrega uma estrutura `ReconstructedSaveData` ao `GameRuntime`, mas isso ainda é headless e testado com dados sintéticos; não há sessão real do jogo/FieldSystem.
- A seleção do caminho, diretório privado e perfil é responsabilidade do futuro adaptador de plataforma/launcher.
- A API não serializa escritores entre processos. Até existir um serviço de sessão/lock, o host deve garantir um único escritor por caminho; duas gravações concorrentes continuam sendo imagens completas, mas a última troca vence.
- A sessão ainda não serializa de volta o corpo `ReconstructedSaveData` depois que páginas são alteradas. Não há um estágio completo para reconstruir footers/checksums de Normal/Boxes a partir da memória modificada.
- `persist_validated_image` aceita somente uma imagem completa já preparada por um estágio específico do formato Platinum; ainda não existe esse estágio para mutações do corpo principal.
- A API ainda não está ligada ao bootstrap do jogo, ao `FieldSystem` ou a um ciclo automático de carregamento/gravação durante gameplay.
- Não há ainda gerenciador visual de perfis, slots, backups, importação ou organização dos saves.

## Verificação

Os testes sintéticos cobrem arquivo ausente, arquivo vazio, leitura dentro/fora do limite, duas substituições consecutivas, preservação do destino quando a troca falha e remoção do temporário. A CI run 1640 passou em Linux e Windows: testes do workspace, SaveTable, ABI C/Rust, Clippy e SVG. A verificação Android arm64 da sessão e dos crates de runtime será registrada separadamente quando executada. Nenhuma ROM, save real ou dado extraído é usado como fixture.

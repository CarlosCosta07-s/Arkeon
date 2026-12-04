# Persistência de arquivos de save

## Responsabilidades

O Arkeon separa duas camadas:

- `arkeon_pokeplatinum::save_data_file` interpreta o formato do jogo: setores, cópias primária/backup, footers, contadores, checksums e as regras de SaveData de Pokémon Platinum.
- `arkeon_engine::save_file_store::SaveFileStore` trata somente do arquivo completo no armazenamento privado escolhido pelo host/perfil.

O serviço não interpreta bytes como SaveData e não declara uma imagem válida. O chamador precisa construir ou validar a imagem com a camada de Pokémon Platinum antes de persistir.

## Contrato implementado

- `read(maximum_bytes)` retorna `None` quando o arquivo não existe e recusa arquivos acima do limite informado pelo chamador. O limite também é verificado durante a leitura para detectar crescimento concorrente.
- `write_atomic(image)` cria o diretório pai, grava um temporário exclusivo ao lado do destino, escreve todos os bytes e chama `sync_all` antes de substituir o arquivo ativo.
- Linux e Android usam `rename` POSIX no mesmo diretório. Windows usa `MoveFileExW` com `MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH`.
- Um temporário que falha antes da troca é removido. O arquivo anterior não é aberto para escrita nem truncado durante a preparação.
- A camada não cria um segundo arquivo de backup: as cópias e footers redundantes internas de Platinum são responsabilidade do formato SaveData; backups e slots de usuário pertencem ao futuro gerenciador do aplicativo.

## Referência de comportamento

Na revisão de 04/12/2026, Eidos HEAD `44ce859d5039dd8f17afd01de1aa5b829b4a0331`, foram consultados `sdk/save.h`, `sdk/plat_save.h`, `sdk/plat_save.c` e `sdk/save.c`. O comportamento observado é a gravação do arquivo inteiro em um temporário irmão, sincronização e substituição em uma única operação, com implementação de troca específica por sistema operacional.

O Arkeon implementa essa propriedade com Rust e uma chamada Win32 mínima isolada; não copia código, estruturas, scripts ou ferramentas do Eidos. A lógica de arquivo também não substitui as regras de salvamento de Pokémon Platinum.

## Limites atuais

- A API ainda não está conectada ao bootstrap SaveData ou ao `GameRuntime`.
- A seleção do caminho, diretório privado e perfil é responsabilidade do futuro adaptador de plataforma/launcher.
- A API não serializa escritores entre processos. Até existir um serviço de sessão/lock, o host deve garantir um único escritor por caminho; duas gravações concorrentes continuam sendo imagens completas, mas a última troca vence.
- Não há ainda gerenciador visual de perfis, slots, backups, importação ou organização dos saves.

## Verificação

Os testes sintéticos cobrem arquivo ausente, arquivo vazio, leitura dentro/fora do limite, duas substituições consecutivas, preservação do destino quando a troca falha e remoção do temporário. A CI do workspace executa esses testes em Linux e Windows; a etapa Android arm64 compila o crate para o alvo móvel. Nenhuma ROM, save real ou dado extraído é usado como fixture.

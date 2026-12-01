# Auditoria da cadeia de SaveData para Coins

## Revisão upstream examinada

- Repositório: https://github.com/pret/pokeplatinum
- Revisão: `79f40c44924565dc1e88a498db9728f633dabe01`
- Atribuição e condição de uso: [UPSTREAM_ATTRIBUTION.md](UPSTREAM_ATTRIBUTION.md)

Esta auditoria usa somente a estrutura e as funções da descompilação nessa revisão. Nenhuma ROM, arquivo de save, dump de página ou dado extraído foi adicionado ao Arkeon.

## Caminho do saldo de moedas

O campo de moedas não é um objeto independente no save. Ele pertence à estrutura `PlayerSave`:

- `include/save_player.h` declara `PlayerSave` com `Options`, `TrainerInfo`, `u16 coins`, `PlayTime` e dois bytes de padding final.
- `src/save_player.c` implementa `SaveData_GetCoins`. A função obtém `PlayerSave *` chamando `SaveData_SaveTable(saveData, SAVE_TABLE_ENTRY_PLAYER)` e retorna o endereço de `state->coins`.
- `Player_Init` limpa a estrutura e inicializa opções, treinador, moedas e tempo de jogo; a inicialização de moedas delega a `Coins_Init`.

O ID `SAVE_TABLE_ENTRY_PLAYER` é 1, mas isso não torna a página do jogador fixa no arquivo do cartucho ou no arquivo bruto de save.

## Como o endereço da página é calculado

A resolução segue esta cadeia:

1. `SaveData_GetCoins` solicita a entrada Player.
2. `SaveData_SaveTable` usa `saveData->pageInfo[saveTableID].location` para selecionar bytes dentro de `saveData->body.data`.
3. `SavePageInfo_Init`, em `src/savedata.c`, constrói `pageInfo` em runtime a partir de `gSaveTable`.
4. `gSaveTable`, em `src/savedata/save_table.c`, enumera todas as tabelas, seus blocos, funções de tamanho e inicializadores.
5. `SaveTableEntry_BodySize` chama cada `sizeFunc`, arredonda o tamanho e reserva os quatro bytes adicionais exigidos pela estrutura de página. `SavePageInfo_Init` acumula esses tamanhos e acrescenta um `SaveBlockFooter` nas fronteiras entre blocos.

A posição de Player depende, portanto, dos tamanhos calculados para as entradas anteriores. Um offset fixo derivado apenas de `SAVE_TABLE_ENTRY_PLAYER = 1` não é suficiente. O Arkeon ainda precisa obter e testar o layout completo da tabela com os contratos e alinhamentos da revisão fixada.

## Modelo de blocos e setores

A estrutura upstream informa:

- `SaveDataBody.data` tem `SAVE_SECTOR_SIZE * SAVE_PAGE_MAX` bytes;
- `SAVE_SECTOR_SIZE` é `0x1000` e `SAVE_PAGE_MAX` é 32;
- os blocos Normal e Boxes são agrupados por `SaveBlockInfo`, com tamanho, início e quantidade de setores;
- há cópias primária e backup: `PRIMARY_SECTOR_START = 0` e `BACKUP_SECTOR_START = 64`;
- cada `SaveBlockFooter` contém contadores, tamanho, assinatura, ID do bloco e checksum;
- `SaveData_LoadCheck` e as rotinas de footer verificam as cópias e seus contadores/checksums antes de decidir qual conteúdo restaurar.

Assim, interpretar o arquivo bruto como se fosse diretamente a memória `SaveData`, ou ler `coins` em um offset fixo do início do arquivo, não reproduz o contrato original. A camada de dados precisa reconstruir o corpo e suas tabelas a partir dos blocos válidos.

## Layout PlayerSave medido e visualização da página

Foi adicionado um probe C que inclui diretamente `save_player.h` da revisão upstream e mede `sizeof(PlayerSave)`, `_Alignof(PlayerSave)` e os offsets dos campos relevantes. A representação Rust `#[repr(C)]` é verificada contra esses valores por testes executados em Linux x64 e Windows x64; o mesmo probe compila e liga para Android arm64.

Valores confirmados nos testes host:

| Propriedade | Valor |
| --- | ---: |
| `sizeof(PlayerSave)` | 44 bytes |
| `_Alignof(PlayerSave)` | 4 bytes |
| `options` | 0 |
| `info` (TrainerInfo) | 4 |
| `coins` | 36 (`0x24`) |
| `playTime` | 38 (`0x26`) |
| `padding_2A` | 42 (`0x2A`) |

`PlayerSaveView` aceita somente uma fatia com pelo menos 44 bytes e recusa qualquer divergência entre o layout C medido e o layout Rust. Sua leitura e escrita little-endian alteram exclusivamente os dois bytes de coins, validando o limite de 50.000. `GameRuntime` pode restaurar o estado econômico a partir de uma página já isolada e escrever o saldo de volta nela.

Essa visualização não identifica a página Player no arquivo bruto, não valida os footers, checksums, setores ou cópias de backup, e não deve ser usada diretamente sobre o início de um arquivo .sav.

## Limites atuais da integração

`arkeon-pokeplatinum` compila a unidade original `src/coins.c`. `arkeon-engine::GameRuntime` aceita uma página PlayerSave já isolada durante `LoadingGameData`, restaura o saldo a partir do campo coins e pode atualizá-lo na mesma página antes que a camada SaveData conclua a serialização.

Ainda não existe:
- parser do arquivo bruto de save ou dos blocos Normal/Boxes;
- validação de footers, contadores, CRC e seleção da cópia primária/backup;
- cálculo do offset de Player a partir da tabela completa `gSaveTable` e de `pageInfo`;
- serialização transacional da página para o arquivo de save;
- integração dos chamadores de scripts, inicialização do campo, boot ou jogabilidade.

## Próximos passos de implementação

1. Reproduzir em Rust o cálculo de `SaveTableEntry_BodySize` e `SavePageInfo_Init`, usando tamanhos de entradas derivados e verificados contra o upstream.
2. Implementar parser limitado para os blocos Normal/Boxes, footers, contadores e CRC, com fixtures sintéticas.
3. Validar seleção entre cópias primária e backup e rejeitar páginas sobrepostas, fora dos limites ou com checksums inválidos.
4. Extrair a página Player por `pageInfo`, passar a fatia validada ao `GameRuntime` e testar leitura/escrita sintética ponta a ponta.
5. Adicionar escrita transacional e recalcular checksums somente depois que o caminho de SaveData e suas regras forem reproduzidos.

ROMs, saves reais e dados extraídos permanecem fora do Git, CI e releases. Testes usam buffers sintéticos que não reproduzem dados proprietários de uma partida.

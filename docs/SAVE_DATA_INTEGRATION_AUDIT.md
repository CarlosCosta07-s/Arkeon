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

## Integração já existente e limite atual

`arkeon-pokeplatinum` compila a unidade original `src/coins.c`. `arkeon-engine::GameRuntime` aceita um valor `u16` já decodificado durante `LoadingGameData` e exige que o estado econômico esteja presente antes de `Ready`.

Esse contrato é intencionalmente estreito:

- o runtime não abre nem interpreta um arquivo de save;
- ainda não existe um parser dos blocos Normal/Boxes, dos footers ou dos checksums;
- o runtime não calcula `pageInfo` nem chama `SaveData_GetCoins`;
- alterações na carteira ainda não são serializadas ou persistidas;
- a leitura/escrita real de SaveData permanece pendente.

## Próximos passos de implementação

1. Reproduzir em Rust o cálculo de `SaveTableEntry_BodySize` e `SavePageInfo_Init`, usando tamanhos de entradas derivados e verificados contra o upstream.
2. Obter o layout C/ABI de `SystemData` e `PlayerSave` por uma prova de compilação controlada; não presumir offsets apenas por inspeção textual.
3. Implementar parser limitado para os blocos Normal/Boxes, footers, contadores e CRC, com fixtures sintéticas.
4. Validar seleção entre cópias primária e backup e rejeitar páginas sobrepostas, fora dos limites ou com checksums inválidos.
5. Expor o campo `PlayerSave.coins` ao `GameRuntime` e persistir alterações apenas após um caminho de escrita transacional testado.

ROMs, saves reais e dados extraídos permanecem fora do Git, CI e releases. Testes usam buffers sintéticos que não reproduzem dados proprietários de uma partida.

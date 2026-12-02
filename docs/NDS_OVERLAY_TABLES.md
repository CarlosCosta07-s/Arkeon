# Tabelas de overlays ARM9/ARM7 do Nintendo DS

## Formato do cabeçalho

O cabeçalho NDS contém duas regiões opcionais de metadados:

| Processador | Offset do endereço da tabela | Offset do tamanho |
| --- | ---: | ---: |
| ARM9 | \`0x50\` | \`0x54\` |
| ARM7 | \`0x58\` | \`0x5C\` |

O tamanho é expresso em bytes. Zero significa que aquela tabela está ausente.

## Registro de overlay

Cada registro ocupa exatamente 32 bytes e contém oito palavras little-endian de 32 bits:

| Offset | Campo | Significado |
| ---: | --- | --- |
| \`0x00\` | \`id\` | Identificador lógico do overlay |
| \`0x04\` | \`ram_address\` | Endereço inicial de destino |
| \`0x08\` | \`ram_size\` | Tamanho do segmento carregado |
| \`0x0C\` | \`bss_size\` | Tamanho da área BSS a zerar |
| \`0x10\` | \`static_init_start\` | Início da região de inicialização estática |
| \`0x14\` | \`static_init_end\` | Fim da região de inicialização estática |
| \`0x18\` | \`file_id\` | Índice da entrada de payload na FAT |
| \`0x1C\` | \`compressed_size_and_flags\` | Tamanho comprimido (24 bits inferiores) e flags (byte superior) |

No último word:
- \`compressed_size = word & 0x00FF_FFFF\`;
- \`flags = word >> 24\`;
- bit 0 das flags indica payload BLZ comprimido;
- bit 1 solicita verificação de hash.

Os bits restantes são preservados no byte de flags. Não são reinterpretados sem uma referência específica.

## Implementação atual do Arkeon

O parser original do Arkeon está em \`crates/nds-format/src/overlay.rs\`. O leitor \`NitroFs\` lê os quatro campos do cabeçalho, valida as regiões e expõe:
- \`arm9_overlays()\`;
- \`arm7_overlays()\`;
- \`overlays(OverlayProcessor)\`.

A validação rejeita:
- tamanhos que não sejam múltiplos de 32 bytes;
- tabelas acima do limite defensivo de 4 MiB;
- intervalos fora da imagem NDS;
- sobreposição entre FNT, FAT, tabela ARM9 e tabela ARM7;
- IDs de overlay repetidos dentro da mesma tabela;
- File IDs fora da FAT;
- overflow na soma de endereço RAM + código + BSS.

Os registros permanecem na ordem original do cartucho e a consulta por ID não presume IDs contíguos. Uma tabela ausente é representada como tabela vazia.

Os testes são sintéticos: verificam leitura dos offsets no cabeçalho, decodificação do último word, IDs não contíguos, ARM7 vazio, limites RAM, referências FAT, tamanho inválido e sobreposição. Nenhum payload de overlay ou dado de jogo foi adicionado ao repositório.

## Limites desta etapa

Esta implementação lê apenas os metadados. Ela **não**:
- lê nem descomprime o payload BLZ;
- valida hash do payload;
- copia o segmento para RAM ou limpa BSS;
- aplica as regiões de inicialização estática;
- registra, inicia, descarrega ou sincroniza overlays;
- implementa \`FS_LoadOverlayInfo\`, \`FS_LoadOverlayImage\`, \`FS_LoadOverlayImageAsync\`, \`FS_WaitAsync\` ou \`FS_StartOverlay\`.

O payload é identificado pelo \`file_id\` e continua disponível para leitura sob demanda pela FAT. O carregador de overlay precisa ser uma etapa posterior, integrada ao contrato real de memória, execução de código e sincronização de Platinum. A simples presença dos metadados não significa que o jogo ou qualquer overlay já possa ser executado.

## Referência de formato

O layout foi conferido contra o formato público de tabela NDS: cabeçalho com offsets separados para ARM9/ARM7, registros de oito palavras e o último word dividido em tamanho de 24 bits e flags de 8 bits. O Eidos continua sendo referência de comportamento de runtime, não fonte de código ou parser para esta implementação.

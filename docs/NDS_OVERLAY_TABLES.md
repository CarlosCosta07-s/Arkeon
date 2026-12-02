# Tabelas de overlays ARM9/ARM7 do Nintendo DS

## Formato do cabeçalho

O cabeçalho NDS contém duas regiões opcionais de metadados:

| Processador | Offset do endereço da tabela | Offset do tamanho |
| --- | ---: | ---: |
| ARM9 | `0x50` | `0x54` |
| ARM7 | `0x58` | `0x5C` |

O tamanho é expresso em bytes. Zero significa que aquela tabela está ausente.

## Registro de overlay

Cada registro ocupa exatamente 32 bytes e contém oito palavras little-endian de 32 bits:

| Offset | Campo | Significado |
| ---: | --- | --- |
| `0x00` | `id` | Identificador lógico do overlay |
| `0x04` | `ram_address` | Endereço inicial de destino |
| `0x08` | `ram_size` | Tamanho do segmento carregado |
| `0x0C` | `bss_size` | Tamanho da área BSS a zerar |
| `0x10` | `static_init_start` | Início da região de inicialização estática |
| `0x14` | `static_init_end` | Fim da região de inicialização estática |
| `0x18` | `file_id` | Índice da entrada de payload na FAT |
| `0x1C` | `compressed_size_and_flags` | Tamanho comprimido (24 bits inferiores) e flags (byte superior) |

No último word:
- `compressed_size = word & 0x00FF_FFFF`;
- `flags = word >> 24`;
- bit 0 das flags indica payload BLZ comprimido;
- bit 1 é a flag AUTH do NitroSDK, associada à autenticação do overlay.

O código NitroSDK fixado compara um HMAC com uma tabela de digests em determinados perfis MultiBoot; a flag por si só não significa que o Arkeon já verificou o payload. Os bits restantes são preservados no byte de flags.

## Implementação atual do Arkeon

O parser original do Arkeon está em `crates/nds-format/src/overlay.rs`. O leitor `NitroFs` lê os quatro campos do cabeçalho, valida as regiões e expõe:
- `arm9_overlays()`;
- `arm7_overlays()`;
- `overlays(OverlayProcessor)`.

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

## Preparação do payload no Arkeon

`NitroFs::read_overlay_payload(processor, overlay_id, maximum_stored_size, maximum_output_size)`:
- localiza a entrada pelo processador e ID lógico;
- consulta o tamanho real da entrada FAT indicada por `file_id`;
- escolhe o número de bytes a ler conforme o contrato NitroSDK: `compressed_size` quando a flag BLZ está ativa, ou `ram_size` quando não está;
- rejeita quando esse comprimento ultrapassa a entrada FAT ou o limite fornecido;
- lê exatamente o trecho requerido, sob demanda;
- chama o decoder BLZ quando a flag bit 0 está ativa;
- rejeita saídas expandidas acima do limite;
- devolve `NdsOverlayPayload` com os metadados originais, o tamanho armazenado, os bytes e indicadores explícitos.

O resultado informa:
- `was_decompressed`: se o trailer realmente indicou expansão, e não apenas se a flag estava marcada;
- `matches_declared_ram_size`: se o número de bytes preparados coincide com `ram_size`;
- `requires_authentication`: se a flag AUTH está ativa; isso não significa que o HMAC foi calculado ou validado.

O campo `compressed_size` controla quantos bytes o serviço lê quando a flag BLZ está ativa; ele não é tratado como tamanho total da extensão FAT. Sem compressão, o tamanho lido é `ram_size`. O Arkeon verifica que o comprimento solicitado cabe na entrada FAT, mas ainda preserva o tamanho real da extensão separadamente. Dados anexados ou trailers podem fazer o tamanho preparado diferir de `ram_size`; nesse caso o indicador de correspondência fica falso.

## Ciclo de vida NitroSDK auditado para Platinum

A revisão do NitroSDK usada pelo build de Platinum está fixada em `eaae40f199c0a8827947afbc33227b6ba2f9d45c`. Os headers e a implementação em `include/nitro/fs/overlay.h` e `libraries/fs/src/fs_overlay.c` mostram a sequência:

1. `FS_LoadOverlayInfo` lê o `FSOverlayInfoHeader` correspondente ao ID e processador, resolve o File ID e guarda a região física de arquivo.
2. `FS_LoadOverlayImage` ou `FS_LoadOverlayImageAsync` seleciona a quantidade a ler: `compressed_size` quando COMP está ativo, caso contrário `ram_size`. Antes da leitura chama `FS_ClearOverlayImage`, que invalida caches quando aplicável e zera a região BSS após o segmento de imagem.
3. A variante assíncrona lê para `ram_address` e exige que o chamador aguarde a conclusão do FSFile antes de iniciar o overlay.
4. `FS_StartOverlay` executa a autenticação HMAC apenas no perfil em que a política MultiBoot exige; em seguida, expande BLZ quando COMP está ativo, faz a manutenção de cache e executa cada ponteiro entre `sinit_init` e `sinit_init_end`.
5. `FS_EndOverlay` executa a cadeia de destrutores pertencente à região. `FS_UnloadOverlayImage` e `FS_UnloadOverlay` têm responsabilidades próprias de encerramento/descarregamento.

Links para os arquivos do SDK na revisão fixada:
- [overlay.h](https://github.com/ntrtwl/NitroSDK/blob/eaae40f199c0a8827947afbc33227b6ba2f9d45c/include/nitro/fs/overlay.h)
- [fs_overlay.c](https://github.com/ntrtwl/NitroSDK/blob/eaae40f199c0a8827947afbc33227b6ba2f9d45c/libraries/fs/src/fs_overlay.c)

O Arkeon não copia essas implementações. Esses comportamentos definem os contratos que a implementação própria ainda precisa cobrir: autenticação condicional, armazenamento virtual de imagem, BSS, BLZ na região RAM, caches, callbacks estáticos, destrutores e espera assíncrona.

## Preflight do layout de imagem

Depois de ler/expandir o payload, `NdsOverlayPayload::validate_image_layout()` verifica:
- a quantidade de bytes é exatamente `ram_size`;
- `sinit_init` e `sinit_init_end` são ambos zero (lista vazia) ou ambos formam uma faixa ordenada dentro da imagem inicializada;
- os endereços da faixa estática têm alinhamento de quatro bytes;
- a faixa BSS é calculada como offsets `ram_size..ram_size+bss_size`.

O resultado `NdsOverlayImagePlan` contém os bytes de imagem e offsets relativos para BSS e inicializadores. É apenas um plano de preflight: nenhum endereço é desreferenciado, nenhuma RAM é alocada, nenhum BSS é limpo e nenhum callback é invocado. A flag `requires_authentication` é propagada ao plano para que a camada de runtime possa aplicar a política AUTH/HMAC apropriada antes da utilização.

Testes sintéticos cobrem tamanho correto/incorreto, BSS, faixa de inicializadores estáticos vazia/válida, endereços fora da imagem e desalinhamento.

## Buffer de staging hospedeiro

Depois do preflight, `NdsOverlayImagePlan::materialize_staging_buffer(maximum_total_size)` pode montar um buffer em memória hospedeira com:
- os bytes de imagem exatamente no comprimento `ram_size`;
- os bytes de BSS preenchidos com zero até `ram_size + bss_size`;
- os offsets dos inicializadores estáticos preservados, sem desreferenciar nem chamar funções;
- a flag AUTH ainda marcada como exigência, sem alegar HMAC validado.

A reserva verifica o tamanho total antes de alocar e retorna erro quando excede o limite configurado ou quando a reserva falha. O objeto `NdsOverlayStagedImage` oferece fatias separadas para imagem e BSS para testes e integração futura.

Este buffer ainda é apenas memória de dados do host. Ele não tem endereço de memória virtual DS, permissões de execução, manutenção de cache, sincronização de threads ou vínculo com o scheduler Nitro OS.

## Limites desta etapa

O preflight de layout **não**:
- calcula nem verifica o HMAC exigido pela flag AUTH em perfis MultiBoot;
- copia o segmento para RAM nem limpa BSS;
- aplica as regiões de inicialização estática;
- registra, inicia, descarrega ou sincroniza overlays;
- implementa `FS_LoadOverlayInfo`, `FS_LoadOverlayImage`, `FS_LoadOverlayImageAsync`, `FS_WaitAsync` ou `FS_StartOverlay`.

O payload devolvido é apenas uma representação de bytes preparada para diagnóstico e validação. Não é uma região de memória executável e não deve ser entregue a um processador virtual enquanto o hash exigido, o tamanho RAM, a política de BSS, os inicializadores estáticos e a sincronização Nitro OS não estiverem tratados.

## Referência de formato

O layout foi conferido contra o formato público de tabela NDS: cabeçalho com offsets separados para ARM9/ARM7, registros de oito palavras e o último word dividido em tamanho de 24 bits e flags de 8 bits. O Eidos continua sendo referência de comportamento de runtime, não fonte de código ou parser para esta implementação.

# Auditoria de recursos da ROM local

## Escopo e privacidade

Esta auditoria foi executada localmente sobre a ROM Pokémon Platinum USA Rev. 1 fornecida nesta conversa. O arquivo da ROM e os membros extraídos permaneceram em `/mnt/data` e em memória durante a análise; nenhum deles foi enviado ao GitHub, CI ou incluído neste repositório.

A auditoria de estrutura foi feita com um leitor local independente. Os testes Rust do Arkeon continuam usando fixtures sintéticas; a validação do leitor Rust diretamente contra a ROM local permanece pendente.

## Inventário NitroFS

| Campo | Valor observado |
| --- | ---: |
| Tamanho da imagem | 134.217.728 bytes (128 MiB) |
| Código do jogo | `CPUE` |
| Revisão no cabeçalho | 1 |
| Offset FNT | `0x431000` |
| Tamanho FNT | `0x1BB4` |
| Offset FAT | `0x432C00` |
| Tamanho FAT | `0xE70` |
| Entradas FAT | 462 |
| Diretórios FNT visitados | 89 |
| Arquivos nomeados no FNT | 340 |

Os 89 diretórios foram alcançados a partir da raiz, e os 340 caminhos nomeados apontaram para IDs FAT distintos.

## Inventário NARC

- Arquivos NARC identificados no NitroFS: 215.
- Membros listados nas tabelas BTAF: 53.526.
- Os 215 arquivos examinados apresentaram a ordem de chunks `BTAF`, `BTNF`, `GMIF`.
- Nenhum dos 215 arquivos apresentou chunk truncado, faixa GMIF inválida ou divergência entre o tamanho declarado e o fim dos chunks na auditoria local.

O parser Rust do Arkeon tem testes sintéticos para BTAF/GMIF e limites; a varredura da ROM acima foi uma confirmação local independente, não uma execução do binário Rust contra a ROM.

## Assinaturas iniciais encontradas nos membros

A contagem abaixo considera somente o primeiro byte de cada membro NARC. É um inventário de candidatos, **não** uma classificação definitiva de compressão:

| Primeiro byte | Membros |
| --- | ---: |
| `0x10` | 2.802 |
| `0x11` | 224 |
| `0x30` | 72 |
| `0x24` | 516 |
| `0x28` | 106 |

Um byte isolado pode coincidir com o início de uma estrutura não comprimida. A análise dos 2.802 membros que começam com `0x10` encontrou 2.462 fluxos que passam pela descompressão LZ10 e produzem uma das seguintes assinaturas Nitro reconhecidas:

| Assinatura no arquivo | Formato lógico | Membros |
| --- | --- | ---: |
| `RGCN` | NCGR — gráficos/tile data | 1.291 |
| `RCSN` | NSCR — mapas de tiles | 466 |
| `RECN` | NCER — células/OAM | 353 |
| `RNAN` | NANR — animações | 352 |

Os 340 candidatos restantes não passaram pelo decodificador LZ10. Todos os 2.462 resultados foram também verificados como contêineres Nitro completos: marcador FF FE, versão, tamanho declarado, cabeçalho de 16 bytes, contador de seções e limites sequenciais de cada seção. As quatro assinaturas usam a forma invertida dos identificadores Nitro G2D.

Entre os 1.291 NCGR (`RGCN`) foram verificados 1.291 blocos `RAHC` válidos, todos com offset de pixels 24 e dados dentro da seção. 1.134 arquivos possuem apenas RAHC; 157 possuem uma segunda seção `SOPC`. A profundidade aparece como 3 (4bpp) em 1.214 arquivos e 4 (8bpp) em 77. Em 963, ambas as dimensões são `0xFFFF` (buffer sem dimensões fixas); os outros 328 declaram dimensões positivas. Para todos os arquivos com dimensões fixas, o tamanho de pixels bate com `largura_tiles × altura_tiles × 32` bytes em 4bpp ou `× 64` em 8bpp. Os valores de mapeamento e flags foram preservados sem inferir significados não confirmados. <https://ds-pokemon-hacking.github.io/docs/universal/resources/nitro/>

Dos 224 membros que começam com `0x11`, 205 foram rejeitados pela validação estrutural. Os 19 restantes produziram somente buffers curtos de zeros quando interpretados como LZ11; são tratados como colisões de assinatura, não como evidência de recursos LZ11 reais no cartucho. A API ainda suporta LZ11 genericamente e possui testes sintéticos, mas nenhum recurso LZ11 real foi confirmado nesta amostra.

O crate `arkeon-cartridge` agora oferece um decodificador RLE Nintendo genérico (`0x30`), com limite obrigatório de saída, validação de truncamento, suporte a blocos literais/repetidos e indicação de padding. A API está coberta por fixtures sintéticas; ela não classifica recursos automaticamente. Na amostra auditada, nenhum dos 72 candidatos `0x30` foi confirmado como recurso RLE válido, portanto não há evidência de uso desse formato nos recursos de Platinum examinados. Os bytes `0x24` (516 membros) e `0x28` (106 membros) continuam sem classificação Huffman confirmada.

Um exemplo concreto da amostra é `/application/custom_ball/data/cb_data.narc`, membro 0: 92 bytes armazenados, 89 consumidos pelo LZ10, 3 bytes de padding, 111 bytes descomprimidos, assinatura `RNAN` e três seções: `KNBA` (60 bytes), `LBAL` (23 bytes) e `TXEU` (12 bytes). O scanner local independente confirmou o tamanho e os limites das seções; o CLI Rust agora oferece o mesmo caminho de inspeção, mas ainda precisa ser executado pelo usuário contra sua ROM local para validar o parser Rust com esse arquivo real.

Por isso, a API LZ do Arkeon é explícita: o chamador escolhe executar a descompressão, e o cabeçalho e o fluxo precisam passar pela validação. O limite máximo de saída é obrigatório, e o resultado informa quantos bytes comprimidos foram consumidos e quantos sobraram como padding. O CLI oferece `--inspect-narc-member <caminho> <índice> --decompress-lz` e `--decompress-rle` para aplicar a rotina escolhida a um membro; não tenta decodificar todos os membros automaticamente.

## Leitor NCLR no Arkeon

O módulo `nclr.rs` valida `RLCN/TTLP` e o mapa opcional `PMCP`. São suportados os quatro layouts observados: uma paleta de 16 cores (`0x000A0004`), até 16 paletas de 16 cores (`0x3`), uma paleta de 256 cores (`0x4`) e até 16 paletas de 256 cores (`0x100000004`). O bloco físico de cores é delimitado pelo offset e pelo fim do payload PLTT. Quando PMCP está presente, seu contador deve corresponder à quantidade física de paletas, e cada índice de destino precisa ser único e estar dentro do limite do layout.

A ROM contém 4.230 NCLR: 3.748 só com TTLP e 482 com PMCP. Nos 482 casos PMCP, o marcador observado é `0xBEEF`, o offset da lista é 8 e os mapas têm índices válidos e únicos. Em 382 arquivos, `lengthDataColor` contém o complemento da capacidade máxima menos o tamanho físico; em 98 corresponde ao tamanho físico; em 2 os valores coincidem nos dois cálculos. Por isso o leitor preserva o valor bruto e classifica sua interpretação, sem usá-lo sozinho para fatiar o bloco.

As cores são expostas como palavras BGR555 e como componentes RGB5. O bit superior é preservado como dado bruto, sem assumir que representa alpha universalmente. A conversão inicial para RGB8 usa deslocamento de três bits por componente conforme a documentação consultada. <https://ds-pokemon-hacking.github.io/docs/universal/resources/nitro/graphics_2d/file_nclr/> <https://ds-pokemon-hacking.github.io/docs/universal/resources/nitro/graphics_2d/section_pltt/> <https://ds-pokemon-hacking.github.io/docs/universal/resources/nitro/graphics_2d/section_pcmp/>

## Leitor NCGR no Arkeon

O módulo `ncgr.rs` interpreta o contêiner `RGCN` e a primeira seção `RAHC`. Ele preserva dimensões, profundidade, os dois campos brutos de mapeamento, flags e o intervalo dos pixels. Quando a segunda seção é `SOPC`, ela é exposta como seção opcional bruta, sem tentar interpretar seus campos. Os bytes de pixels são uma fatia zero-copy do recurso descomprimido. `decode_pixel_indices()` expande 4bpp em dois índices por byte (nibble baixo primeiro) e 8bpp em um índice por byte. Ainda não aplica NCLR, não ordena tiles para a tela e não converte para RGBA.

A especificação consultada descreve `RAHC` como um cabeçalho de 24 bytes com linhas e colunas de tiles, profundidade, campos de mapeamento, flags, tamanho e offset dos pixels. Os códigos observados 3 e 4 representam 4bpp e 8bpp. A referência de layout confirma que, em 4bpp, cada byte armazena dois índices e o nibble baixo corresponde ao primeiro pixel. A regra para dimensões `0xFFFF` e a seção opcional `SOPC` foram conferidas também contra a amostra local. <https://ds-pokemon-hacking.github.io/docs/universal/resources/nitro/graphics_2d/section_char/> <https://reverseengineering.wiki/index.php/Fact%3ANitro_graphics_files_%28NCGR%2C_NCLR%2C_NSCR%29/struct/NCGR_RAHC_section>

## Reproduzir exemplos NCLR no Arkeon

Dois membros da ROM foram selecionados para cobrir os dois caminhos de paleta, ambos armazenados sem compressão LZ:

```bash
cargo run -p arkeon -- "Pokemon - Platinum Version (USA) (Rev 1).nds" --inspect-narc-member /application/balloon/graphic/balloon_gra.narc 4
cargo run -p arkeon -- "Pokemon - Platinum Version (USA) (Rev 1).nds" --inspect-narc-member /application/balloon/graphic/balloon_gra.narc 27
```

Resultados previstos pela leitura local independente:

| Membro | Estrutura | Paletas | lengthDataColor | Bytes físicos | PMCP |
| --- | --- | ---: | ---: | ---: | --- |
| 4 | layout 16 × 16 cores | 16 | 512 | 512 | ausente |
| 27 | layout até 16 × 16 cores | 1 | 480 | 32 | marcador BEEF; slot 0 |

O segundo caso demonstra por que o campo declarado não pode ser usado isoladamente como comprimento físico: 480 representa a capacidade restante (512 − 32), enquanto 32 bytes estão presentes após o offset de dados. A validação do CLI Rust com a ROM real continua pendente até a execução local desses comandos.

## Implementação de descompressão no Arkeon

O crate `arkeon-cartridge` agora inclui:
- LZ10 (`0x10`): flags MSB-first, literais e referências de dois bytes;
- LZ11 (`0x11`): referências de dois, três e quatro bytes e tamanho estendido de 32 bits;
- cópia de referência com sobreposição, como exigido pelo formato;
- validação de distância, truncamento e limite de memória de saída;
- indicação de bytes finais não consumidos, sem tratá-los automaticamente como erro.

O decodificador RLE genérico está implementado e recebe somente fixtures sintéticas nesta etapa; os candidatos `0x30` da amostra continuam sem confirmação como recursos RLE reais. A ferramenta CLI permite testar explicitamente um membro escolhido com `--decompress-rle`, sem varredura automática. Huffman continua pendente: os candidatos `0x24` e `0x28` precisam de classificação estrutural e testes próprios antes de serem tratados como formatos confirmados.

## Referências técnicas externas

- [Nintendo LZ77 (LZ10 e LZ11) — ReverseEngineering.wiki](https://reverseengineering.wiki/index.php/Format%3ANintendo_LZ77_%28LZ10_and_LZ11%29)
- [DS Compression — DQIX Wiki](https://github.com/DQIX/wiki/blob/main/DS-Compression.md)

Essas referências foram usadas para confirmar a organização de flags, o formato de referências e o comportamento de padding. Nenhum código dessas páginas ou de projetos associados foi transplantado.

## Reproduzir o exemplo no Arkeon

Com a ROM local em um caminho acessível e o workspace compilado, execute na raiz do repositório:

```bash
cargo run -p arkeon -- "Pokemon - Platinum Version (USA) (Rev 1).nds" --inspect-narc-member /application/custom_ball/data/cb_data.narc 0 --decompress-lz
```

Para o membro de referência, a varredura local independente prevê:
- formato LZ10;
- 92 bytes armazenados;
- 89 bytes consumidos e 3 bytes finais de padding;
- 111 bytes descomprimidos;
- tipo Nitro NANR (`RNAN`);
- seções `KNBA` (60 bytes), `LBAL` (23 bytes) e `TXEU` (12 bytes).

Essa previsão ainda não é uma validação do parser Rust com a ROM real. A caixa de seleção abaixo só deve ser marcada depois de executar o comando localmente e conferir a saída.

## Próximas verificações

- [ ] Executar o leitor e os decodificadores Rust diretamente na ROM local do usuário, sem mover a ROM para CI.
- [ ] Comparar tamanhos declarados e conteúdo descomprimido de amostras LZ10/LZ11 selecionadas.
- [ ] Identificar os formatos reais dos candidatos RLE/Huffman.
- [ ] Ligar a leitura/descompressão ao cache privado e versionado, ainda fora de Git.

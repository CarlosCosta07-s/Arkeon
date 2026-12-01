# Decodificação Huffman Nintendo DS

## Escopo

O módulo `crates/nds-format/src/huffman.rs` implementa um decodificador genérico para os dois formatos Huffman usados pelo Nintendo DS:

- `0x24`: símbolos de 4 bits;
- `0x28`: símbolos de 8 bits.

A função pública é `decompress_nintendo_huffman(input, maximum_output_size)`. A descompressão é explícita: o leitor não infere que um arquivo está comprimido somente porque seu primeiro byte coincide com uma assinatura conhecida.

## Estrutura do fluxo

O formato documentado contém:

| Offset | Conteúdo |
| --- | --- |
| `0x00` | Assinatura `0x24` ou `0x28` |
| `0x01..0x03` | Tamanho descomprimido em bytes, inteiro little-endian de 24 bits |
| `0x04` | Campo de tamanho da árvore |
| `0x05...` | Pares de descritores da árvore |
| Alinhamento seguinte a 4 bytes | Início do fluxo de palavras de 32 bits |

O campo da árvore representa `campo + 1` pares de bytes. Cada par descreve os ramos esquerdo e direito. Os seis bits inferiores de cada descritor determinam o deslocamento para o próximo par; as flags de folha ficam no descritor esquerdo do par atual: bit 7 marca a folha esquerda e bit 6 marca a folha direita. O símbolo de uma folha fica no primeiro byte do par-filho.

As palavras do fluxo são armazenadas em little-endian. Dentro de cada palavra, os bits são consumidos do mais significativo para o menos significativo.

Na variante de 8 bits, cada símbolo produz um byte. Na variante de 4 bits, cada byte de saída reúne dois símbolos: o primeiro ocupa o nibble baixo e o segundo ocupa o nibble alto.

## Validações

O decodificador:

- exige a assinatura correta e um cabeçalho completo;
- verifica se a tabela de árvore contém todos os pares declarados;
- rejeita ramos que apontam para fora da tabela;
- exige palavras completas de 32 bits durante a leitura do fluxo;
- limita o tamanho de saída antes de reservar memória;
- usa reserva fallible para o buffer de saída;
- para exatamente no tamanho anunciado;
- informa os bytes consumidos e os bytes finais não utilizados, que podem ser padding do recurso ou do contêiner.

Não há tentativa automática de descompressão. A aplicação oferece `--decompress-huffman` para inspecionar um membro NARC que já tenha sido identificado como Huffman.

## Testes

As fixtures sintéticas verificam:

- saída de 8 bits com símbolos `A` e `B`;
- saída de 4 bits e ordem dos nibbles;
- alinhamento e contagem de bytes consumidos;
- padding final;
- limite de memória;
- cabeçalho e árvore truncados;
- deslocamentos de árvore fora dos limites;
- fluxo de bits truncado;
- assinatura desconhecida;
- fluxo de saída vazia.

Esses testes verificam o contrato do decodificador. **Eles não comprovam que os candidatos encontrados em uma ROM de Pokémon Platinum são recursos Huffman reais.** A auditoria anterior contou 516 membros iniciados por `0x24` e 106 iniciados por `0x28`, mas os tratou como candidatos ainda não classificados. A identificação estrutural e a comparação com conteúdo descomprimido continuam pendentes.

Nenhuma ROM, membro NARC, asset ou dado extraído é incluído nos testes, no Git, na CI ou nas releases.

## Referências de formato

- [Nintendo BIOS Huffman and run-length — ReverseEngineering.wiki](https://reverseengineering.wiki/index.php/Format:Nintendo_BIOS_Huffman_and_run-length)
- [Huffman Codec — KotlinDS](https://kotlinds.dev/nds-compression/dev.kotlinds/-huffman-codec/index.html)
- [GBATEK — GBA/DS technical reference](https://problemkaputt.de/gbatek.htm)

As referências são usadas para confirmar a estrutura pública do formato. A implementação em Rust no Arkeon é independente e não incorpora o código dos projetos citados.

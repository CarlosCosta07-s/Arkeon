# Metadados INFO e SYMB de SDAT

## Escopo e referência

Este documento descreve os leitores originais do Arkeon para os blocos INFO e SYMB de um SDAT. A revisão pública de comportamento do Eidos consultada foi `Project-Holon/eidos/main`, commit `a65066c9e97d18bc051ad3227cacecb2413d6760` (03/12/2026, 05:03:12 UTC). A documentação de áudio do Eidos descreve a relação SEQ → BANK → WAVEARC → SWAR e registra duas particularidades que orientam a adaptação: o índice BANK de SEQ é um `u16` direto no campo +4, e cada BANK fornece quatro slots WAVEARC. O Arkeon implementa seus leitores em Rust sem copiar código, estruturas internas ou ferramentas do Eidos.

Referências públicas de formato:
- [ReverseEngineering.wiki — SDAT](https://reverseengineering.wiki/index.php/Format%3ASDAT_%28Nitro_sound_archive%29)
- [Feshrine — Nitro Composer / SDAT](https://www.feshrine.net/hacking/doc/nds-sdat.html)
- [Eidos — Audio](https://github.com/Project-Holon/eidos/blob/main/docs/audio.md)

As referências comunitárias de formato são descrições técnicas, não uma especificação oficial Nintendo. A compatibilidade de todos os registros com arquivos SDAT reais de Pokémon Platinum ainda precisa ser verificada com arquivos escolhidos localmente pelo usuário.

## Cabeçalho e offsets

Os blocos INFO e SYMB começam com um cabeçalho fixo de `0x40` bytes:
- bytes 0–3: assinatura (`INFO` ou `SYMB`);
- bytes 4–7: tamanho interno do bloco;
- bytes 8–39: oito offsets `u32`, um por categoria de recurso;
- bytes 40–63: área reservada.

Os oito offsets são relativos ao início do próprio bloco, não ao início do SDAT. Offset zero indica que a categoria não possui tabela. Quando presente, cada tabela começa com uma contagem `u32` seguida por ponteiros `u32`. O ponteiro zero preserva um slot vazio. O parser valida o cabeçalho, o offset de cada tabela, a contagem e o espaço completo da matriz de ponteiros antes de ler os registros.

A ordem comum dos oito tipos é:

| Índice | Tipo | Recurso |
|---:|---|---|
| 0 | SEQ | Sequências SSEQ |
| 1 | SEQARC | Arquivos SSAR |
| 2 | BANK | Bancos SBNK |
| 3 | WAVEARC | Arquivos SWAR |
| 4 | PLAYER | Configuração de player de sequência |
| 5 | GROUP | Grupos de recursos |
| 6 | PLAYER2 | Configuração de player de stream |
| 7 | STRM | Streams STRM |

## Registros INFO indexados

O Arkeon preserva os registros por empréstimo do buffer SDAT e valida seus tamanhos mínimos antes de expor os campos:

| Tipo | Tamanho | Campos interpretados pelo Arkeon |
|---|---:|---|
| SEQ | 12 bytes | ID FAT, índice direto da tabela BANK em +4, volume em +6 |
| SEQARC | 4 bytes | ID FAT |
| BANK | 12 bytes | ID FAT e quatro slots WAVEARC de 16 bits em +4, +6, +8 e +10 |
| WAVEARC | 4 bytes | ID FAT |
| PLAYER | 8 bytes | Registro preservado; ainda sem interpretação dos parâmetros |
| GROUP | variável | contagem `u32` seguida de pares `(type, index)` de 8 bytes |
| PLAYER2 | 24 bytes | Registro preservado; ainda sem interpretação dos parâmetros |
| STRM | 12 bytes | ID FAT e volume em +4 |

Nos slots WAVEARC, `0xFFFF` é exposto como slot não utilizado. Os pares GROUP são preservados como valores brutos; os tipos conhecidos incluem SEQ (`0x0700`), SEQARC (`0x0803`), BANK (`0x0601`) e WAVEARC (`0x0402`). Contagens e extensões variáveis usam limite defensivo.

A interpretação de SEQ → BANK no Arkeon devolve o índice direto da tabela BANK. Ela não trata esse campo como dois bytes independentes, ID FAT ou referência a PLAYER. O vínculo BANK → WAVEARC expõe os quatro slots locais. O parser SBNK já interpreta NoteInfo e seus tipos de regiões; o campo WAVEARC local é preservado, mas a resolução dessa região até o arquivo SWAR e seu sample ainda não foi integrada.

## Nomes SYMB

As listas comuns de SYMB usam contagem `u32` e ponteiros `u32` para strings terminadas em NUL. O parser:
- valida os offsets relativos ao bloco;
- rejeita nomes sem terminador NUL dentro da extensão declarada;
- preserva slots sem nome;
- mantém os bytes originais sem alocação/cópia de cada string;
- oferece `name()` como `Option<&str>`, sem invalidar bytes não UTF-8 que continuam acessíveis por `name_bytes()`.

A tabela SEQARC tem estrutura especial: cada slot contém um par de offsets, um para o nome do arquivo SSAR e outro para a lista de nomes das sequências contidas nele. O Arkeon indexa o nome do arquivo e a lista aninhada, preservando slots vazios em ambos os níveis.

## API e limites de validação

O módulo `arkeon-cartridge::sdat_metadata` exporta:
- `SdatInfo::parse` e `SdatArchive::parse_info()`;
- `SdatSymbols::parse` e `SdatArchive::parse_symbols()`;
- `SdatRecordKind`, `SdatInfoTable`, `SdatInfoEntry`, `SdatSymbolTable` e `SdatSymbolEntry`;
- `SdatSequenceArchiveSymbol` para a lista aninhada de SSAR.

O leitor impõe um máximo de 65.536 slots por lista e rejeita cabeçalhos, matrizes de ponteiros, registros fixos, nomes e tabelas GROUP truncados. Os registros e strings permanecem emprestados do SDAT; somente os vetores de índices e de slots são alocados.

## Testes e o que ainda falta

As fixtures sintéticas cobrem leitura de SEQ/BANK, índice BANK direto, quatro slots WAVEARC, slots vazios, membros GROUP, listas de nomes, nomes aninhados de SSAR, ausência do bloco SYMB, offsets inválidos, contagens excessivas, tabelas/entradas truncadas e strings sem terminador. Não usam ROM, SDAT extraído, recursos do jogo ou arquivos de áudio protegidos.

O leitor INFO/SYMB e o parser SBNK já indexam os metadados e as definições de nota, inclusive instrumentos tipo 16 e 17; a relação de IDs WAVEARC com File IDs FAT e a seleção de SWAV ainda não estão resolvidas ponta a ponta. Também faltam SSEQ/SSAR interpreter, STRM playback, mixer, driver e integração sonora no jogo. A estrutura ainda precisa ser confirmada contra um SDAT real de Platinum, escolhido localmente pelo usuário. O próximo marco é conectar SEQ→BANK→WAVEARC→SWAR→SWAV com erros explícitos para slots vazios ou índices inválidos.

# Parser SWAR do Arkeon

## Referência funcional e de formato

O Eidos organiza as amostras WAV em arquivos SWAR e as consome por meio dos instrumentos SBNK e do mixer de áudio. Sua documentação pública de áudio descreve essa cadeia como parte do subsistema host de 16 canais, com reprodução por loop e estado de voz preservado entre blocos. A revisão `main` consultada para este incremento é `b0351fa16507e3d140b31fb245798ee5d51f2b24` (03/12/2026 UTC). A documentação também informa que a ligação do driver ARM7 do jogo ainda está pendente no próprio Eidos. O Arkeon usa essa capacidade como meta de comportamento; não reutiliza seu código, estrutura interna ou ferramentas.

A estrutura binária foi conferida em descrições públicas do formato Nintendo DS, em especial [GBATEK — DS sound files](https://archive.ph/Ws1cO) e [Feshrine — Nitro Composer / SWAR](https://www.feshrine.net/hacking/doc/nds-sdat.html). Essas referências descrevem SWAR como um contêiner Nitro com um bloco DATA, 0x20 bytes reservados, uma contagem de amostras e uma tabela de offsets absolutos desde o início do arquivo. Cada offset aponta para SWAVINFO seguido de dados PCM8, PCM16 ou IMA-ADPCM. Os offsets costumam estar em ordem crescente; o parser exige ordem estritamente crescente para que cada amostra tenha um limite inequívoco.

## Estrutura interpretada

| Local | Campo | Regra |
|---:|---|---|
| 0x00 | Assinatura | `SWAR` |
| 0x04 | Byte order | marcador Nitro little-endian `FEFF` |
| 0x06 | Versão | `0x0100` |
| 0x08 | Tamanho total | extensão declarada do arquivo |
| 0x0C | Tamanho do cabeçalho | `0x10` |
| 0x0E | Número de blocos | exatamente um bloco DATA |
| DATA + 0x08 | Reservado | 0x20 bytes preservados e ignorados |
| DATA + 0x28 | Contagem | número de amostras SWAV |
| DATA + 0x2C | Tabela | `count` offsets u32 absolutos a partir de SWAR + 0 |
| Offset da tabela | SWAVINFO | registro de 12 bytes seguido pelos bytes codificados |

Os offsets não são relativos ao início de DATA nem ao início da tabela. A região de dados começa somente depois do cabeçalho Nitro, do cabeçalho DATA, dos bytes reservados, da contagem e de toda a tabela. O parser rejeita qualquer offset que aponte para dentro dessa região estrutural ou para fora da seção DATA.

## Implementação

O módulo original `arkeon-cartridge::swar` exporta:

- `SwarArchive::parse`: valida o cabeçalho Nitro, versão, único bloco DATA e a tabela de amostras.
- `SwarArchive::sample_count`, `entry`, `sample` e `samples`: consultam as amostras na ordem original, sem copiar os bytes.
- `SwarSampleEntry::offset`: informa o offset absoluto no arquivo.
- `SwarSampleEntry::sample`: retorna o registro `SwavSample` emprestado, que pode ser decodificado ou reproduzido pelo cursor SWAV já existente.
- `MAX_SWAR_SAMPLES`: limita a quantidade indexada a 65.536 entradas.

Cada SWAVINFO recebe uma fatia que termina no próximo offset; a última amostra termina no fim da seção DATA. Isso garante que o comprimento declarado por uma amostra seja validado sem invadir a entrada seguinte. Bytes excedentes dentro de cada fatia são preservados como padding pelo leitor SWAV. A tabela e os metadados são indexados em memória, mas os dados codificados continuam emprestados do buffer original.

O parser rejeita cabeçalho/versão/bloco incorretos, contagem excessiva, tabela truncada, offsets para dentro da tabela, offsets fora de DATA, offsets duplicados ou decrescentes, SWAVINFO truncado e dados codificados menores que o comprimento declarado.

## Verificação sintética

As fixtures são geradas dentro dos testes, sem ROM, SDAT, SWAR ou sample real de Platinum. Elas cobrem:

- duas amostras em offsets absolutos e confirmação de acesso zero-copy;
- arquivo SWAR sem samples;
- padding entre amostras;
- assinatura, versão, tamanho de cabeçalho e contagem de blocos;
- cabeçalho DATA e tabela de offsets truncados;
- offset apontando para o cabeçalho ou após a seção DATA;
- offsets duplicados/decrescentes;
- isolamento do comprimento de uma amostra pelo próximo offset;
- SWAVINFO e dados codificados truncados;
- limite defensivo para quantidade de amostras.

## Limites

O parser foi exercitado somente com fixtures artificiais. Ainda não foi validado contra um SDAT/SWAR real de Pokémon Platinum fornecido localmente, portanto não se afirma que todos os arquivos de áudio do jogo usam exatamente esta configuração sem variações. O parser não interpreta INFO/SYMB, SBNK, SSEQ/SSAR ou STRM, não seleciona instrumentos, não reamostra, não mistura vozes e não conecta áudio ao runtime nem à saída de Windows, Linux ou Android. O próximo passo é validar a cadeia de recursos de áudio de Platinum por meio de dados escolhidos localmente pelo usuário e então avançar para SBNK/INFO e SSEQ com testes sintéticos próprios.

Nenhum conteúdo protegido foi incluído no Git, CI, documentação ou releases.

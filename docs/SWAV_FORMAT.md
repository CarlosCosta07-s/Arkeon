# Leitor e decodificador SWAV do Arkeon

## Referência funcional

O Eidos oferece leitura de SWAV e SWAR como parte da cadeia de áudio: bancos SBNK selecionam instrumentos e regiões, cada região aponta para um sample em um SWAR, e o mixer consome PCM8, PCM16 ou IMA-ADPCM com pontos de loop. A revisão consultada foi a branch `main` em 02/12/2026, HEAD `585494cde25dad4a663d2e46ea58448e542034a3`, em [docs/audio.md do Eidos](https://github.com/Project-Holon/eidos/blob/main/docs/audio.md). O status publicado consultado é v0.2.7 (26/11/2026); a seção 0.2.8 já aparece no changelog de `main`, mas ainda não está identificada como release publicada.

O Arkeon não copia leitor, mixer, sequenciador ou estruturas do Eidos. O parser e o decodificador deste módulo são implementações próprias, derivadas de descrições públicas do formato Nintendo DS.

## Estrutura SWAV

Um SWAV standalone usa cabeçalho Nitro de 16 bytes e um bloco DATA. O payload DATA começa com um registro SWAVINFO de 12 bytes:

| Offset no SWAVINFO | Campo | Interpretação |
|---:|---|---|
| 0x00 | waveType | 0 = PCM8; 1 = PCM16; 2 = IMA-ADPCM |
| 0x01 | loop | 0 = sem loop; 1 = loop |
| 0x02 | sampleRate | Frequência da amostra em Hz |
| 0x04 | time | Período de timer original, preservado sem recalcular |
| 0x06 | loopOffset | Posição de loop em palavras de 32 bits |
| 0x08 | nonLoopLength | Comprimento declarado em palavras de 32 bits |

PCM8 e PCM16 ocupam quatro bytes por palavra declarada. Para IMA-ADPCM, os quatro bytes de estado inicial ficam antes dos dados codificados e não entram em nonLoopLength.

## Decodificação para PCM16

`SwavSample::decode` converte uma passagem linear do sample em `Vec<i16>`:

- PCM8: cada byte é interpretado como inteiro assinado de 8 bits e expandido por 256.
- PCM16: cada par de bytes é interpretado como inteiro assinado little-endian.
- IMA-ADPCM: o cabeçalho de quatro bytes contém o preditor inicial little-endian (16 bits assinados), índice da tabela de passos (0 a 88) no terceiro byte e um byte reservado. Os dados seguintes são decodificados low-nibble-first; cada nibble gera um valor PCM16, mas o preditor inicial é estado e não é emitido como amostra.

O decodificador aplica as tabelas IMA e a atualização de índice usadas pelo formato DS. A atualização positiva satura em +0x7FFF e a negativa em -0x7FFF; o estado inicial -0x8000 pode permanecer enquanto uma atualização positiva não o altera, conforme a nota de comportamento do hardware em GBATEK. O byte reservado do cabeçalho não é interpretado.

A API oferece `decoded_sample_count`, `decode` e `decode_with_limit`. A chamada padrão limita a saída a `MAX_SWAV_DECODED_SAMPLES` (16 Mi amostras) e usa reserva de memória fallible; o chamador pode impor um limite menor ou maior explicitamente. Isso protege o host contra alocações acidentais muito grandes causadas por arquivos não confiáveis.

A saída representa uma única passagem. O decodificador ainda não aplica repetição de loop, reamostragem, volume, pan, envelopes, mistura de vozes ou saída por dispositivo.

Referências públicas de formato e codec:
- [GBATEK — Nintendo DS sound files / IMA-ADPCM](https://archive.ph/Ws1cO)
- [NitroStudio2 — SWAV](https://gota7.github.io/NitroStudio2/specs/wave.html)
- [NdsForge.NET — Nitro codecs](https://github.com/JuliusJacobsohn/NdsForge.NET/blob/main/docs/nitro-codecs.md)
- [OpenKh — SWAV](https://openkh.dev/khds/common/file/type/swav.html)

## Implementação e testes

O módulo `arkeon-cartridge::swav` exporta:
- `SwavFile::parse`: valida o cabeçalho Nitro, versão, bloco DATA e sample standalone.
- `SwavSample::parse`: interpreta SWAVINFO e empresta os bytes codificados sem cópia.
- `SwavSample::decode`: decodifica PCM8, PCM16 ou IMA-ADPCM para PCM16.
- `SwavSample::decode_with_limit`: oferece controle explícito sobre o número máximo de amostras produzidas.
- `SwavEncoding` e `MAX_SWAV_DECODED_SAMPLES`: descrevem os codecs e o limite padrão.

As fixtures sintéticas cobrem leitura zero-copy, metadados de loop, padding, dados truncados, codecs inválidos, PCM8 assinado, PCM16 little-endian, ordem low-nibble-first do ADPCM, estado inicial, faixa de saturação, índice ADPCM inválido e limite de alocação. Nenhum conteúdo extraído de Pokémon Platinum é usado nos testes.

## Limites e próximo passo

O parser SWAR ainda não está implementado. Antes de seguir os offsets da tabela SWAR, será necessário demonstrar a base desses offsets e delimitar cada registro de sample usando uma amostra de teste local e privada do usuário. Não assumiremos que offsets documentados para outros jogos necessariamente resolvem o arquivo de Platinum.

Este módulo não reproduz áudio por si só. Ainda faltam integração com SWAR/SBNK/SSEQ, resolução de instrumentos, loops em tempo de reprodução, mixer, driver/temporização e integração com os dispositivos de Windows, Linux e Android. Nenhum SDAT, SWAV, SWAR, ROM, firmware ou sample extraído foi adicionado ao repositório, à CI ou às releases.

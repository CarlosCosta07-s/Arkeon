# Leitor SWAV do Arkeon

## Referência funcional

O Eidos oferece leitura de SWAV e SWAR como parte da sua cadeia de áudio: bancos SBNK selecionam instrumentos e regiões, cada região aponta para um sample em um SWAR, e o mixer consome os dados PCM ou IMA-ADPCM. A referência de comportamento foi consultada em 02/12/2026, no HEAD `585494cde25dad4a663d2e46ea58448e542034a3`, em [docs/audio.md do Eidos](https://github.com/Project-Holon/eidos/blob/main/docs/audio.md).

O Arkeon não copia o leitor, mixer, sequenciador ou estruturas do Eidos. Este módulo é uma implementação própria, limitada à validação e leitura de amostras.

## Estrutura SWAV

Um SWAV standalone usa cabeçalho Nitro de 16 bytes e um bloco DATA. O payload DATA começa com um registro SWAVINFO de 12 bytes:

| Offset no SWAVINFO | Campo | Interpretação |
|---:|---|---|
| 0x00 | waveType | 0 = PCM8; 1 = PCM16; 2 = IMA-ADPCM |
| 0x01 | loop | 0 = sem loop; 1 = loop |
| 0x02 | sampleRate | Frequência da amostra em Hz |
| 0x04 | time | Período de timer original, preservado sem recalcular |
| 0x06 | loopOffset | Início do loop em palavras de 32 bits |
| 0x08 | nonLoopLength | Comprimento declarado em palavras de 32 bits |

PCM8 e PCM16 ocupam quatro bytes por palavra declarada. Para IMA-ADPCM, o comprimento exclui o estado inicial de quatro bytes, que precede os dados codificados. Os bytes depois do tamanho calculado são preservados como padding, não como parte da amostra.

Referências públicas de formato: [Feshrine — NDS SDAT / SWAV / SWAR](https://www.feshrine.net/hacking/doc/nds-sdat.php), [GBATEK — Nintendo DS sound formats](https://archive.ph/Ws1cO), [OpenKh — SWAV](https://openkh.dev/khds/common/file/type/swav.html) e [OpenKh — SWAR](https://openkh.dev/khds/common/file/type/swar.html).

## Implementação Arkeon

O módulo `arkeon_cartridge::swav` exporta:

- `SwavFile::parse`: valida o cabeçalho Nitro, a versão, o bloco DATA e o tamanho da amostra standalone.
- `SwavSample::parse`: interpreta um SWAVINFO seguido dos bytes de um sample; também pode receber um recorte de sample vindo de outro contêiner quando o chamador já conhece os limites.
- `SwavEncoding`: identifica PCM8, PCM16 e IMA-ADPCM e calcula o tamanho físico declarado.
- `SwavSample::data`: devolve os bytes codificados por empréstimo, sem cópia.
- `SwavSample::padding`: preserva os bytes restantes do recorte de entrada.

Validações incluem tipo de codec, sinalizador booleano de loop, frequência diferente de zero, posição de loop dentro do comprimento declarado, aritmética de tamanho verificada e truncamento de dados.

## Limites e próximo passo

Este módulo **não decodifica** PCM ou IMA-ADPCM, não sintetiza áudio e não reproduz sons. O parser SWAR ainda não está implementado. Antes de seguir os offsets da tabela SWAR no Platinum, será necessário demonstrar a base dos offsets e delimitar cada registro de sample usando uma amostra de teste local e privada do usuário. Não assumiremos que offsets documentados para outros jogos necessariamente resolvem o arquivo de Platinum.

Os testes atuais fabricam pequenos arquivos em memória. Nenhum SDAT, SWAV, SWAR, ROM, firmware ou sample extraído foi adicionado ao repositório, à CI ou às releases.

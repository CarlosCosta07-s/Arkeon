# Leitor, decodificador e cursor SWAV do Arkeon

## Referência funcional

O Eidos oferece leitura de SWAV e SWAR como parte da cadeia de áudio: bancos SBNK selecionam instrumentos e regiões, cada região aponta para um sample em um SWAR, e o mixer consome PCM8, PCM16 ou IMA-ADPCM com pontos de loop. A revisão consultada foi a branch `main`, HEAD `134d32405bdf7a125411a8a7e46dd433836989f3`, em [docs/audio.md](https://github.com/Project-Holon/eidos/blob/main/docs/audio.md) e [docs/status.md](https://github.com/Project-Holon/eidos/blob/main/docs/status.md). O Eidos documenta mixer de 16 canais a 32768 Hz, loop de voz, reamostragem linear e estado de voz preservado entre blocos; seus testes públicos comparam três sequências com um oráculo sem divergência. O status também declara pendente a ligação das chamadas de som ARM9/SND/ARM7 do jogo ao port. A release publicada mais recente consultada permanece v0.2.7 (26/11/2026); a seção 0.2.8 aparece no changelog de `main`, ainda sem release publicada correspondente.

O Arkeon não copia leitor, mixer, sequenciador, estruturas nem ferramentas do Eidos. O parser, o decodificador e o cursor abaixo são implementações próprias, baseadas em descrições públicas do formato Nintendo DS.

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

PCM8 e PCM16 armazenam quatro bytes por palavra declarada. Em IMA-ADPCM, os quatro bytes de estado inicial precedem os dados codificados e não entram em `nonLoopLength`. O estado contém preditor assinado little-endian de 16 bits, índice da tabela (0–88) e um byte reservado. O preditor inicial é estado do decodificador, não uma amostra PCM emitida.

## Decodificação para PCM16

`SwavSample::decode` converte uma passagem linear do sample em `Vec<i16>`:

- PCM8: cada byte é interpretado como inteiro assinado de 8 bits e expandido por 256.
- PCM16: cada par de bytes é interpretado como inteiro assinado little-endian.
- IMA-ADPCM: os nibbles são decodificados low-nibble-first; cada nibble produz um valor PCM16.

O decodificador aplica as tabelas IMA e a atualização de índice usadas pelo formato DS. A atualização positiva satura em +0x7FFF e a negativa em -0x7FFF; o estado inicial -0x8000 pode permanecer enquanto uma atualização positiva não o altera. O byte reservado do cabeçalho não é interpretado.

A API oferece `decoded_sample_count`, `decode` e `decode_with_limit`. A chamada padrão limita a saída a `MAX_SWAV_DECODED_SAMPLES` (16 Mi amostras) e usa reserva de memória fallible; o chamador pode impor um limite próprio. Isso evita alocações acidentais excessivas causadas por arquivos não confiáveis.

## Ponto de loop e cursor em blocos

`loop_start_sample_index` converte o `loopOffset` para o índice PCM16 correto:

| Codificação | Conversão do offset |
|---|---:|
| PCM8 | `loopOffset × 4` |
| PCM16 | `loopOffset × 2` |
| IMA-ADPCM | `loopOffset × 8 − 7` |

Em ADPCM, a palavra zero é o cabeçalho de estado de quatro bytes. O endereço de loop não pode apontar para esse cabeçalho: offsets ADPCM válidos começam na palavra 1 e podem alcançar a última palavra de dados. A subtração de 7 compensa a palavra reservada ao estado inicial. Essa particularidade é documentada em referências de áudio Nintendo DS; tratá-la como `loopOffset × 8` desloca o retorno e pode causar descontinuidade audível.

`SwavSample::playback_cursor` cria um `SwavPlaybackCursor` sem alocar um buffer PCM. O método `render(&mut [i16])` escreve até o tamanho do bloco fornecido e retorna a quantidade escrita. Em samples sem loop, para no fim e não altera o restante do buffer. Em samples com loop, repete a região configurada, inclusive quando o fim ocorre no meio de uma chamada.

No ADPCM, o cursor captura o preditor e o índice da tabela exatamente quando alcança o ponto de loop. Ao terminar a passagem, restaura esse estado e retorna ao nibble correspondente; não reinicia o decodificador pelo cabeçalho. O estado do cursor persiste entre chamadas, então dividir a mesma saída em blocos diferentes produz os mesmos valores PCM16.

O cursor é uma camada de reprodução sequencial de uma amostra mono. A nova `SwavPcmVoice` cria a camada seguinte: calcula o avanço fracionário com sampleRate do SWAV, nota-base SBNK e tecla tocada; interpola linearmente entre as amostras atual e seguinte; preserva a fase entre blocos; e cruza o ponto de loop usando o cursor já existente. A saída é mono em escala PCM16 representada como `f64`, sem normalização, clipping, envelope, volume, pan ou mistura. A taxa de saída é fornecida pelo chamador (o alvo nominal DS documentado pelo Eidos é 32768 Hz). `SwavPcmVoice::render_with_envelope` permite aplicar `PcmAdsrEnvelope` ao mesmo trecho escrito, preservando ambos os estados entre blocos; o chamador agenda `note_off` no frame de key-off calculado por `SseqFrameTimeline`. Os parâmetros brutos SBNK e os overrides SSEQ agora são mesclados na resolução SDAT, mas ainda não são convertidos automaticamente em frames/ganho.

## Implementação e testes

O módulo `arkeon-cartridge::swav` exporta:
- `SwavFile::parse`: valida o cabeçalho Nitro, versão, bloco DATA e sample standalone.
- `SwavSample::parse`: interpreta SWAVINFO e empresta os bytes codificados sem cópia.
- `SwavSample::decode` e `decode_with_limit`: decodificam PCM8, PCM16 e IMA-ADPCM para PCM16.
- `SwavSample::playback_cursor`: cria o cursor de reprodução em blocos.
- `SwavPlaybackCursor::render`: gera blocos PCM16, repetindo o loop e restaurando o estado ADPCM.
- `SwavPlaybackCursor::position` e `is_finished`: consultam a posição e o término de samples one-shot.
- `PcmAdsrConfig` e `PcmAdsrEnvelope`: descrevem tempos já convertidos para frames, mantêm as fases attack/decay/sustain/release e permitem key-off incremental.
- `SwavPcmVoice::render_with_envelope`: aplica o ganho ADSR sem alocar memória, apenas nos frames PCM efetivamente escritos.
- `SwavEncoding` e `MAX_SWAV_DECODED_SAMPLES`: descrevem os codecs e o limite padrão de decodificação.

As fixtures sintéticas existentes cobrem leitura zero-copy, metadados e conversão de loop por codec, offset ADPCM dentro do cabeçalho ou além dos dados, PCM8 assinado, PCM16 little-endian, ordem low-nibble-first, estado inicial e saturação ADPCM, repetição PCM, restauração do preditor/índice, renderização em blocos com resultado invariável, parada one-shot, padding, truncamento, codecs e índices inválidos, e limite de alocação. As novas fixtures da voz cobrem interpolação a meia taxa, pitch de uma oitava, continuidade no ponto de loop, equivalência bit a bit entre blocos, cursor ADPCM, fim one-shot, sample vazio e limites de passo/taxa. Nenhuma ROM, extração SDAT/SWAV/SWAR ou sample real de Pokémon Platinum é usada.

Referências públicas:
- [GBATEK — Nintendo DS sound files / sound channels](https://archive.ph/Ws1cO)
- [DS+ audio format — conversão de loop ADPCM e cadeia de reprodução](https://github.com/Nobbie248/RPG-Maker-DS-Toolkit/blob/upgrade/docs/DS_PLUS_AUDIO_FORMAT.md)
- [NdsForge.NET — codec Nitro; estado inicial ADPCM e PCM16](https://github.com/JuliusJacobsohn/NdsForge.NET/blob/main/docs/nitro-codecs.md)
- [GBATEV forum archive — ponto de loop ADPCM começa na área de dados, não no cabeçalho](https://gbadev.net/forum-archive/thread/18/7153.html)

## Envelope ADSR e integração com a voz

`PcmAdsrConfig` recebe attack/decay/release em frames e sustain como fração linear de amplitude; `without_release` representa a opção oficial `SND_BANK_DISABLE_RELEASE` depois que os demais parâmetros já tenham sido convertidos. `PcmAdsrEnvelope` mantém seu estágio e nível atual entre chamadas, suporta transições de duração zero, key-off durante attack ou sustain, não reinicia release quando `note_off` é chamado novamente e mantém a voz sustentada quando o release está desabilitado. `SwavPcmVoice::render_with_envelope` aplica a curva somente às amostras produzidas pela voz; o chamador divide o buffer no frame informado por `SseqFrameTimeline` e aciona `note_off` no limite exato.

Essa etapa implementa o motor incremental de envelope, não a interpretação final dos bytes do Nintendo DS. O SBNK preserva attack/decay/sustain/release em 0..127, e SSEQ `0xD0`–`0xD3` fornece overrides por trilha; as referências públicas consultadas confirmam o sentido geral desses campos, mas não expõem de modo verificável todas as tabelas de conversão de tempo/ganho do driver. Por isso a API exige tempos já convertidos em frames e não converte diretamente um byte SBNK para milissegundos. O ganho linear e os tempos em frames fornecidos são um contrato explícito do Arkeon, não uma declaração de equivalência bit a bit com o driver DS.

## Limites e próximo passo

O cursor SWAV e `SwavPcmVoice` agora fornecem uma fonte PCM mono reamostrada e incremental, incluindo PCM8, PCM16 e IMA-ADPCM por meio do mesmo cursor. Isso **não é ainda reprodução de áudio dentro do jogo**: o parser SWAR continua pendente até validar a base dos offsets e os limites de cada sample em dados locais de Platinum; INFO/SYMB, semânticas completas do SSEQ, envelopes, PSG, mixer de 16 canais/arbitragem, integração do driver e saída nos dispositivos Windows, Linux e Android também faltam. Nenhum dado protegido foi adicionado ao repositório, à CI ou às releases.

# Parser SBNK do Arkeon

## Referência e objetivo

O SBNK armazena os instrumentos usados pelas sequências SSEQ. O Eidos continua sendo a referência pública de comportamento do Arkeon; o HEAD consultado para este incremento é `Project-Holon/eidos/main`, commit `9fcbf493db60036eca5cf2b565e33ed0f887b15a` (03/12/2026, 12:36:49 UTC). A documentação de áudio do Eidos descreve a cadeia SEQ → BANK → instrumento/região → WAVEARC → SWAR → SWAV, os quatro slots WAVEARC de cada BANK e os tipos de instrumento com seleção por tecla. O Arkeon implementa seu leitor em Rust de forma independente, sem copiar o engine, parser, ferramentas ou estruturas internas do Eidos.

Referências públicas do formato:
- [NitroStudio2 — Banks / SBNK](https://gota7.github.io/NitroStudio2/specs/banks.html)
- [Feshrine — Nintendo DS Sound Data](https://www.feshrine.net/hacking/doc/nds-sdat.html)
- [ndspy — instrument classes](https://ndspy.readthedocs.io/en/latest/api/soundBank.html)
- [TWL SDK — SNDInstData](https://twlsdk.randommeaninglesscharacters.com/docs/twl/TwlSDK/snd/SNDInstData.html), intervalo e direção semântica dos campos ADSR e sentinela `SND_BANK_DISABLE_RELEASE`.
- [GBATEK — DS Sound](https://mgba-emu.github.io/gbatek/), registradores de timer, duty e gerador de ruído;
- [DSTek — Nintendo DS Sound](https://nakardo.github.io/emu-docs/Nintendo%20DS/General/dstek2.html), canais PSG, duty e timer;
- [Eidos — Audio](https://github.com/Project-Holon/eidos/blob/main/docs/audio.md)

As descrições comunitárias são referências técnicas secundárias, não uma especificação oficial da Nintendo. A compatibilidade com bancos extraídos de Pokémon Platinum ainda precisa de confirmação com recursos selecionados localmente pelo usuário.

## Estrutura do arquivo

SBNK é um contêiner Nitro com cabeçalho de 16 bytes, versão 1.0 e uma seção DATA. O payload DATA começa com 0x20 bytes reservados, seguidos por uma contagem de instrumentos `u32` e por uma tabela de entradas de quatro bytes.

| Campo | Tamanho | Interpretação |
|---|---:|---|
| Cabeçalho Nitro | 0x10 | Assinatura `SBNK`, byte order, versão, tamanho total, tamanho do cabeçalho e um bloco |
| Cabeçalho DATA | 8 bytes | Assinatura `DATA` e tamanho da seção |
| Reservado | 0x20 | Preservado e ignorado pelo leitor |
| Contagem | 4 bytes | Quantidade de slots de instrumento |
| Tabela | 4 bytes por slot | Tipo `u8`, offset absoluto `u16`, byte reservado |
| Registros | Variável | Dados de cada instrumento, apontados pela tabela |

Os offsets de instrumento são absolutos a partir do início do arquivo SBNK. O parser rejeita ponteiros que caiam no cabeçalho, na seção estrutural ou fora de DATA. Os registros são delimitados pelo próximo offset distinto; isso impede que um instrumento leia bytes do registro seguinte. Offsets compartilhados são aceitos quando os tipos são iguais e rejeitados quando os tipos divergem.

O leitor limita a tabela a 65.536 slots. Os tipos 0 e 5 são preservados como slots sem instrumento e exigem offset zero. Os códigos 1–4 são lidos estruturalmente como uma definição de nota; o código 4 é descrito como direct PCM não utilizado em referências públicas. Os tipos 0 e 5 são slots nulos. Os códigos 16 e 17 representam, respectivamente, notas por tecla e regiões de teclado. Outros códigos são rejeitados.

## NoteInfo

A definição direta de nota possui dez bytes:

| Offset | Campo | Tamanho |
|---:|---|---:|
| +0 | Wave ID ou duty de PSG | 2 |
| +2 | Índice local WAVEARC do BANK | 2 |
| +4 | Nota-base | 1 |
| +5 | Attack | 1 |
| +6 | Decay | 1 |
| +7 | Sustain | 1 |
| +8 | Release | 1 |
| +9 | Pan | 1 |

O Arkeon preserva os campos numéricos sem converter os parâmetros ADSR em tempos de envelope. O `SNDInstData` público do TWL SDK documenta `release = 255` como `SND_BANK_DISABLE_RELEASE`: o driver não inicia a fase de release mesmo após key-off. As referências Nitro descrevem Attack/Decay/Release como taxas (valor maior acelera a transição) e Sustain como nível; isso não equivale a uma duração linear direta. As conversões do driver envolvem escalas de nível e intervalos de atualização próprios, portanto a implementação de envelope só recebe frames já convertidos até que as tabelas correspondentes sejam validadas. Para os tipos PSG, o primeiro campo pode representar duty em vez de ID SWAV; portanto, o leitor não presume que toda definição de nota aponte para uma amostra PCM.

O índice WAVEARC contido em NoteInfo é local ao BANK e corresponde a um dos quatro slots declarados pelo registro INFO BANK. Ele ainda não é um File ID FAT nem um índice global da lista WAVEARC.

## Tipos de instrumento

### Nota única (tipos 1–4 e 6–15)

O registro contém um NoteInfo de dez bytes. A definição é aplicável ao teclado inteiro. O parser preserva o código de tipo e expõe a mesma definição para qualquer tecla MIDI válida entre 0 e 127.

Os tipos 2 e 3 são mantidos como tipos próprios no byte bruto. Seus campos de nota são preservados para o futuro subsistema PSG, sem tratá-los como SWAV automaticamente.

### Conjunto por tecla (tipo 16)

O registro começa com duas teclas: limite inferior e limite superior, ambos inclusivos. Em seguida há uma definição para cada tecla do intervalo. Cada definição contém:
- um prefixo de tipo de 16 bits, preservado em seu valor bruto;
- um NoteInfo de dez bytes.

O número de regiões é calculado a partir do intervalo inclusivo. O leitor rejeita limites invertidos e intervalos que ultrapassem a tecla MIDI 127. `note_for_key()` seleciona a definição correspondente sem executar pitch, envelope, volume ou síntese.

### Regiões de teclado (tipo 17)

O registro começa com oito limites superiores de tecla. Os limites usados devem ser estritamente crescentes e o conjunto precisa terminar em 127. A primeira ocorrência de 127 determina a quantidade de regiões; o restante do array é preservado como padding de limite.

Cada região contém um prefixo de tipo de 16 bits seguido por NoteInfo de dez bytes. O parser preserva o prefixo bruto; a classificação do sub-tipo de cada região e sua interpretação sonora ainda ficam para a etapa de resolução. As regiões cobrem o teclado de 0 a 127, com início de cada região imediatamente após o limite superior anterior. `note_for_key()` localiza a região adequada.

## API do Arkeon

O módulo `arkeon-cartridge::sbnk` exporta:
- `SbnkFile::parse`: valida o contêiner Nitro, DATA, tabela e registros;
- `SbnkFile::instrument_count()`, `entry()` e `instruments()`: acessam slots na ordem original;
- `SbnkInstrumentEntry`: preserva índice, tipo, offset absoluto e byte reservado;
- `SbnkNoteInfo`: expõe os campos da definição de nota;
- `SbnkInstrument::note_for_key()`: escolhe a definição associada à tecla;
- `PsgSquareVoice` e `PsgNoiseVoice`: geradores incrementais independentes com fase/estado persistentes entre blocos;
- `PsgChannelTimer::for_midi_note`: calcula o período de canal quantizado e o valor de recarga do registrador DS;
- `SdatTimelineNote::create_voice`: liga a nota resolvida à voz PCM ou PSG apropriada;
- `SdatAudioVoice`: renderiza fontes PCM/Square/Noise por uma interface mono comum;
- `SbnkNoteRegion`: preserva limites inclusivos, prefixo de tipo bruto e NoteInfo;
- `MAX_SBNK_INSTRUMENTS`: limite defensivo para a tabela.

A implementação indexa os campos de instrumento e as regiões sem copiar dados de áudio. PcmAdsrEnvelope aplica uma curva incremental quando recebe tempos em frames, mas a conversão dos bytes brutos SBNK para esses tempos e para o nível linear de sustain permanece pendente. O módulo `psg_voice` oferece `PsgSquareVoice` e `PsgNoiseVoice` como osciladores host independentes: recebe a taxa efetiva do timer do canal, mantém a fase entre blocos e escreve áudio mono bipolar em escala PCM16 sem alocar durante `render`. `PsgChannelTimer::for_midi_note` converte a nota efetiva em taxa-alvo (oito vezes a frequência musical A4=440 Hz como referência), arredonda o período para ticks inteiros e expõe tanto o período positivo quanto o valor de recarga de 16 bits. A API valida o intervalo de timer 0x10..=0xFFFF antes de criar a voz. `SdatTimelineNote::create_voice` conecta as notas resolvidas às fontes PCM/Square/Noise; aplica transpose antes de criar a fonte, usa original_key SBNK para a raiz PCM e aplica os três bits inferiores do duty selector para Square. Os geradores não aplicam volume/pan, clipping, soma de canais nem conversão automática dos parâmetros ADSR brutos; ainda não há mixer de 16 canais, driver de dispositivo ou integração sonora no jogo.

## Testes sintéticos

As fixtures geradas pelos testes cobrem:
- instrumentos de nota única e preservação dos campos NoteInfo;
- tipos PSG 2 e 3 sem presumir sample SWAV;
- tipo 16 com uma definição por tecla;
- tipo 17 com múltiplas regiões e consulta de tecla;
- slots vazios dos tipos 0 e 5 e banco sem instrumentos;
- offsets compartilhados por tipos iguais e rejeição de tipos divergentes;
- limites de cada registro pelo próximo offset;
- assinatura, versão, DATA, contagem e tabela truncadas;
- offsets em cabeçalho/fora de DATA, contagem excessiva e tipos desconhecidos;
- limites inválidos de teclado e de regiões;
- padrões de duty quadrado, início na fase baixa e renderização equivalente em blocos;
- avanço do LFSR de ruído de 15 bits, sample-and-hold, alternância de níveis e continuidade entre blocos;
- rejeição de taxa de timer fora dos limites e de duty selector inválido;
- conversão da nota A4 para ticks inteiros e codificação de recarga do registrador;
- ligação de notas resolvidas em SDAT às vozes PCM, Square e Noise, incluindo transposição e erro fora da faixa.

Nenhuma ROM, banco SBNK extraído, sample de Pokémon Platinum ou outro dado protegido é usado.

## Próximo passo

A resolução INFO→BANK→SBNK→WAVEARC→SWAR/SWAV, os descritores PSG, a quantização de timer por nota e a criação de fontes PCM/PSG já estão implementados em camadas separadas. A próxima etapa é compor um mixer host estéreo: aplicar envelope/ganho, volume da trilha e principal, velocity, pan e clipping, somar vozes em ordem determinística e encerrar os gates no frame de key-off. Depois disso vêm a arbitragem dos 16 canais de hardware, a saída por callback/dispositivo e a integração do driver de som chamado pelo jogo.

**Observação de formato:** as referências secundárias consultadas divergem quanto ao duty selector 7. GBATEK o descreve como duty de 0% (nível baixo constante), enquanto uma cópia do DSTek o classifica como reservado/proibido. O Arkeon representa atualmente esse seletor como nível baixo constante; a decisão deverá ser confirmada com bancos selecionados localmente pelo usuário.

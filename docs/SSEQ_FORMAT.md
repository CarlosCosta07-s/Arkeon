# Parser e decodificador SSEQ do Arkeon

## Escopo e referências

Este documento descreve o parser standalone e o decodificador de comandos SSEQ, implementados em Rust no módulo `arkeon-nds-format::sseq`. O código é próprio do Arkeon e não reutiliza implementação, ferramentas, testes-oráculo ou estruturas do Eidos, ndspy, NitroStudio2 ou outros projetos.

Referências públicas de formato consultadas:

- [NitroStudio2 — Sequences (.sseq)](https://gota7.github.io/NitroStudio2/specs/sequence.html), tabela de comandos e parâmetros.
- [GBATEK — DS Sound Files (SSEQ)](https://archive.ph/Ws1cO), estrutura de eventos, valor banco/programa e offsets.
- [Feshrine — Nintendo DS sound data](https://www.feshrine.net/hacking/doc/nds-sdat.php), notas, VL, controle de fluxo e offsets.
- [ndspy — soundSequence](https://ndspy.readthedocs.io/en/stable/_modules/ndspy/soundSequence.html), documentação da codificação VL, do comando 0x81 e do contêiner standalone.
- [Eidos — Audio: the engine and the ARM7 sound driver](https://github.com/Project-Holon/eidos/blob/main/docs/audio.md), revisão pública consultada em 03/12/2026, commit `acb9442b010298088b07dd46198e82e943a1cab2`.

As fontes técnicas acima são referências comunitárias e não uma especificação oficial da Nintendo. A documentação pública do Eidos é usada somente como referência de comportamento de alto nível, não como fonte de código. A compatibilidade binária com arquivos SSEQ reais de Pokémon Platinum ainda precisa ser conferida com dados selecionados localmente pelo usuário.

## Estrutura do arquivo

O arquivo SSEQ usa o cabeçalho Nitro comum de 16 bytes e um único bloco `DATA`:

| Campo | Tamanho | Interpretação |
|---|---:|---|
| Cabeçalho Nitro | 0x10 | assinatura `SSEQ`, byte order, versão, tamanho total, tamanho do cabeçalho e um bloco |
| Cabeçalho DATA | 8 bytes | assinatura `DATA` e tamanho da seção |
| Start offset | 4 bytes | offset absoluto no arquivo do primeiro byte de comando |
| Command data | variável | bytes de eventos e trilhas |

O campo Start offset fica no início do payload DATA e aponta para a área de comandos dentro do próprio arquivo SSEQ. O parser valida que esse endereço esteja depois do campo de offset e dentro da seção DATA. Ele preserva os bytes de comando por empréstimo, sem copiar o payload.

Os destinos de `OpenTrack`, `Jump` e `Call` são mantidos como offsets de 24 bits relativos ao primeiro byte da área de comandos, conforme a documentação pública de áudio consultada. O parser verifica que o destino caia dentro dessa área; ainda não verifica se o destino coincide com o início de um opcode válido.

## Modelo de comandos

`SseqFile::decode_command(offset)` decodifica um único evento por vez. O offset de entrada e `SseqCommand::next_offset()` são relativos ao primeiro byte de comando.

| Opcode | Argumentos | Modelo retornado |
|---|---|---|
| `0x00–0x7F` | velocity u8 + duração VL | Nota; a própria faixa do opcode é a tecla |
| `0x80` | duração VL | Espera |
| `0x81` | valor VL empacotado | Banco (`value >> 7`) e instrumento (`value & 0x7F`) |
| `0x93` | track u8 + destino u24 | OpenTrack |
| `0x94` | destino u24 | Jump |
| `0x95` | destino u24 | Call |
| `0xB0–0xB6` | índice de variável u8 + valor i16 | Set/Add/Subtract/Multiply/Divide/Shift/Random |
| `0xB8–0xBD` | índice de variável u8 + valor i16 | Igual, maior/menor e comparações relacionadas |
| `0xC0–0xCF` | valor u8; C3/C4 são i8 | Parâmetros de pan, volume, transpose, pitch bend, prioridade, note wait, tie, portamento e modulação |
| `0xD0–0xD6` | valor u8 | Parâmetros de envelope, loop e variável |
| `0xE0–0xE2` | valor i16 | Mod delay, tempo e sweep |
| `0xFC` | nenhum | LoopEnd |
| `0xFD` | nenhum | Return |
| `0xFE` | máscara u16 | AllocateTracks |
| `0xFF` | nenhum | End |

A API preserva valores de parâmetros como números brutos e não aplica seus efeitos. O byte de velocidade das notas também é preservado integralmente; a interpretação de seus bits será consolidada com os requisitos do sequenciador.

## Valores VL e limites

Os inteiros VL usam grupos de sete bits, com o bit mais significativo indicando continuação. O parser limita cada valor a `MAX_SSEQ_VARIABLE_LENGTH_BYTES` (quatro bytes) como limite defensivo da API e retorna erro explícito quando o limite é excedido ou os bytes terminadores estão ausentes. Esse limite é uma política do Arkeon, não uma afirmação de limite máximo universal do formato.

O comando `0x81` contém um valor empacotado: os sete bits inferiores identificam o instrumento e os bits superiores identificam o banco. A API retorna os campos separados para evitar que o chamador confunda o valor completo com um índice de instrumento.

## Comandos ainda não suportados

O parser recusa explicitamente os opcodes `0xA0`, `0xA1` e `0xA2`. As referências públicas os associam a operações com variáveis/condicionais, mas a forma completa dos argumentos e a semântica de controle aninhado não foram confirmadas pelo conjunto consultado. Consumir larguras presumidas poderia deslocar o cursor e corromper a decodificação dos comandos seguintes. Outros opcodes não reconhecidos também retornam erro, sem tentativa de continuar por heurística.

Os comandos `0xB0–0xB6` e `0xB8–0xBD` são reconhecidos estruturalmente e expõem o índice e o operando bruto. Sua semântica de execução sobre variáveis ainda pertence ao futuro interpretador.

## API e comportamento implementado

- `SseqFile::parse(bytes)`: valida cabeçalho Nitro, versão 1.0, bloco DATA e offset inicial.
- `SseqFile::command_data()`: expõe os bytes de comando emprestados.
- `SseqFile::decode_command(offset)`: decodifica apenas um comando e informa o offset seguinte.
- `SseqCommand::offset()` e `next_offset()`: preservam a posição relativa do comando.
- `SseqCommand::kind()`: fornece a variante tipada com os parâmetros brutos ou decomposição semântica segura.

O parser não percorre a sequência até `End`, não cria o conjunto de trilhas, não executa destinos de fluxo, não mantém pilha de chamadas/loops, relógio, estado de notas ou variáveis e não emite eventos de áudio.

## Verificação sintética

Os testes geram arquivos SSEQ artificiais em memória. Eles cobrem:

- cabeçalho Nitro, assinatura e bloco DATA;
- offset absoluto inicial padrão e offset alternativo;
- acesso zero-copy aos bytes de comando;
- decodificação de nota, espera, VL, banco/instrumento;
- OpenTrack, Jump e Call com destinos relativos;
- variáveis, comparações e parâmetros de trilha;
- LoopEnd, Return, AllocateTracks e End;
- VL excessivo, comando truncado, opcode desconhecido e destino fora da área.

Nenhum teste utiliza ROM, SDAT, SSEQ, firmware, sample, save ou dado extraído de Pokémon Platinum.

## Próximas etapas

A próxima etapa é um interpretador por trilha com estado independente, relógio/ticks, seleção de programa, volume, expressão, pan, transpose e controle de fluxo. Depois será necessário relacionar os comandos de programa aos bancos resolvidos por INFO, integrar as notas ao cursor SWAV e às vozes PSG, implementar temporização/reamostragem/mixer e por fim ligar a saída às plataformas. SSAR e STRM permanecem fora do escopo deste parser.

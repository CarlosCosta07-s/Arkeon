# Descompressão BLZ Nintendo — Arkeon

## Formato do trailer

O BLZ é uma variante LZ reversa usada em código ARM9/ARM7 e em overlays NDS. Diferentemente de LZ10/LZ11 de recursos comuns, os bytes comprimidos são consumidos do fim para o começo e a saída é escrita nessa mesma direção.

O trailer fixo tem oito bytes:
- palavra little-endian com o comprimento do cabeçalho no byte superior e o comprimento comprimido nos 24 bits inferiores;
- u32 little-endian com a quantidade de bytes extras que a descompressão acrescentará.

Quando o cabeçalho tem mais de oito bytes, o espaço entre a região comprimida e os dois campos do trailer deve conter padding \`0xFF\`. O cabeçalho totaliza o tamanho indicado pelo byte superior.

O comprimento comprimido inclui o próprio cabeçalho. O trecho inicial que não entra nessa região permanece sem alteração. O fluxo pode também ter dados anexados após o trailer; o leitor procura essa cauda até 28 bytes, em passos de quatro.

## Tokens reversos

O decodificador percorre os bytes comprimidos de trás para a frente. Cada byte de flags é consumido do bit mais significativo ao menos significativo:
- bit zero: copiar um byte literal;
- bit um: consumir dois bytes reversos de referência; o nibble alto do primeiro determina comprimento menos três e os doze bits restantes determinam distância menos três.

A cópia de referências também acontece para trás, byte a byte, permitindo sobreposição. Há um caso de compatibilidade encontrado nos formatos usados por DSDecmp/ndspy: uma distância maior do que a quantidade já produzida é substituída por distância 2 quando já existem pelo menos dois bytes de saída. O Arkeon reproduz esse comportamento explicitamente; se ainda não houver dois bytes, retorna erro.

## Implementação original

O decodificador está em \`crates/nds-format/src/blz.rs\` e é exportado por \`arkeon_cartridge::decompress_nintendo_blz\`.

Características:
- procura e valida o trailer, o tamanho do cabeçalho e o padding;
- valida a região comprimida e a aritmética de tamanho;
- aplica um limite explícito à saída antes de reservar memória;
- preserva prefixo literal e dados anexados;
- rejeita entrada truncada, referências anteriores ao início produzido e referências que ultrapassem a saída declarada;
- não executa código nem escreve em memória de jogo.

Os testes sintéticos cobrem fluxo reverso com prefixo, dados anexados, trailer com padding maior que oito bytes, entrada sem expansão, limite de saída, região comprimida inválida, cabeçalho maior que a região comprimida, fluxo truncado, referência inválida e overrun.

## Relação com overlays

A tabela de overlays indica:
- File ID do payload na FAT;
- tamanho comprimido nos 24 bits inferiores do último word;
- bit de BLZ no byte superior.

O parser de overlays e o decodificador BLZ já existem como componentes separados. A próxima ligação deverá conferir o tamanho comprimido contra a entrada FAT, expandir com um limite derivado do tamanho RAM/BSS e verificar o hash quando a flag correspondente exigir. Isso ainda não copia código para a RAM virtual do DS, não aplica inicializadores estáticos e não inicia/descarrega overlays.

## Referências de formato

A especificação foi conferida contra descrições públicas do formato backward-LZ e contra implementações de referência. Nenhum código de DSDecmp, ndspy ou Eidos foi copiado para o Arkeon. O decodificador e suas fixtures são implementação original do projeto.

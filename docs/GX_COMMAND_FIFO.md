# Transporte MMIO da Geometry Engine GX

## Mapa de endereços

| Endereço / intervalo | Acesso da sessão guest |
|---|---|
| 0x04000400–0x0400043F | GXFIFO direto e aliases, escrita ARM9 de 32 bits |
| 0x04000440–0x040005FF | Portas indiretas, escrita ARM9 de 32 bits |
| 0x04000600 | GXSTAT, leitura/escrita ARM9 de 32 bits |
| 0x04000604 | RAM_COUNT, leitura ARM9 de 32 bits |

As portas indiretas são indexadas por opcode: endereço = 0x04000440 + (opcode - 0x10) * 4. Assim, opcode 0x10 MTX_MODE fica em 0x04000440; 0x70 BOX_TEST fica em 0x040005C0; 0x71 POS_TEST em 0x040005C4; e 0x72 VEC_TEST em 0x040005C8.

A sessão rejeita leituras das janelas de escrita, acesso ARM7, larguras diferentes de 32 bits, desalinhamento e escritas em RAM_COUNT. RAM_COUNT retorna zero enquanto Polygon List RAM e Vertex RAM não são produzidas.

## GXFIFO direto

Cada escrita de 32 bits no GXFIFO contém até quatro bytes de opcode, da posição menos significativa para a mais significativa. Slots vazios só podem ocorrer no final da palavra. Depois do command word, as palavras de parâmetro são lidas na ordem dos comandos. O transporte cria uma entrada opcode+parâmetro para cada palavra de parâmetro; comandos sem parâmetro produzem uma entrada com parâmetro zero.

Quando o último opcode do command word não consome parâmetros, uma palavra dummy zero deve ser escrita antes do próximo command word. Esse dummy é consumido pelo dispositivo e não entra na fila. O parser preserva a sequência e valida slots internos inválidos.

## Portas indiretas

Cada porta corresponde a um opcode. Os parâmetros de cada opcode são acumulados separadamente em um buffer fixo. Um comando com parâmetros só passa para a fila quando o número completo de palavras exigido pelo opcode chegou. Isso impede que o executor veja uma matriz ou outro comando multi-palavra incompleto. Se a fila não tiver capacidade para o comando completo, a última palavra não é consumida e os parâmetros anteriores permanecem pendentes.

Comandos sem parâmetros são acionados por uma escrita na porta; o valor escrito é ignorado pelo executor. Opcodes reservados/desconhecidos não geram parâmetros nem entradas válidas.

## FIFO, PIPE e GXSTAT

O dispositivo possui FIFO de 256 entradas e PIPE de quatro entradas, mantidos em buffers fixos. Quando a FIFO está vazia, novas entradas podem preencher vagas do PIPE; caso contrário, entram na FIFO. Ao retirar uma entrada do PIPE, até duas entradas da FIFO são transferidas quando o PIPE cai abaixo de três entradas.

GXSTAT distingue FIFO-empty (bit 26) de general-busy (bit 27): a FIFO pode estar vazia enquanto o PIPE ainda contém comandos. O count dos bits 16–24 mede somente as entradas da FIFO, sem somar o PIPE. O bit 25 informa a condição less-than-half. Os campos matriciais (bits 8–15) são publicados pelo adaptador host; a fila mantém diretamente count/flags FIFO e modo de IRQ (bits 30–31).

O modo IRQ FIFO pode ser consultado por geometry_fifo_irq_asserted(), mas a sinalização de IRQ21 no IF do ARM9 ainda não está conectada. A escrita W1C do bit 15 limpa o erro de pilha no estado do serviço, zera o ponteiro de projeção exposto e cria um pedido para o adaptador resetar o estado matricial de projeção/textura.

## Limites atuais

Este módulo é um transporte MMIO; não executa comandos GX. O consumidor host ainda precisa drenar o PIPE, agrupar entradas em comandos completos e encaminhá-las ao GxVertexEngine. O estado do executor matricial ainda não é publicado automaticamente no GXSTAT, e o pedido W1C ainda precisa ser consumido pelo host. Também estão pendentes DMA/NDMA, backpressure e temporização reais do barramento, IRQ21, Polygon/Vertex RAM, registradores de resultado dos testes BOX/POS/VEC, display lists e apresentação automática em BG0.

Quando FIFO e PIPE ficam cheios, o serviço devolve DsGeometryFifoError::FifoFull ao adaptador em vez de suspender o processador guest. Esse comportamento é explícito e provisório; não representa a backpressure física do DS.

## Referências

- ndsdoc — 3D Geometry Engine: https://ndsdoc.gbadev.net/3d_geometry_engine.html
- ndsdoc — 3D Status Registers: https://ndsdoc.gbadev.net/3d_status_registers.html
- GBATEK — Nintendo DS Technical Info: https://mgba-emu.github.io/gbatek/

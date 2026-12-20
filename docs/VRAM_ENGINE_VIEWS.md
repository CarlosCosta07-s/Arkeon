# Vistas de motor para a VRAM do Nintendo DS

## Objetivo

A VRAM do DS não é consumida somente por ponteiros da janela CPU em
0x06000000..0x06FFFFFF. Alguns bancos também alimentam espaços internos
dos motores gráficos e a janela de memória do ARM7. O Arkeon representa essas
rotas sem duplicar os bytes físicos de cada banco.

A implementação fica em arkeon-ds-services::vram_memory:

- DsVramMemory mantém o backing físico A–I, o mapa CPU e mapas de vistas;
- DsVramView identifica uma região interna;
- read_view e write_view acessam essas regiões;
- DsVramMemorySnapshot::read_view preserva o resultado do mapeamento junto
  com a cópia dos bytes físicos.

As vistas internas usam páginas de 8 KiB. A janela CPU continua usando páginas
de 16 KiB. Ambas apontam para os mesmos offsets físicos, então escrever pela
vista de textura altera os mesmos bytes que seriam observados ao remapear o
banco para LCDC.

## Modos cobertos

A seleção parte dos bits Enable, MST e OFS de cada VRAMCNT. Os bancos continuam
na ordem física A–I; o índice de registrador H/I considera o byte WRAMCNT entre
G e H.

| Banco | MST | Destino representado |
|---|---:|---|
| A/B | 3 | Dados de textura 3D, segmentos de 128 KiB selecionados por OFS |
| C/D | 2 | Janela VRAM do ARM7, segmentos de 128 KiB |
| C/D | 3 | Dados de textura 3D, segmentos de 128 KiB |
| E | 3 | Paletas de textura 3D, 64 KiB iniciais |
| E | 4 | Paleta estendida BG do motor principal |
| F/G | 3 | Paletas de textura 3D, segmentos 0, 1, 4 ou 5 |
| F/G | 4 | Metades da paleta estendida BG principal |
| F/G | 5 | Paleta estendida OBJ principal |
| H | 2 | Paleta estendida BG secundária |
| I | 3 | Paleta estendida OBJ secundária |

Os modos que mapeiam BG/OBJ nas janelas CPU e o modo LCDC continuam sendo
tratados pelo mapa CPU existente. Modos não listados não são expostos como uma
vista interna nesta etapa.

## Comportamento de acesso

Um intervalo fora da capacidade da vista retorna falha (false). Uma página
sem banco mapeado lê zero e descarta escritas, sem criar armazenamento
substituto. A escrita em vista mapeada atualiza a geração da memória. Snapshots
guardam tanto os bytes físicos quanto os mapas de páginas, portanto continuam
representando o estado capturado mesmo depois de a memória viva ser remapeada.

Quando dois bancos são atribuídos à mesma página virtual, a implementação atual
mantém a primeira atribuição na ordem A–I. Isso é uma simplificação explícita:
não modela a combinação elétrica de leituras/escritas de bancos sobrepostos.
Os arranjos de Platinum usados como referência não dependem intencionalmente
desse conflito; a compatibilidade de sobreposição ainda precisa de trabalho e
testes específicos.

## Relação com Platinum e Eidos

A revisão autorizada de pret/pokeplatinum
(79f40c44924565dc1e88a498db9728f633dabe01) contém
GXLayers_SetBanks em src/gx_layers.c, que prepara os bancos de BG, OBJ,
texturas e paletas antes de habilitar as camadas. A estrutura GXBanks está
em include/gx_layers.h. A inicialização de menu consultada usa, entre
outros, A para BG principal, C para BG secundário, E para OBJ principal, I para
OBJ secundário, B para texturas e F/G para paletas de textura.

A revisão de Eidos e997721357ff9ec634cbc370f48262f01c686c40
(main, consultada em 07/12/2026) foi usada como referência de comportamento:
sdk/dsmem.c e sdk/dsmem.h distinguem as janelas da CPU das áreas VRAM
acessíveis apenas aos motores. O Arkeon mantém implementação e nomes próprios;
nenhum código do Eidos foi transplantado. A tabela de modos também foi
conferida com a documentação pública de registradores VRAM do libnds.

## Limites desta etapa

Esta entrega implementa a representação de memória e seus testes sintéticos.
Ela não conecta ainda todas as funções GX_SetBankFor* /
GX_ResetBankFor* da ABI Nitro, não sincroniza automaticamente qualquer
escrita C direta a VRAMCNT, e não liga as vistas ao rasterizador 3D ou ao
renderer 2D. A fronteira C atual de GX continua limitada às funções LCDC já
documentadas no código. Isso também não constitui prova de boot ou de execução
jogável de Pokémon Platinum.

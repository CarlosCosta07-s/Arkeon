# Mapeamento de VRAM do Nintendo DS

## Escopo implementado

O módulo `arkeon_renderer::vram` mantém os bytes físicos dos bancos A–I e
constrói mapas separados para as janelas acessíveis pela CPU e para os slots
consumidos pelos motores gráficos.

`arkeon_ds_services::DsVramMemory` é dona dos bytes físicos A–I e do
arquivo de registradores VRAMCNT/WRAMCNT. O intervalo
0x04000240..0x04000249 é lido/escrito pelo MMIO de `GuestMemorySession`;
WRAMCNT permanece em 0x247 e não provoca remapeamento VRAM.

A sessão também intercepta os acessos à janela CPU
0x06000000..0x07000000. O dispositivo constrói páginas de 16 KiB para Main BG,
Sub BG, Main OBJ, Sub OBJ e LCDC, aplica as regras de MST/offset e espelha as
quatro janelas de engine. A remapagem altera apenas a tabela de páginas; os
bytes físicos dos bancos não se movem nem são apagados. Páginas sem banco
mapeado leem zero e descartam escritas. O comportamento elétrico OR para
bancos sobrepostos continua fora do escopo; a primeira atribuição A–I vence.

`GuestMemorySession::vram_memory_snapshot()` captura os registradores e os
0xA4000 bytes físicos. O renderer permanece independente e recebe o snapshot por
`Vram::sync_physical_snapshot(physical_bytes, bank_controls)`. O
`Hardware2dRenderer` mantém uma instância de `Vram` persistente entre quadros:
reconstrói mapas/slots quando VRAMCNT muda e invalida a geração dos dados quando
os bytes físicos mudam. `Hardware2dHostSession` captura os snapshots de display
e VRAM da mesma `GuestMemorySession` e envia a cena ao renderer no caminho host.
A captura não acontece por acesso guest; o chamador deve executá-la depois do
commit visual do frame e antes do próximo step do jogo.

## Bancos físicos

| Banco | Tamanho | Offset físico | Registrador |
|---|---:|---:|---:|
| A | 128 KiB | 0x00000 | 0x240 |
| B | 128 KiB | 0x20000 | 0x241 |
| C | 128 KiB | 0x40000 | 0x242 |
| D | 128 KiB | 0x60000 | 0x243 |
| E | 64 KiB | 0x80000 | 0x244 |
| F | 16 KiB | 0x90000 | 0x245 |
| G | 16 KiB | 0x94000 | 0x246 |
| H | 32 KiB | 0x98000 | 0x248 |
| I | 16 KiB | 0xA0000 | 0x249 |

O armazenamento físico total é 0xA4000 bytes. O espaço entre VRAMCNT_G e
VRAMCNT_H é reservado ao registrador WRAMCNT.

## Decodificação VRAMCNT

- Bit 7 habilita o banco.
- Bits 0–2 selecionam MST.
- Bits 3–4 selecionam o offset de mapeamento.
- Para A e B, MST é reduzido aos dois bits inferiores.

A tabela de funções segue os modos observados no hardware e no port Eidos:
A/B podem ser mapeados em LCDC, Main BG, Main OBJ ou textura; C/D em LCDC,
Main BG, ARM7, textura ou Sub BG/OBJ; E em LCDC, Main BG/OBJ, paleta de
textura ou paleta BG estendida; F/G em LCDC, Main BG/OBJ, paletas de textura,
BG estendido ou OBJ estendido; H em LCDC, Sub BG ou paleta BG estendida do
sub engine; I em LCDC, Sub BG, Sub OBJ ou paleta OBJ estendida do sub engine.

## Janelas e slots

As janelas de CPU são Main BG (0x80000 bytes por período), Sub BG
(0x20000), Main OBJ (0x40000), Sub OBJ (0x20000) e LCDC (0xA4000). As quatro
janelas dos engines são expandidas até 2 MiB por espelhamento de páginas.

Os slots de hardware são Texture (512 KiB), Texture Palette (96 KiB), Main BG
Extended Palette (32 KiB), Main OBJ Extended Palette (8 KiB), Sub BG Extended
Palette (32 KiB), Sub OBJ Extended Palette (8 KiB) e ARM7 (256 KiB).

A CPU é mapeada em páginas de 16 KiB; os slots gráficos usam páginas de 8 KiB.
Leituras de páginas não mapeadas retornam zero. Escritas nelas são ignoradas.
A geração do mapa muda após remapeamento e a geração dos dados muda após
escritas, permitindo invalidar caches dependentes da VRAM.

## Política e limitações

Quando dois bancos reivindicam a mesma página, o mapa atual preserva a primeira
atribuição na ordem A–I. Isso é uma política determinística de host, não uma
simulação completa do barramento: leituras OR e difusão de escritas para bancos
sobrepostos ainda não estão implementadas.

O snapshot de VRAM e o remapeamento persistente já estão ligados ao caminho
host de `Hardware2dRenderer`. A memória guest de display agora inclui as
janelas de registradores principal/secundário, palette RAM e OAM, e
`Hardware2dHostSession` transforma esse estado em um canvas de duas telas.
Permanecem pendentes: as chamadas NitroSDK/GX do jogo ainda não escrevem por
uma ABI hospedeira ligada a uma sessão real de Platinum; display capture,
sobreposição elétrica OR dos bancos e os modos de saída VRAM/Main Memory ainda
não estão implementados. A camada de composição também omite BG0 3D até o
pipeline GX estar integrado. Portanto, o caminho sintético host já existe, mas
a composição de cenas reais de Platinum e o boot jogável ainda não estão
comprovados.

## Testes

Os testes unitários cobrem tamanhos/offsets A–I, habilitação, seleção de offsets,
espelhamento das janelas, slots de textura/paleta, Sub BG/OBJ, política
determinística de sobreposição, escritas pelas janelas e rejeição de intervalos
fora dos limites.

## Referências de comportamento

- Eidos: `sdk/dsmem.c` — mapa de VRAMCNT, janelas e slots de hardware.
- Eidos: `sdk/dsmem.h` — tamanhos dos espaços e contrato de acesso aos slots.
- Eidos: `engine/g2d/hwcompose.c` — leitura de VRAM pelas camadas do compositor.
- Eidos: `docs/engine-2d.md` — composição das duas telas a partir do estado de hardware.

O Eidos é usado como referência de comportamento e arquitetura. O módulo é
uma implementação própria em Rust; não incorpora seu código-fonte nem suas
estruturas internas.

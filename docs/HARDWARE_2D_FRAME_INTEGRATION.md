# Integração do frame 2D a partir do estado guest

## Objetivo

Este documento descreve o caminho host que transforma o estado gráfico de uma
sessão DS em duas telas RGBA8 e em um canvas de apresentação. O código está
dividido entre o serviço de memória guest, o renderer independente e o
adaptador de plataforma.

O Eidos continua sendo a referência de comportamento para a leitura de
DISPCNT/BGxCNT, VRAM, palette RAM, OAM, camadas, prioridade e composição. A
revisão consultada foi \`Project-Holon/eidos/main\` no commit
\`0c81629e7cc720aa484e047ae3275cbe0351fdd0\`, principalmente
\`engine/g2d/hwcompose.c\`, \`sdk/dsmem.c\` e \`docs/engine-2d.md\`.
O código de gameplay e renderer do Eidos não é copiado.

A fonte de jogo Platinum permanece \`pret/pokeplatinum\` na revisão fixada
\`79f40c44924565dc1e88a498db9728f633dabe01\`, com os créditos e a autorização
descritos em \`UPSTREAM_ATTRIBUTION.md\`.

## Caminho implementado

1. \`GuestMemorySession\` mantém VRAM física A–I e VRAMCNT, registradores de
   display dos dois engines, palette RAM e OAM.
2. A sessão publica snapshots imutáveis de VRAM e display. O snapshot gráfico
   contém 0x70 bytes de registradores por engine, 0x800 bytes de palette RAM,
   0x800 bytes de OAM e 0xA4000 bytes de VRAM física.
3. \`arkeon-renderer::hardware_2d::Hardware2dRenderer\` sincroniza os bancos e
   slots gráficos em uma instância persistente de \`Vram\`. Os mapas não são
   reconstruídos quando apenas os bytes dos bancos mudam.
4. Para cada engine, o coordenador decodifica DISPCNT/BGxCNT/HOFS/VOFS,
   constrói os fundos suportados, lê OAM/OBJ, resolve janelas e efeitos,
   compõe a pilha por prioridade e aplica master brightness.
5. O resultado principal/secundário é composto em dual-screen ou single-screen
   por \`compose_presented_frame\`.
6. \`arkeon-platform-host::Hardware2dHostSession\` lê os snapshots de uma
   \`GuestMemorySession\`. \`render_and_submit\` envia o canvas ao
   \`HostRenderHandle\`/WGPU existente.

O renderer não depende de uma janela, nem acessa ponteiros/endereços guest.
A captura dos snapshots precisa ocorrer no limite de frame acordado pelo
chamador; a implementação não cria um lock global que congele ARM9/ARM7 durante
todas as cópias. Portanto o chamador deve serializar a captura depois das
escritas visuais do frame e antes que o próximo step guest altere o estado.

## Cobertura do frame 2D

O coordenador usa os rasterizadores e compositores existentes do Arkeon:

- BG texto 4bpp/8bpp, scroll, mapas e tiles lidos da janela VRAM do engine.
- BG affine tiled, extended affine e bitmap indexed8/direct-color16 quando a
  configuração de BG mode corresponde ao construtor existente.
- OBJ 2D normal e affine, mapeamento 1D/2D, matriz OAM, prioridade e mosaico.
- OBJ mode 2 para formar a máscara de OBJ window.
- WIN0, WIN1, OBJ window e outside, com as máscaras de BG/OBJ/EFFECT.
- Prioridades de BG/OBJ, paleta normal, paleta BG estendida, alpha blend,
  brighten/darken e master brightness.
- Canvas de 256x192 por engine e apresentação das duas telas.

As janelas com limites que atravessam a origem horizontal/vertical usam
intervalos circulares do espaço de coordenadas. A máscara OBJ window é
resolvida antes da composição de cor e não pinta pixels visíveis.

## Limites explícitos

A existência desse caminho não declara que cenas de Pokémon Platinum já foram
renderizadas a partir de uma ROM ou que o jogo está executando no host.

O caminho atual ainda reporta/omite explicitamente:

- BG0 3D: falta o pipeline GX conectado como camada BG0.
- Large bitmap do DISPCNT mode 6: sem construtor automático de frame.
- Display modes VRAM e Main Memory: sem apresentação automática equivalente.
- OBJ semitransparente e bitmap OBJ: o rasterizador ainda recusa essas entradas;
  uma entrada ativa não suportada pode fazer o estágio OBJ ser omitido.
- OBJ extended palette: a configuração ainda não está conectada ao estágio OBJ.
- Display capture: não há captura do resultado composto para VRAM.
- Sobreposição física de bancos VRAM: o mapeador do host ainda usa a política
  determinística de primeira atribuição A–I, não o comportamento elétrico OR.
- DISPSTAT/VCOUNT/HBlank e temporização de scanline: pertencem à integração
  temporal do runtime e não são sintetizados por este coordenador.

O pipeline de BG também não é uma prova de equivalência pixel-a-pixel com
hardware/Eidos. As fixtures atuais são buffers sintéticos e validam contratos
locais; ainda falta comparar quadros de cenas reais e cobrir efeitos menos
comuns com evidência de Platinum.

## O que ainda impede uma sessão real de Platinum

A ponte de plataforma recebe uma \`GuestMemorySession\`, mas ainda não existe
um ciclo de vida completo que execute \`NitroMain\` original e produza essa
sessão a partir de chamadas NitroSDK/GX do jogo. A janela Winit/WGPU existente
continua sendo um host/presenter de diagnóstico; o método
\`Hardware2dHostSession::render_and_submit\` é um ponto de integração, não uma
confirmação de que o loop de Platinum já o chama.

A próxima etapa de integração com o jogo deve fornecer, em código original do
Arkeon, a superfície de escrita MMIO/GX necessária para que as chamadas de
Platinum atualizem os mesmos registradores, palette RAM, OAM e bancos VRAM que
o renderer consome. A auditoria dos callsites deve determinar quais funções
NitroSDK são realmente necessárias, em vez de criar stubs de sucesso ou
inventar estado gráfico.

A referência Platinum de inicialização confirma a ordem geral
\`InitSystem\` → \`InitVRAM\` → entrada/keypad → \`SaveData_Init\` → inicialização
de áudio/aplicação → loop com \`OS_WaitIrq(VBlank)\`. O renderer deve ser chamado
no ponto de frame apropriado desse runtime futuro, não em um segundo loop que
avance o jogo fora de ordem.

## Testes reproduzíveis

\`hardware_2d.rs\` valida um BG texto sintético através dos descritores e
rasterizadores de VRAM, e verifica composição de ambos os engines e rejeição
de snapshots truncados.

\`hardware_2d_host.rs\` valida o caminho GuestMemorySession → snapshots →
Hardware2dRenderer → canvas dual-screen. Também altera uma entrada de palette
RAM entre dois frames e verifica que a cor muda enquanto a geração do mapa VRAM
permanece estável.

Nenhuma fixture usa ROM, NARC, tilemap, textura, sprite, palette ou dado extraído
de Pokémon Platinum. Esses testes demonstram a integração do backing host e do
renderer sobre dados inventados; não substituem o teste com gameplay/recursos
reais autorizado no ambiente local do usuário.

# Execução de frames e cadência do Nintendo DS

## Referência Eidos consultada

Em 02/12/2026, o HEAD observado de Project-Holon/eidos/main era:

- Repositório: https://github.com/Project-Holon/eidos
- Revisão: \`f24aabffc38dd254894c0b0685ad17bbb1b7d467\`
- Documento: [docs/runtime.md](https://github.com/Project-Holon/eidos/blob/f24aabffc38dd254894c0b0685ad17bbb1b7d467/docs/runtime.md)

A referência distingue duas situações que o Arkeon também precisa distinguir.

### Pipeline controlado pelo host

O esqueleto de frame descrito pelo Eidos segue:

1. executar a lógica do frame;
2. chegar ao VBlank e confirmar o estado visual pendente;
3. renderizar a cópia já confirmada.

O motivo é a semântica do hardware: alterações de OAM e registradores de BG são preparadas em cópias/sombras durante o período visível e passam a ser o estado apresentado no limite de VBlank. Renderizar antes desse commit pode mostrar um frame de atraso.

### Boot do jogo real

O Eidos não substitui o loop de inicialização do jogo por um callback artificial. Quando executa o boot real, o NitroMain e o loop de threads do próprio jogo continuam responsáveis pelo fluxo. A plataforma gera o evento VBlank, o OS hospedeiro despacha a interrupção e as threads que aguardam em \`OS_WaitIrq\` são liberadas.

Esse detalhe é obrigatório para Platinum: o futuro boot do Arkeon deverá respeitar o loop de \`pret/pokeplatinum\`, os contratos \`OS_WaitIrq\`/VBlank e o scheduler real do jogo. O \`FrameDriver\` headless descrito abaixo não substitui NitroMain nem deve ser usado para avançar manualmente a lógica de uma sessão já conduzida pelo loop nativo do jogo.

## Cadência exata

A referência usa os fatos de hardware do DS:

- 355 pontos por linha;
- 263 linhas por frame;
- 6 ciclos por ponto;
- 560.190 ciclos de clock por frame;
- 33.513.982 Hz para o clock do sistema.

A duração nominal de um frame é, portanto, a fração exata:

\[
\frac{560190 \times 10^9}{33513982}\ \text{nanossegundos}
\]

O prazo do frame N precisa ser calculado a partir da época monotônica pela razão completa. Somar um período já arredondado a cada iteração acumula erro. A documentação Eidos descreve a reancoragem da cadência quando o host fica mais de quatro frames atrasado (por exemplo, ao retomar de suspensão ou de um breakpoint), em vez de tentar executar todo o backlog numa rajada.

## Implementação original no Arkeon

### \`arkeon_engine::frame_pacer\`

O \`FramePacer\`:

- calcula prazos absolutos com a mesma razão inteira do clock DS;
- arredonda cada prazo absoluto, sem acumular período arredondado;
- rejeita amostras monotônicas regressivas;
- reancora a época quando o atraso passa de quatro períodos;
- registra quantos prazos foram entregues e quantas reancoragens ocorreram;
- não dorme, cria threads nem acessa uma janela: o adaptador de plataforma aguarda o prazo.

### \`arkeon_engine::frame_driver\`

O \`FrameDriver\` fornece um pipeline síncrono e headless para testes e para subsistemas cuja atualização é controlada pelo host:

\`step -> VBlank/commit -> render\`

A API separa a lógica, o commit visual e a renderização por callbacks. Se o passo de lógica falhar, nenhum VBlank é sinalizado. Se a renderização falhar, o frame continua contado porque o commit já aconteceu.

O driver rejeita máscara VBlank vazia e detecta quando outro produtor avança o contador fora da sequência esperada. A regra operacional é manter somente um produtor de VBlank por sessão.

### \`GameRuntime::signal_vblank_with_commit\`

O método executa esta ordem:

1. incrementa o contador de frame/tick;
2. executa o commit visual fornecido pelo compositor;
3. sinaliza a fila de espera Rust;
4. despacha o handler C de VBlank.

Assim, o commit fica entre a atualização do relógio e o despertar dos consumidores C/Rust. O método antigo \`signal_vblank\` continua disponível e usa um commit vazio para preservar seu contrato.

## O que ainda não está implementado

- Não existe fonte real de VBlank proveniente de uma janela, compositor ou temporizador de plataforma.
- O pacer ainda não está ligado a espera/dormência do host, suspensão/retomada ou apresentação de GPU.
- O driver headless ainda não está conectado ao loop de eventos da aplicação.
- O boot real de Platinum, NitroMain, o scheduler do jogo e a cadeia de threads/IRQ ainda não estão integrados.
- A apresentação visual e a confirmação de buffers ainda não possuem renderer/target de janela operacional.

A presença desses módulos não significa que Platinum já executa um frame, que a janela apresente imagens ou que o jogo tenha dado boot.

## Próximas etapas

1. Implementar o adaptador de tempo/espera por plataforma usando prazos de \`FramePacer\`, sem presumir 60 Hz.
2. Integrar o evento VBlank real ao dispatcher host, aos waiters e ao commit do compositor.
3. Integrar as threads/OS necessárias para que o loop original de Platinum avance por \`OS_WaitIrq\` sem um segundo loop de gameplay concorrente.
4. Conectar a apresentação de buffers ao renderer e validar a ordem com testes headless e capturas sintéticas.
5. Somente então comprovar o primeiro boot visual reproduzível do jogo.

As implementações novas são do Arkeon. Eidos é referência de comportamento e de temporização; nenhum código, asset ou rotina interna dele foi incorporado nesta etapa.


## Frame pump do boot real e Timer 3

A revisão atual do Eidos (`f24aabffc38dd254894c0b0685ad17bbb1b7d467`) distingue o driver de teste do boot: no boot, NitroMain executa a lógica original e o host idle apenas faz passar o tempo/hardware enquanto as threads estão em espera. O Arkeon agora tem um `IdleFramePump` com esse escopo; ele não chama `FrameCallbacks::step` nem avança gameplay por fora de NitroMain.

`GameRuntime::signal_vblank_after_render` oferece a ordem específica do halt hook: avançar frame/tick, confirmar o estado VBlank, renderizar e só depois sinalizar/despachar IRQ. `FrameDriver` continua sendo um driver síncrono para fluxos controlados pelo host/headless.

O pump também consulta `poll_host_timer3_irq` em cada ciclo. Se um overflow acordar uma thread de jogo, o Idle entrega o token imediatamente e guarda o prazo de VBlank não concluído para a retomada. Isso não substitui um timer físico, não oferece polling sub-frame e ainda depende da inicialização de Timer 3 pelo jogo.


## Publicação de entrada

Quando uma `GuestMemorySession` é instalada pelo seu `ds_input_service()` no `GameRuntime`, os frames controlados pelo host publicam os sinais de entrada com o mesmo identificador do `FrameClock`. O `FrameDriver` faz isso antes da lógica do frame; o caminho de halt/idle usa `prepare_vblank_after_render` para publicar antes de levantar IF. Assim, os buffers que a lógica lê pertencem ao mesmo frame que será confirmado em VBlank. O adaptador de plataforma continua responsável por atualizar o estado host pendente entre frames.


## Roteamento lógico de entrada

A camada `arkeon_engine::input_router` agora separa estado físico host, eventos de script e injeções temporizadas. O `GameRuntime` publica a saída mesclada na `DsInputService` antes da amostragem automática ARM7/PXI. O roteador é opcional para preservar as fixtures que alimentam `GuestMemorySession` diretamente.

A referência funcional é o contrato de `sdk/input.h` e `sdk/input.c` do Eidos; a adaptação Rust e os limites da etapa estão em [INPUT_ROUTING.md](INPUT_ROUTING.md). A integração cobre reprodução headless e a fronteira de estado, não a captura de eventos físicos: teclado, gamepad, mouse, toque Android, foco e hot-plug ainda pertencem ao adaptador de plataforma, que não está conectado ao app.


## Modelo temporal sub-frame

O módulo `arkeon_engine::scanline_clock` calcula a fase do display a partir do tempo monotônico absoluto e da razão exata do clock DS. Ele fornece frame/linha/dot e deadlines absolutos para HBlank e início de scanline, sem acumular deriva por chamadas perdidas. O sinalizador VBlank fica ativo nas linhas 192–261 e é limpo ao iniciar a linha 262.

A camada MMIO agora publica essa posição quando recebe uma amostra: `DsDisplayMemory::update_scanline_timing` atualiza VCOUNT e os bits de status de DISPSTAT do engine principal. Os bits de status são somente leitura, os enables de IRQ são preservados e o comparador LYC usa nove bits (DISPSTAT[15:8] e DISPSTAT[7]). HBlank começa no dot 256, inclusive nas linhas ocultas; VBlank começa na linha 192. `GuestMemorySession::update_display_timing` expõe a operação ao backing guest.

`GameRuntime::update_platinum_display_timing` transforma as bordas habilitadas em pedidos IF HBlank/VBlank/VCount. Ele apenas registra os pedidos; os handlers continuam sendo tomados pelo dispatcher depois do retorno do callback de Halt.

**Limite atual:** o `IdleFramePump` ainda não consome os deadlines sub-frame nem chama essa API em cada borda. Portanto a publicação MMIO e o enfileiramento de IRQ já podem ser testados/invocados pelo host, mas HBlank/VCount ainda não avançam automaticamente durante o boot. O scheduler VAlarm também permanece pendente.

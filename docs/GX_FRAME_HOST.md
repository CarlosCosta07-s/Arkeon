# Integração do host de quadros Platinum

## Componentes

PlatinumFrameHostSession reúne o consumidor GX e a apresentação 2D. Cada chamada:

1. drena até max_fifo_entries entradas do PIPE guest;
2. agrega as entradas por opcode, executa o subconjunto GX suportado e trata SWAP_BUFFERS;
3. publica o estado matricial parcial no GXSTAT;
4. passa o framebuffer frontal 3D ao compositor 2D como BG0;
5. opcionalmente submete o canvas final ao presenter.

PlatinumFrameCallbacks implementa FrameCallbacks do engine. Ele recebe uma função step que prepara o estado guest e uma função commit_vblank executada no ponto de commit. O callback render só é chamado pelo FrameDriver depois do VBlank, então a composição não observa o estado do próximo frame antes de ele ser confirmado.

## Uso

O host constrói PlatinumFrameHostRequest com cena, formação, página de batalha e orçamento da FIFO. Em seguida cria PlatinumFrameCallbacks com a GuestMemorySession, a PlatinumFrameHostSession, as ApplicationSettings e as funções de avanço/commit guest. Por fim chama execute_platinum_frame ou FrameDriver::execute. Com with_render_handle, o canvas também é submetido ao presenter.

O callback guarda o PlatinumFrameHostOutput do último quadro e expõe last_rendered_frame para telemetria. O host pode retirar o resultado com take_last_output.

## Limites

A função step continua sendo fornecida pelo chamador. Esse contrato permite ligar uma CPU guest quando ela existir, mas não substitui sua implementação. O executável atual ainda é diagnóstico; nenhum ARM9 real executa código do cartucho e nenhum NitroMain é inicializado por esta sessão.

A integração atual cobre a drenagem de comandos GX suportados, a rasterização de cor/profundidade e o caminho de apresentação BG0. Testes de geometria, DMA/NDMA, backpressure e timing de barramento, IRQ21, Polygon/Vertex RAM, test result registers, materiais, iluminação, texturas e formatos NSBMD/NSBTX permanecem fora do escopo atual.

O SWAP_BUFFERS implementado troca framebuffers de software e não simula todos os registradores nem a dupla bufferização física do Nintendo DS.
# Decisão técnica: janela, eventos e apresentação

Data da avaliação: 07/12/2026.

## Objetivo

Disponibilizar uma camada de plataforma para Windows, Linux e Android sem contaminar o núcleo de execução DS com APIs de sistema. O núcleo recebe eventos normalizados, produz dois framebuffers RGBA8 e entrega um canvas de apresentação. A navegação e o ciclo de vida continuam específicos de cada plataforma.

## Decisão para o primeiro spike

### Janela e ciclo de eventos: winit 0.30.13

A consulta mais recente ainda aponta `0.30.13` como versão estável. A linha `0.31.0-beta` permanece pré-lançamento e não será usada no caminho principal.

A versão estável consultada é 0.30.13. A documentação lista Windows, Linux (X11/Wayland) e Android arm64 entre os alvos Tier 1. O modelo de eventos é baseado em ApplicationHandler/run_app; não devemos projetar o runtime em torno de um poll_events antigo. O event loop é responsável por janela, teclado, mouse, toque, foco, resize e ciclo de vida.

### Apresentação GPU: wgpu 31.0.1

A versão estável consultada continua em `31.0.1`. Para a primeira configuração de baixa latência, começar com `desired_maximum_frame_latency = 1` e comparar com `2` em medições reais, porque um frame em voo reduz latência mas limita a sobreposição CPU/GPU.

A versão consultada oferece Vulkan em Windows, Linux e Android, DX12 em Windows e OpenGL/GLES como backend secundário/de melhor esforço. O Arkeon deve tentar Vulkan quando disponível, oferecer fallback explícito e manter o compositor de software como caminho de diagnóstico e compatibilidade. Não assumir que toda GPU Android tem Vulkan funcional.

### Contrato de superfície e upload GPU

A camada de engine mantém uma máquina de estados sem dependência de Winit/wgpu: `SurfaceLifecycle` recebe retomada, suspensão, resize e perda de superfície, produzindo ações explícitas de criar, reconfigurar, descartar, recriar ou pular o frame. Eventos redundantes são idempotentes. Dimensões zero (minimização) não podem ser passadas a `Surface::configure`; o presenter deve pausar e aguardar dimensão válida.

O renderer prepara `GpuUploadFrame` com pitch RGBA8 alinhado a 256 bytes; o padding é zerado e o buffer pode ser reutilizado sem realocação. O `WgpuPresenter` está implementado no crate host: cria superfície/dispositivo de forma assíncrona, mantém staging buffer e textura RGBA8, faz `copy_buffer_to_texture` com encoder, e apresenta por pipeline de triângulo texturizado com sampler Nearest. A escala usa ajuste de aspecto uniforme (letterboxing) e a superfície trata Lost/Outdated/Suboptimal/Timeout/Occluded/minimização. O presenter já passou pela compilação do binário host em Ubuntu e Windows no commit `4bf2c79`; os testes dessa execução identificaram um erro de eixo no cálculo de aspecto, corrigido no commit `0847070`, cuja CI ainda está em execução. A camada ainda não está conectada ao callback `RedrawRequested` do `WindowHost` nem a um framebuffer real produzido pelo jogo.

### Ciclo de vida Android

A janela e a superfície não podem ser tratadas como objetos permanentes. No Android, aguardar `Resumed` antes de criar a superfície WGPU; em `Suspended`, descartar a superfície e os recursos dependentes dela; em retomadas redundantes, tornar as operações idempotentes. O loop do DS não pode continuar apresentando em uma superfície invalidada.

### Espera do frame e temporizador de alta resolução

`FramePacer` já calcula deadlines absolutos pela razão exata do clock DS. `IdleFramePump` aceita um `FrameWaiter` injetável. O backend Windows agora dispõe de `WindowsHighResolutionFrameWaiter`, que cria waitable timer com `CREATE_WAITABLE_TIMER_HIGH_RESOLUTION`, tenta o modo comum quando a flag não está disponível e recorre ao `thread::sleep` se a API falhar. Essa implementação não chama `timeBeginPeriod` globalmente; deve ser medida em execução antes de ser considerada equivalente ou superior ao ajuste de resolução de 1 ms do Eidos. Linux/Android ainda usam o waiter portátil até a integração dos respectivos backends. Não substituir o prazo absoluto por somas de sleeps arredondados.

### Gamepad: adaptador separado por plataforma

GilRs 0.11.2 oferece hot-plug e mapeamento unificado em Windows e Linux/BSD, mas a documentação declara Android sem suporte. Portanto, não será adotado como solução única multiplataforma. O contrato PlatformEvent/PlatformEventPump permanece a fronteira comum; Windows/Linux podem usar GilRs e Android precisa de adaptador nativo validado ou de uma alternativa que realmente suporte o alvo.

### SDL3 Rust: não será a dependência central neste momento

SDL3 cobre janela, eventos, áudio e dispositivos em nível C, e oficialmente suporta Windows, Linux e Android. Porém, o crate Rust sdl3 0.23.0 consultado informa que a migração ainda está em andamento e apresenta cobertura de documentação de aproximadamente 33%, com recursos ausentes ou incompletos. O Eidos continua sendo referência de comportamento, mas não precisamos reproduzir sua escolha de biblioteca quando outra arquitetura Rust tem melhor adequação aos alvos e ao ciclo de vida Android.

## Implementação inicial do host (07/12/2026)

O crate `arkeon-platform-host` já depende de Winit 0.30.13 e implementa `WindowHost` usando `ApplicationHandler`. A janela é criada no callback `resumed`, descartada em `suspended`, e eventos físicos de teclado, cursor, clique esquerdo, toque primário e foco são normalizados para `PlatformEvent`. `HostInputHandle` permite obter snapshots e publicar o estado mapeado no `InputRouter`.

A entrega atual inclui um executável opcional `arkeon-window-host` (`cargo run -p arkeon --features window-host --bin arkeon-window-host`) que abre uma janela host vazia para validar criação/fechamento e eventos. Ele não inicia NitroMain nem apresenta uma tela simulada do jogo. A implementação de `WgpuPresenter` já cria superfície, textura e pipeline, mas ainda não está conectada ao loop de redraw do `WindowHost` e não recebe frames do renderer. O handle de entrada pode ser obtido antes de consumir `WindowHost` com `run(self)`.

## Arquitetura aprovada para o spike

1. `arkeon-platform-host::WindowHost` usa `winit` para criar a janela e entregar eventos de janela/ciclo de vida (implementado; validação CI em andamento).
2. Adaptadores traduzem eventos nativos para `arkeon_engine::platform_events::PlatformEvent`.
3. `PlatformEventPump` acumula teclado, gamepad, ponteiro, hot-plug e perda de foco.
4. `PlatformInputMapper` aplica bindings, prioridade teclado/gamepad e transforma ponteiro em stylus usando `Viewport::window_to_touch`.
5. `InputRouterHandle` publica o estado DS no runtime.
6. O renderer produz framebuffers independentes Top/Bottom; `arkeon-renderer::present` monta o canvas.
7. `WgpuPresenter` mantém uma textura e staging buffer e envia o canvas para a superfície com resize, letterboxing e recuperação de superfície perdida (implementação pronta; integração com redraw pendente).
8. Android mantém tratamento próprio de suspensão/retomada, toque multitoque e controles virtuais; não se força navegação desktop no celular.

## Condições antes de adicionar dependências ao workspace

- Compilar o crate host em Windows, Linux e Android arm64 com dependências fixadas no `Cargo.lock` (CI atual).
- Criar janela, receber resize/foco/teclado/toque e fechar corretamente.
- Apresentar canvas RGBA sem alterar a ordem dos frames DS.
- Ligar `SurfaceLifecycle` aos callbacks `ApplicationHandler::resumed`, `suspended` e `WindowEvent::Resized`; descartar a superfície Android dentro do callback de suspensão.
- Ligar `WgpuPresenter` ao `WindowHost` via `RedrawRequested`, respeitando a geração da superfície e evitando criar o dispositivo no callback Android.
- Enviar `GpuUploadFrame` para o staging persistente e textura RGBA; manter os frames de jogo como única fonte de pixels.
- Testar superfície perdida, minimização e retomada.
- Medir pacing com janela visível, minimizada e em segundo plano; confirmar ausência de rajadas após suspensão e que o event loop não substitui o loop original do jogo.
- Medir o waiter Windows de alta resolução com janela visível, minimizada e em segundo plano; comparar jitter e consumo com o fallback portátil antes de declarar o pacing desktop concluído.
- Validar fallback software e Vulkan/GLES por backend.
- Gamepad Android só pode ser declarado concluído após teste em dispositivo real ou ambiente Android automatizado confiável.

Fontes oficiais verificadas na revisão de 07/12/2026: [winit 0.30.13](https://docs.rs/winit/0.30.13/winit/), [guia Android do winit](https://docs.rs/winit/0.30.13/winit/platform/android/), [wgpu 31.0.1](https://docs.rs/wgpu/31.0.1/wgpu/), [TexelCopyBufferLayout](https://docs.rs/wgpu/31.0.1/wgpu/struct.TexelCopyBufferLayout.html) e [SurfaceConfiguration](https://docs.rs/wgpu/31.0.1/wgpu/type.SurfaceConfiguration.html).

Nenhuma dependência gráfica foi adicionada ao workspace nesta decisão. A integração começa como spike isolado, para não tornar o build principal dependente de uma escolha ainda não validada nos três alvos.

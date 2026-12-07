# Decisão técnica: janela, eventos e apresentação

Data da avaliação: 07/12/2026.

## Objetivo

Disponibilizar uma camada de plataforma para Windows, Linux e Android sem contaminar o núcleo de execução DS com APIs de sistema. O núcleo recebe eventos normalizados, produz dois framebuffers RGBA8 e entrega um canvas de apresentação. A navegação e o ciclo de vida continuam específicos de cada plataforma.

## Decisão para o primeiro spike

### Janela e ciclo de eventos: winit 0.30.13

A versão estável consultada é 0.30.13. A documentação lista Windows, Linux (X11/Wayland) e Android arm64 entre os alvos Tier 1. O modelo de eventos é baseado em ApplicationHandler/run_app; não devemos projetar o runtime em torno de um poll_events antigo. O event loop é responsável por janela, teclado, mouse, toque, foco, resize e ciclo de vida.

### Apresentação GPU: wgpu 31.0.1

A versão consultada oferece Vulkan em Windows, Linux e Android, DX12 em Windows e OpenGL/GLES como backend secundário/de melhor esforço. O Arkeon deve tentar Vulkan quando disponível, oferecer fallback explícito e manter o compositor de software como caminho de diagnóstico e compatibilidade. Não assumir que toda GPU Android tem Vulkan funcional.

### Gamepad: adaptador separado por plataforma

GilRs 0.11.2 oferece hot-plug e mapeamento unificado em Windows e Linux/BSD, mas a documentação declara Android sem suporte. Portanto, não será adotado como solução única multiplataforma. O contrato PlatformEvent/PlatformEventPump permanece a fronteira comum; Windows/Linux podem usar GilRs e Android precisa de adaptador nativo validado ou de uma alternativa que realmente suporte o alvo.

### SDL3 Rust: não será a dependência central neste momento

SDL3 cobre janela, eventos, áudio e dispositivos em nível C, e oficialmente suporta Windows, Linux e Android. Porém, o crate Rust sdl3 0.23.0 consultado informa que a migração ainda está em andamento e apresenta cobertura de documentação de aproximadamente 33%, com recursos ausentes ou incompletos. O Eidos continua sendo referência de comportamento, mas não precisamos reproduzir sua escolha de biblioteca quando outra arquitetura Rust tem melhor adequação aos alvos e ao ciclo de vida Android.

## Arquitetura aprovada para o spike

1. `winit` cria a janela e entrega eventos de janela/ciclo de vida.
2. Adaptadores traduzem eventos nativos para `arkeon_engine::platform_events::PlatformEvent`.
3. `PlatformEventPump` acumula teclado, gamepad, ponteiro, hot-plug e perda de foco.
4. `PlatformInputMapper` aplica bindings, prioridade teclado/gamepad e transforma ponteiro em stylus usando `Viewport::window_to_touch`.
5. `InputRouterHandle` publica o estado DS no runtime.
6. O renderer produz framebuffers independentes Top/Bottom; `arkeon-renderer::present` monta o canvas.
7. `wgpu` envia o canvas para a superfície da janela, com resize e recuperação de superfície perdida.
8. Android mantém tratamento próprio de suspensão/retomada, toque multitoque e controles virtuais; não se força navegação desktop no celular.

## Condições antes de adicionar dependências ao workspace

- Spike de compilação Windows, Linux e Android arm64 com as versões fixadas.
- Criar janela, receber resize/foco/teclado/toque e fechar corretamente.
- Apresentar canvas RGBA sem alterar a ordem dos frames DS.
- Testar superfície perdida, minimização e retomada.
- Medir pacing e confirmar que o event loop não substitui o loop original do jogo.
- Validar fallback software e Vulkan/GLES por backend.
- Gamepad Android só pode ser declarado concluído após teste em dispositivo real ou ambiente Android automatizado confiável.

Nenhuma dependência gráfica foi adicionada ao workspace nesta decisão. A integração começa como spike isolado, para não tornar o build principal dependente de uma escolha ainda não validada nos três alvos.

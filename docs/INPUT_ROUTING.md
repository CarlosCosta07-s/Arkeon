# Roteamento de entrada host, scripts e injeções

## Referência funcional

Referência consultada: [Project-Holon/eidos](https://github.com/Project-Holon/eidos), revisão `19ba700de30ceeedaa20c7fbd4c0a69a1839c8b4` (06/12/2026).

Arquivos consultados:
- `sdk/input.h` e `sdk/input.c`: estado host, eventos de script, mesclagem por frame e injeção temporizada.
- `docs/input.md`: semântica de KEYINPUT, espelho ARM7, stylus e precedência das fontes.
- `engine/platform/platform.c`: fronteira entre eventos SDL e o estado lógico de entrada, prioridade de gamepad e rastreamento de dedos.
- `engine/ui/touchpad.c`: controles virtuais móveis, D-pad direcional, botões, retenção de taps rápidos e regiões consumidas pelo overlay.

O Eidos separa a camada de entrada lógica da camada de plataforma. O SDK recebe somente bits DS, estado da tampa e coordenadas de stylus; a plataforma converte teclado, gamepad, mouse e toque em estado host. Scripts e injeções são fontes separadas e determinísticas.

## Implementação Rust do Arkeon

`arkeon_engine::input_router` implementa a fronteira lógica independente de SDL:

- Estado host atualizado pelo adaptador de plataforma.
- Eventos absolutos de script: press, release, touch, untouch e lid.
- Parser textual compatível com os formatos documentados pelo Eidos, com comentários iniciados por `#`.
- Mesclagem de botões host/script por OR e stylus de script com precedência enquanto estiver pressionado.
- Tampa fechada quando host ou script sinalizam fechamento.
- Máscara de botões host/script consumidos por interfaces host; injeções permanecem visíveis ao jogo.
- Injeções limitadas a 3.600 frames, com contagem independente por botão e duração estendida quando uma nova injeção termina depois da atual.
- Eventos ordenados por (frame, sequência de inserção); eventos atrasados são aplicados no próximo limite de frame.
- Publicação idempotente: repetir o mesmo frame não envelhece injeções nem reaplica eventos.

`InputRouterHandle` compartilha o roteador com o runtime e o futuro adaptador de plataforma. `GameRuntime::publish_ds_input_frame` aplica a saída mesclada à mesma `DsInputService` da `GuestMemorySession` antes da amostragem ARM7/PXI e antes de o jogo observar o frame. O roteador é opcional para preservar o uso direto de `DsInputService::set_state` em fixtures e integrações que ainda não o instalaram.

## Mapeamento host já preparado

`arkeon_engine::platform_input` acrescenta um mapeador sem dependência de backend, que recebe snapshots normalizados e pode ser alimentado por SDL3 no desktop ou por eventos do sistema no Android:

- Teclado por scancode físico, com mapa padrão inspirado no Eidos (setas, X/Z/S/A, Q/E, Enter, Shift direito/Backspace).
- Gamepad pelo contrato SDL Gamepad: face buttons, ombros, Start/Back, D-pad, stick esquerdo e gatilhos.
- Prioridade exclusiva do gamepad enquanto ativo e por 400 ms após a última atividade; o teclado volta quando o período termina.
- Tab e clique do stick direito são expostos como avanço rápido separado, nunca como botão DS.
- Mouse/ponteiro só vira stylus se `Viewport::window_to_touch` localizar o ponto dentro da tela inferior, respeitando layout, letterbox e troca de telas.
- Mapas de teclado substituíveis e validados contra duplicidade.
- Controles virtuais multitoque configuráveis por regiões: D-pad de oito direções, botões que aceitam deslizar entre áreas, múltiplos dedos simultâneos e retenção de taps rápidos por quatro ciclos de pump.
- Mudanças de layout liberam dedos ativos; a camada de eventos sabe se um dedo pertence ao controle virtual e pode impedir que o mesmo toque seja tratado também como stylus/UI.

O módulo recebe scancodes SDL como identificadores numéricos, mas não depende nem inicializa SDL. Isso mantém o mesmo núcleo lógico utilizável no Windows, Linux e Android. A camada visual ainda precisa desenhar as regiões fornecidas ao `TouchControlMapper` e fornecer seus eventos multitoque.

## Limites ainda abertos

Esta etapa não cria eventos físicos nem uma janela. Ainda falta o backend SDL3/Android que bombeia eventos e produz os snapshots, incluindo hot-plug de controles, foco/perda de foco e multitouch. Também falta a interface visual dos controles touch no Android. O parser textual e os mapeadores já permitem testes headless e reprodução determinística, mas não substituem entrada física.

O mapeamento da janela para a tela inferior deve continuar usando `display_layout::Viewport::window_to_touch`, evitando uma segunda implementação de escala/letterbox. O estado lógico de entrada não deve depender de SDL, winit ou APIs Android.

## Testes de contrato

- Mesclagem de host, script e injeção.
- Precedência do stylus de script e combinação do estado da tampa.
- Máscara de host/script sem mascarar injeções.
- Ordenação de eventos e aplicação de eventos atrasados.
- Parser atômico e validação de sintaxe/coordenas.
- Limite de duração e expiração exata das injeções.
- Idempotência por número de frame e rejeição de frame regressivo.
- Publicação integrada no `GameRuntime`, verificando KEYINPUT e o espelho ARM7.

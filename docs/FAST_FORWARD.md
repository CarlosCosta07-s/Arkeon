# Avanço rápido

## Referência Eidos consultada

Em 02/12/2026, HEAD `cdcc39691aa5cbb82cc329162f247b4841106a0f` de Project-Holon/eidos/main: `docs/runtime.md` (camada de plataforma), `CHANGELOG.md` (0.2.8 e a correção de Alt+Tab, #34) e o comportamento descrito em `engine/platform/platform.c`. O 0.2.8 ainda constava como seção de desenvolvimento do changelog.

## Comportamento esperado

| Situação | Resultado |
| --- | --- |
| Modo segurar | Ativo enquanto o comando está pressionado |
| Modo alternar | Cada novo acionamento liga ou desliga |
| Velocidade configurada | 2×, 4× ou sem limite |
| F junto (teclado) | Pelo menos 4× |
| Shift esquerdo junto (teclado) | Sem limite |
| Janela sem foco | Novos acionamentos ignorados; o estado alternado permanece |
| Alt, Ctrl ou Super pressionado | Comando ignorado, para não disparar com Alt+Tab |
| Sessão bloqueada (multiplayer) | Desligado; o modo alternado não volta sozinho |
| Apresentação | A janela mantém a cadência e roda mais frames de lógica por imagem |

Padrões de associação da referência: Tab no teclado e clique do analógico direito no controle.

## Adaptação Platinum

O recurso é do host e não depende de conteúdo da quinta geração. Nada é gravado no save.

## Implementação Arkeon

- `arkeon_engine::fast_forward`: `FastForwardController` recebe a amostra normalizada dos comandos e as `PerformanceSettings` já persistidas, e devolve `FastForwardRate`.
- `FrameDriver::execute_burst`: executa step e VBlank/commit para cada frame e renderiza só o último.
- O modo sem limite continua até o prazo de apresentação, com teto de 64 frames (escolha do Arkeon).

## Verificação e limites

Testes sintéticos nos dois módulos. **Ainda não é utilizável pelo jogador:** não há janela, adaptador de entrada, boot do jogo, associações padrão aplicadas, indicador na tela nem áudio. No boot real, o loop de `pret/pokeplatinum` continua conduzindo o jogo; o `FrameDriver` não o substitui.

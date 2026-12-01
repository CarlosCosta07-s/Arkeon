# Modo de uma tela (visão unificada)

Meta do Arkeon: oferecer em Pokémon Platinum o mesmo tipo de experiência do port de Black no Eidos, incluindo o modo de uma tela. Este documento registra o desenho próprio do Arkeon, inspirado no [design de visão unificada do Eidos](https://github.com/Project-Holon/eidos/blob/main/docs/unified-view.md) (MIT). Nenhum código ou inventário de cenas do Eidos foi copiado; as cenas de Black não valem para Platinum.

## Princípios

- Não existe "tela base". Uma cena é uma **receita**: lista ordenada de camadas, cada uma um recorte de uma das duas telas do DS colocado num canvas lógico.
- O canvas lógico parte de 256x192 e pode crescer; a apresentação à janela só escala o canvas final, preservando a proporção.
- Placeholders (tela preta ou sem conteúdo da cena) são omitidos pela receita.
- A tela inferior é a única com painel de toque; o toque é mapeado de volta pela camada interativa mais ao topo.

## Implementado (`arkeon_engine::display_layout`)

- `Layout::dual` (empilhado ou lado a lado), `Layout::single(Screen)` e `Layout::new` para receitas arbitrárias, com validação de limites.
- `Viewport::fit`: ajuste com bordas, escala fracionária ou inteira.
- Mapeamento janela → canvas → painel de toque (0..255, 0..191), inclusive para camadas esticadas, sem estourar o painel.
- Testes de bordas, camadas sobrepostas, retângulos inválidos e overflow.

## Ainda não existe

- Compositor 2D que produza as duas telas (depende de registradores/VRAM/OAM do DS).
- Receitas por cena de Platinum (campo, batalha, menus, Pokétch), que só podem ser desenhadas quando as cenas rodarem e forem inventariadas.
- Alternância de tela em tempo de execução, interface de configuração e entrada por teclado/toque do SO.

## Ordem de trabalho

1. Boot e compositor 2D das duas telas (modo dual como referência de correção).
2. Modo de uma tela simples: alternar entre superior e inferior.
3. Inventário de cenas de Platinum e receitas unificadas, começando pelo campo e pelos menus.

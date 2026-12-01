# Política de ROM, dados e arquivos privados

Arkeon é distribuído sem cópias de Pokémon Platinum ou de qualquer conteúdo extraído do jogo. Cada usuário deve selecionar sua própria cópia legalmente obtida.

## Nunca versionar

- ROMs `.nds` e imagens de cartucho de outros formatos;
- arquivos extraídos de NitroFS ou arquivos NARC;
- modelos, texturas, sprites, mapas, fontes, diálogos, músicas e efeitos sonoros do jogo;
- saves reais, patches binários ou arquivos derivados que reconstruam conteúdo protegido;
- capturas que revelem dados proprietários sem autorização para distribuição.

A regra vale para commits, issues, pull requests, Actions, artefatos de CI, releases e documentação.

## Tratamento local

A seleção e leitura do cartucho ocorrem no dispositivo do usuário. Cache, dados temporários e saves ficam em diretórios privados da aplicação, fora da árvore Git, e precisam ser reconstruíveis ou exportáveis pelo usuário. O aplicativo deve explicar o que será criado antes de extrair dados em uma pasta local.

## Testes

Testes automatizados usam estruturas sintéticas, pequenos buffers artificiais e valores inventados. Não incluir arquivos do jogo como fixtures. Uma hash publicada pode ser mantida como identificador de revisão, sem armazenar o arquivo correspondente.

## Comunicação

Não anunciar ROMs, assets, firmware ou conteúdo protegido como parte de uma release. Toda distribuição deve conter somente código e componentes genéricos necessários ao aplicativo, observadas as licenças de suas dependências.

Arkeon é um projeto independente e não é afiliado, patrocinado ou endossado pela Nintendo, The Pokémon Company, Creatures ou GAME FREAK.

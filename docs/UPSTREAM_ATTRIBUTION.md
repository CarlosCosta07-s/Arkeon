# Atribuição e procedência de pret/pokeplatinum

## Fonte upstream

- Projeto: Pokémon Platinum decompilation
- Repositório: https://github.com/pret/pokeplatinum
- Branch de referência: `main`
- Revisão inicial fixada: `79f40c44924565dc1e88a498db9728f633dabe01`
- Commit upstream: [Fix mapproc on windows (#1337)](https://github.com/pret/pokeplatinum/commit/79f40c44924565dc1e88a498db9728f633dabe01)
- Data do commit: 29/11/2026
- Caminho local: `external/pokeplatinum` (ignorado pelo Git do Arkeon)

## Créditos obrigatórios

A descompilação de Pokémon Platinum é trabalho do projeto **pret** e de seus colaboradores. O Arkeon reconhece e preserva essa autoria. O responsável pelo Arkeon informa ter recebido autorização direta do responsável pelo repositório `pret/pokeplatinum` para utilizar a fonte no desenvolvimento do Arkeon, sob a condição expressa de manter os créditos de pret.

Crédito de referência a ser mantido nas páginas do projeto e nos materiais de distribuição:

> Pokémon Platinum decompilation: pret contributors — https://github.com/pret/pokeplatinum

Os avisos de autoria, comentários de copyright e demais notices encontrados nos arquivos upstream não devem ser removidos. Quando uma unidade upstream for modificada, a alteração deverá ser identificada sem apagar sua proveniência. O Arkeon não reivindica autoria sobre o código de descompilação.

## Situação da autorização

A autorização comunicada ao responsável pelo Arkeon é específica para o uso da fonte no projeto e condicionada à preservação dos créditos. A raiz do repositório upstream não apresenta um arquivo `LICENSE` nem uma licença geral declarada nos metadados consultados. Portanto:

- não afirmar que `pret/pokeplatinum` possui uma licença geral MIT, GPL ou equivalente;
- não apresentar a autorização específica como uma licença geral concedida a terceiros;
- manter os créditos de pret em documentação, interface de créditos e materiais de distribuição;
- preservar avisos e autoria nos arquivos integrados;
- revisar o escopo da autorização antes de qualquer forma de redistribuição que exceda o uso comunicado ao responsável pelo Arkeon.

## Obter a fonte fixada

Com Git instalado, execute:

```bash
./scripts/sync_pokeplatinum.sh
```

O script baixa somente o commit fixado abaixo em modo de checkout esparso. A lista atual inclui `src/coins.c`, `include/coins.h`, `src/camera.c` e `include/camera.h` (API de câmera original de Platinum compilada no host), `src/vram_transfer.c` e `include/vram_transfer.h` (fila de transferência de VRAM original, compilada sobre o gerenciador Gfd host), além dos headers necessários a `PlayerSave` e aos metadados de `SaveData`, além de `platinum.us/main.lsf.in`, das listas SHA-1 de outputs e de `rom_rev1.ini`. Esses últimos arquivos são somente metadados de build usados para conferir `overlay_sources.tsv`; o checkout não baixa os `.sbin`, uma ROM ou os fontes de todos os overlays. Os detalhes exatos ficam em `scripts/sync_pokeplatinum.sh`. O script valida o SHA após o checkout e recusa sobrescrever uma pasta não relacionada ou uma cópia local com alterações não commitadas. O destino é `external/pokeplatinum`, já ignorado pelo `.gitignore` do Arkeon.

- Revisão: `79f40c44924565dc1e88a498db9728f633dabe01`
- Não acompanhar automaticamente a branch upstream.
- Atualizações só entram após auditoria de fontes, headers, ferramentas, dependências e condições de uso; depois atualize este documento e rode a CI.

## Separação de código e dados

- A árvore upstream é mantida como checkout local e não é copiada para o Git do Arkeon.
- Camada hospedeira, runtime, serviços DS, renderer, áudio e integração de plataforma desenvolvidos pelo Arkeon devem continuar identificados como código do Arkeon.
- ROMs, firmware, saves e dados extraídos do usuário permanecem fora do Git, da CI, de artefatos e de releases.
- A integração de cada unidade de jogo será registrada por caminho, símbolo, commit de origem, dependências e modificações.

## Atualização deste registro

Atualize este documento sempre que a revisão upstream mudar ou quando o responsável pelo Arkeon comunicar uma nova condição de autorização. Este registro descreve a informação fornecida ao projeto; não substitui nem amplia os termos da autorização recebida.

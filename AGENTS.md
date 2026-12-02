# Instruções obrigatórias para agentes do Arkeon

Antes de qualquer alteração, leia:
1. `docs/EIDOS_REFERENCE_POLICY.md` — regra permanente de referência e adaptação;
2. `docs/EIDOS_PARITY_PLAN.md` — escopo completo de paridade e estado verificado;
3. `docs/REFERENCES.md` e, quando tocar em SDK/compatibilidade, `docs/SDK_REUSE.md`;
4. `CONTRIBUTING.md` e `docs/DATA_POLICY.md`.

## Regra central

Eidos é a referência principal e contínua de comportamento, experiência, funções, modos, opções e qualidade. Antes de implementar ou alterar um subsistema relevante, confira a versão atual de Eidos (branch `main`), registre SHA/data e identifique o fluxo real. Depois adapte o comportamento ao Pokémon Platinum e implemente a solução no código e na arquitetura próprios do Arkeon.

O objetivo é paridade funcional com o Eidos para os recursos que façam sentido em Platinum. Não aceite simplificações ou placeholders como substitutos da meta de paridade. Não apresente recurso como concluído sem implementação e teste reproduzível.

## Implementação e propriedade

- Não copiar código de gameplay, engine, renderer, áudio, UI, assets, temas, ferramentas, patches, scripts ou estruturas internas do Eidos/OpenPlatinum.
- As implementações novas do Arkeon devem ser próprias. O Eidos é referência de comportamento e de princípios técnicos de alto nível, não uma fonte de implementação.
- O repositório já contém uma exceção histórica e limitada de primitivas genéricas MIT do Eidos em `arkeon-ds-sdk-compat`, listada em `docs/SDK_REUSE.md`. Preserve os avisos de licença e a proveniência, não amplie essa exceção e não use isso como autorização para copiar outros módulos.
- O código do jogo deve vir de `pret/pokeplatinum` somente conforme a autorização e a atribuição registradas em `docs/UPSTREAM_ATTRIBUTION.md`. Não misture código de Pokémon Black/White.
- Não invente equivalentes de quinta geração. Pokétch, Underground, Union Room, Contests e Battle Frontier só devem ser usados quando existir equivalência funcional real em Platinum.

## Regras do repositório

- Trabalhe apenas em `main`. Nunca crie branches.
- Verifique o estado atual antes de editar; preserve trabalho de outros colaboradores e não o substitua sem autorização.
- Não inclua ROMs, firmware, saves reais, dados extraídos, arquivos NARC do jogo, assets protegidos, patches binários ou payloads em Git/CI/issues/releases.
- Mantenha Rust como linguagem principal; C somente para integrações estreitas e justificadas.
- Não introduza emulador ou interpretador de CPU ARM.
- Não crie botões ou opções sem comportamento real e sem mensagem/fallback honesto.
- Execute formatação, testes e Clippy; informe claramente o que foi e o que não foi verificado.
- Não amplie o escopo atual Windows x64, Linux x64 e Android arm64 sem decisão técnica explícita do usuário.

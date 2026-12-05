# Contribuindo com Arkeon

## Fluxo Git

- A branch de desenvolvimento é exclusivamente `main`.
- Não criar branches alternativas.
- Trabalhar em alterações pequenas e coerentes, sempre conferindo o estado atual de `main` antes de publicar.
- Não sobrescrever alterações existentes sem inspecionar o diff e a finalidade dos arquivos.

## Organização

- Um módulo deve ter uma única responsabilidade clara.
- Evitar dependências circulares entre crates.
- Manter formatos e parsers sem dependência de interface, GPU ou sistema operacional.
- Preferir tipos explícitos, validação de limites e erros compreensíveis.
- Documentar decisões arquiteturais em `docs/`.

## Código e referências

- Código específico de gameplay e dados de Pokémon Platinum só podem ser integrados após esclarecer a licença e a permissão da fonte de descompilação.
- Eidos é a referência funcional e comportamental principal; consulte sempre `docs/EIDOS_REFERENCE_POLICY.md` antes de um incremento relevante.
- Não copiar nem transplantar código, patches, assets, temas, ferramentas, scripts ou subsistemas de Eidos/OpenPlatinum. Implementações novas devem ser originais do Arkeon e adaptadas aos contratos reais de Platinum.
- Há uma exceção histórica e limitada: primitivas genéricas MIT do Eidos já isoladas em `arkeon-ds-sdk-compat`, documentadas em `docs/SDK_REUSE.md`. Preserve os avisos e a proveniência; não amplie essa exceção. Ela não é autorização para reutilizar outros componentes.
- A fonte de gameplay é exclusivamente `pret/pokeplatinum`, conforme autorização e créditos descritos em `docs/UPSTREAM_ATTRIBUTION.md`; não integrar código de Black/White.
- Bibliotecas genéricas adicionais só podem ser usadas quando houver necessidade técnica, licença compatível, função registrada e aprovação das regras do projeto. Para cada dependência externa, registre em docs/REFERENCES.md a versão exata, licença, finalidade, features ativadas/desativadas e impacto nos alvos; prefira default-features = false e não habilite capacidades que o Arkeon não usa.
- Não introduzir um emulador ou intérprete de CPU ARM como atalho.

## Qualidade

Antes de considerar uma alteração pronta, execute `bash scripts/check.sh` (sincroniza o upstream e repete as verificações principais da CI) ou os comandos abaixo:

```bash
cargo fmt --all -- --check
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

Cada parser deve incluir testes para entradas truncadas, tamanhos extremos, offsets inválidos e dados malformados. As fixtures devem ser sintéticas.

## Conteúdo proibido no Git

Consulte `docs/DATA_POLICY.md`. Nunca commitar ROMs, arquivos extraídos, assets, saves, patches ou conteúdo proprietário do jogo.

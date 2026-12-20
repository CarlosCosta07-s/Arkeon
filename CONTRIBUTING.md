# Contribuindo com Arkeon

## Fluxo Git

- A branch de desenvolvimento é exclusivamente `main`.
- Não criar branches alternativas.
- Trabalhar em alterações pequenas e coerentes, sempre conferindo o estado atual de `main` antes de publicar.
- Não sobrescrever alterações existentes sem inspecionar o diff e a finalidade dos arquivos.

## Organização

- Um módulo deve ter uma única responsabilidade clara.
- Evitar dependências circulares entre crates, bibliotecas C e componentes de plataforma.
- Manter formatos e parsers sem dependência de interface, GPU ou sistema operacional quando possível.
- Manter fronteiras de linguagem explícitas, com contratos FFI documentados.
- Documentar decisões arquiteturais em `docs/`.

## Código e referências

- Código específico de gameplay e dados de Pokémon Platinum devem vir exclusivamente da fonte autorizada `pret/pokeplatinum`, conforme a autorização e os créditos descritos em `docs/UPSTREAM_ATTRIBUTION.md`.
- Eidos é a referência funcional principal e também uma fonte permitida de código reutilizável sob MIT. Consulte `docs/EIDOS_REFERENCE_POLICY.md` e siga obrigatoriamente `docs/EIDOS_REUSE_POLICY.md` antes de importar ou adaptar qualquer componente.
- Preserve `LICENSE`, avisos de copyright e atribuição dos arquivos Eidos incorporados. Registre revisão, arquivos, modificações, dependências, licença e testes.
- A licença MIT do repositório Eidos não se estende automaticamente a `aletheia`, a bibliotecas de terceiros, a assets, a dados de jogos ou a outros repositórios. Não integre código de gameplay de Black/White nem conteúdo extraído.
- Classifique cada candidato como importação direta, adaptação, reutilização parcial ou não reutilizável. Não copie o repositório inteiro nem carregue dependências de Black/White sem necessidade.
- `docs/SDK_REUSE.md` registra as primitivas MIT integradas historicamente; não é uma lista exaustiva de futuras reutilizações.
- A arquitetura é multilíngue: Rust, C99, C++, Kotlin/Java, Python e linguagens de shader são permitidas quando justificadas. Não reescreva módulos funcionais apenas para uniformizar a linguagem. C++ não é requisito para componentes Eidos, cuja base de port é C99.
- Para dependências externas, registre versão exata, licença, finalidade, features e impacto nos alvos em `docs/REFERENCES.md`; prefira configurações mínimas e não habilite capacidades sem uso.
- Não introduzir um emulador ou interpretador de CPU ARM como atalho.

## Qualidade

Antes de considerar uma alteração pronta, execute as verificações relevantes para os módulos tocados. Para o workspace Rust, use:

```bash
cargo fmt --all -- --check
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

Para componentes C/C++ incorporados, execute a compilação com warnings habilitados e os testes CTest ou equivalentes configurados para o módulo. Para integração multiplataforma, valide Windows x64, Linux x64 e Android arm64 separadamente quando houver toolchain disponível.

Cada parser deve incluir testes para entradas truncadas, tamanhos extremos, offsets inválidos e dados malformados. As fixtures devem ser sintéticas.

## Conteúdo proibido no Git

Consulte `docs/DATA_POLICY.md`. Nunca commitar ROMs, arquivos extraídos, assets, saves, patches ou conteúdo proprietário do jogo.

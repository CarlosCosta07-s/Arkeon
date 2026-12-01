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
- Componentes genéricos de Eidos ou OpenPlatinum podem ser reutilizados quando a licença permitir e houver compatibilidade técnica comprovada. Preservar copyright, texto completo da licença e registrar revisão, arquivos de origem e adaptações.
- Não transplantar subsistemas inteiros de outro jogo nem copiar serviços que dependam de endereços, RAM, IPC, SDK ou assets específicos sem auditar o contrato de Platinum.
- Bibliotecas genéricas podem ser adicionadas como dependências, com licença e função registradas.
- Não introduzir um emulador ou intérprete de CPU ARM como atalho.

## Qualidade

Antes de considerar uma alteração pronta:

```bash
cargo fmt --all -- --check
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

Cada parser deve incluir testes para entradas truncadas, tamanhos extremos, offsets inválidos e dados malformados. As fixtures devem ser sintéticas.

## Conteúdo proibido no Git

Consulte `docs/DATA_POLICY.md`. Nunca commitar ROMs, arquivos extraídos, assets, saves, patches ou conteúdo proprietário do jogo.

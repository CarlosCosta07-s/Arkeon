# Arkeon

**Projeto independente de reimplementação nativa de Pokémon Platinum para PC e Android.**

Arkeon está sendo desenvolvido em Rust. A proposta é reconstruir os sistemas do jogo como um motor nativo: ler os dados da cópia fornecida pelo próprio usuário, interpretar os formatos do Nintendo DS e executar os sistemas de mapas, eventos, interface, batalhas, áudio e salvamento sem emular uma CPU ARM.

> **Estado atual: fundação técnica.** O repositório ainda não executa o jogo. A primeira entrega estabelece a organização do código, validação inicial do cabeçalho `.nds`, política de dados e documentação.

## Objetivos

- Um único núcleo Rust compartilhado entre Windows, Linux e Android.
- Motor nativo próprio, sem núcleo de emulador e sem interpretação da CPU ARM9/ARM7.
- Leitura dos dados diretamente de uma ROM fornecida pelo usuário, sem distribuir ROM ou arquivos extraídos.
- Separação entre formatos de cartucho, sistemas do jogo, renderização, áudio e plataforma.
- Testes automatizados para leitores de arquivos, formatos, scripts e sistemas de jogo.
- Interface escalável: teclado/controle no PC e controles táteis no Android.

## Plataformas

| Plataforma | Meta | Estado |
| --- | --- | --- |
| Windows x64 | Build nativa | Planejada |
| Linux x64 | Build nativa | Planejada |
| Android arm64 | APK nativo | Planejada |

A compatibilidade será marcada como concluída somente depois de builds e testes reais em cada plataforma.

## Referências de arquitetura

As referências são fontes de estudo, não bases de código. **O código de Arkeon será escrito especificamente para este projeto.**

- [Project Holon / Eidos](https://github.com/Project-Holon/eidos): arquitetura multiplataforma, separação de runtime e plataforma, fluxo da ROM do usuário e testes.
- [OpenPlatinum](https://github.com/shinzarou-eng/OpenPlatinum): reimplementação nativa de Platinum, divisão por subsistemas, leitura dos formatos Nitro e VM de eventos.
- [pret / pokeplatinum](https://github.com/pret/pokeplatinum): referência documental para comportamento e formatos de Pokémon Platinum.

Consulte [docs/REFERENCES.md](docs/REFERENCES.md) para os limites de uso das referências.

## Estrutura do repositório

```text
Arkeon/
├── app/                         # Aplicação executável e inicialização
├── assets/
│   └── branding/                # Identidade vetorial gerada por código
├── crates/
│   ├── engine/                  # Estado e coordenação do motor
│   └── nds-format/              # Leitura e validação dos formatos do cartucho
├── docs/                        # Arquitetura, referências, plano e política de dados
├── tools/
│   └── icon-generator/          # Gerador Rust do ícone vetorial
├── .github/workflows/           # Verificações automáticas
├── Cargo.toml                   # Workspace Rust
└── README.md
```

Cada módulo tem uma responsabilidade definida. Veja [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Primeira verificação local

Com Rust estável instalado:

```bash
cargo test --workspace
cargo run -p arkeon -- caminho/para/Pokemon-Platinum.nds
cargo run -p arkeon-icon-generator -- assets/branding/arkeon.svg
```

O executável atual verifica o cabeçalho e a identidade do cartucho. Ele **não inicia a partida nem extrai os arquivos do jogo** nesta etapa.

## Dados e direitos

O usuário deve selecionar sua própria cópia legalmente obtida. ROMs, dados extraídos, imagens, modelos, músicas, fontes proprietárias, saves e patches do jogo não devem ser enviados ao Git, à CI ou às releases. Consulte [docs/DATA_POLICY.md](docs/DATA_POLICY.md).

Arkeon é um projeto de fã independente, sem vínculo ou endosso da Nintendo, The Pokémon Company, Creatures ou GAME FREAK. Pokémon e Pokémon Platinum são marcas e propriedades de seus respectivos titulares.

## Desenvolvimento

O projeto utiliza somente a branch `main`. Não crie branches alternativas. Antes de adicionar um subsistema, documente sua responsabilidade e mantenha as dependências entre módulos explícitas. Veja [CONTRIBUTING.md](CONTRIBUTING.md).

---

<sub>Arkeon — desenvolvimento inicial. Recursos anunciados como metas não representam funcionalidades já implementadas.</sub>

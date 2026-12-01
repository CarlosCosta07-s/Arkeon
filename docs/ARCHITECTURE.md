# Arquitetura do Arkeon

## Princípios

1. **Código original:** a lógica de jogo, leitores de formatos e sistemas de plataforma escritos para Arkeon serão implementações próprias em Rust.
2. **Sem emulação:** Arkeon não executará instruções ARM9/ARM7 e não incluirá um núcleo de emulador.
3. **Dados externos:** o usuário fornece o cartucho; o projeto contém apenas código e documentação genérica dos formatos.
4. **Núcleo portátil:** regras de jogo e leitura de dados não dependem diretamente de APIs do Windows, Android ou de uma janela gráfica.
5. **Responsabilidade única:** cada crate tem um limite claro e testes próprios.

## Stack planejada

- **Linguagem:** Rust estável, edição 2024.
- **Janela e eventos de plataforma:** `winit`.
- **Renderização:** `wgpu`, com backend escolhido conforme o dispositivo.
- **Interface do aplicativo:** `egui`, separada da interface do jogo.
- **Áudio:** camada própria de abstração; a biblioteca de saída será escolhida após o protótipo.
- **Android:** mesma lógica Rust, integração nativa e empacotamento APK/NDK. Controles táteis ficam na camada de entrada.

Essas bibliotecas são infraestrutura genérica, não fontes de implementação dos sistemas de Pokémon Platinum. O parser e a lógica do jogo permanecem próprios.

## Camadas

```text
Aplicação / interface / seleção de cartucho
                 |
Adaptadores de plataforma
janela · entrada · armazenamento · áudio
                 |
Runtime do Arkeon
frame loop · estados · eventos · scripts
                 |
        +--------+---------+
        |                  |
Sistemas do jogo       Renderizador
mapas · jogador        2D · 3D · composição
batalhas · itens
menus · salvamento
        |                  |
        +--------+---------+
                 |
Formatos e dados
NDS · NitroFS · NARC · gráficos · áudio
```

## Módulos previstos

| Caminho | Responsabilidade |
| --- | --- |
| `app/` | Inicialização, seleção de ROM e composição do aplicativo. |
| `crates/nds-format/` | Cabeçalho, NitroFS/FAT/FNT, NARC e leitores binários sem dependência de UI. |
| `crates/engine/` | Estado do motor, ciclo de vida, relógio, eventos e coordenação. |
| `crates/game-data/` | Decodificação tipada de dados do jogo, sem armazenar conteúdo no repositório. |
| `crates/game-systems/` | Mapas, colisão, movimento, eventos, batalhas, inventário e progressão. |
| `crates/renderer/` | Composição 2D/3D, câmeras, materiais, texturas e apresentação. |
| `crates/audio/` | Leitura e reprodução dos formatos de áudio do jogo. |
| `crates/platform/` | Janelas, controles, diretórios, arquivos e serviços do SO. |
| `tools/` | Ferramentas genéricas e reproduzíveis, como o gerador do ícone. |

Módulos ainda não criados são destinos de organização, não funcionalidades concluídas.

## Fluxo de cartucho

1. O usuário seleciona um arquivo `.nds` local.
2. O leitor valida tamanho mínimo, cabeçalho, CRC e código de jogo.
3. O verificador identifica região e revisão quando os dados conhecidos permitirem.
4. O leitor NitroFS cria uma visão lógica do conteúdo, sem escrever arquivos na árvore Git.
5. Os dados são lidos sob demanda; caches ficam em diretório privado e reconstruível.
6. Cada parser possui testes com fixtures sintéticas, nunca ROMs ou dados reais do jogo no Git.

## Renderização e sincronização

O desenho não deve ficar acoplado à lógica de mapa ou batalha. O runtime produz estado de cena; o renderer o consome e compõe as camadas. A compatibilidade visual será construída em etapas: geometria, projeção, textura e composição; depois efeitos específicos, transparência, animações e pós-processamento. A cadência do jogo e o relógio de simulação devem ser independentes do VSync da tela.

## Testabilidade

- Parsers: testes unitários com bytes sintéticos e limites malformados.
- Scripts: testes por opcode, sequência e estado de execução.
- Runtime: testes sem janela e sem GPU.
- Renderer: testes de transformação/composição e capturas com dados sintéticos.
- Plataforma: testes de build e smoke tests separados por sistema operacional.

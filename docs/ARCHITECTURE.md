# Arquitetura do Arkeon

## Direção principal: port nativo guiado por descompilação e reutilização licenciada

Arkeon seguirá um modelo de port nativo para Pokémon Platinum, aproveitando código do jogo autorizado e reutilizando componentes portáveis do Eidos quando a licença, as dependências e a compatibilidade permitirem. A meta não é emular ARM9/ARM7 nem reescrever manualmente cada rotina do jogo em um interpretador. O executável combina unidades C de Platinum, componentes MIT do Eidos selecionados e serviços próprios de plataforma.

A arquitetura fica dividida em quatro partes:

1. **Código do jogo:** unidades de `pret/pokeplatinum`, obtidas na revisão fixada e mantidas em checkout local ignorado pelo Git. O responsável pelo Arkeon informa ter recebido autorização direta para uso, condicionada à preservação dos créditos de pret. A atribuição e a revisão estão em `docs/UPSTREAM_ATTRIBUTION.md`.
2. **Componentes reutilizados do Eidos:** módulos genéricos cobertos pela MIT, depois de auditoria arquivo a arquivo, dependências e testes. Eles devem permanecer identificados e isolados, com os avisos upstream preservados.
3. **Camada de compatibilidade e adaptação Platinum:** implementa ou adapta os contratos do NitroSDK, serviços DS, estruturas e comportamentos necessários ao código de Platinum. Pode combinar C99 e Rust por FFI explícita.
4. **Runtime e plataformas Arkeon:** janela, entrada, composição, GPU, áudio, armazenamento, loop de frames, diagnóstico, interface e empacotamento para PC e Android. Os módulos podem usar Rust, C/C++, Kotlin/Java, Python e shaders quando houver justificativa técnica.

O Eidos é uma fonte de implementação permitida para componentes cobertos pela licença MIT declarada em seu repositório; não é uma autorização para copiar `aletheia`, código de gameplay de Black/White, assets, tabelas, textos ou dados de jogo. A autorização de código de jogo do Arkeon continua separada e limitada a `pret/pokeplatinum`. A regra detalhada de licenças, classificação e integração está em `docs/EIDOS_REUSE_POLICY.md`.

## Fonte de jogo autorizada e compilação hospedeira

O arquivo `pokeplatinum-main.zip` fornecido durante o desenvolvimento é uma árvore de trabalho do projeto `pret/pokeplatinum`. Seu README descreve a iniciativa como uma descompilação em andamento.

A configuração de build dessa árvore é voltada a produzir uma ROM Nintendo DS: usa compiladores Metrowerks (`mwccarm`, `mwldarm`, `mwasmarm`), configurações de CPU ARM946E/ARM5TE e dependências NitroSDK, NitroSystem, NitroWiFi e NitroDWC. Portanto, o build atual não é uma configuração pronta para Windows/Linux/Android. O trabalho nativo exigirá uma compilação hospedeira separada e uma camada de substituição para serviços e dispositivos do DS.

A raiz do upstream não declara uma licença geral. O Arkeon registra separadamente a autorização específica comunicada pelo responsável do projeto, sem apresentá-la como uma licença geral. Os arquivos integrados mantêm seus avisos de autoria, os créditos de pret são preservados e cada nova unidade passa por auditoria de dependências e testes reproduzíveis.

## Camadas de execução

```text
Aplicativo Arkeon
seleção de cartucho · configurações · interface
                     |
Plataforma hospedeira
Windows · Linux · Android · entrada · áudio · janela
                     |
Runtime nativo Arkeon
frame loop · scheduler · relógio · logs · estado
                     |
Camada de compatibilidade original
OS · FS · heap · IRQ · IPC · memória · serviços DS
                     |
Código de jogo descompilado
unidades C compatíveis, compiladas para o host
                     |
Dados locais do usuário
ROM verificada · NitroFS · arquivos NARC · saves
```

A camada de compatibilidade não emula uma CPU. Ela fornece APIs e comportamento de serviços que o código de jogo chama, além de representar somente os dispositivos e registradores necessários ao conjunto de unidades integrado. Componentes importados do Eidos podem fornecer partes dessas capacidades quando forem genéricos e compatíveis; as adaptações específicas de Platinum permanecem separadas.

## Organização planejada

| Caminho | Responsabilidade |
| --- | --- |
| `app/` | Inicialização, seleção do cartucho e composição do aplicativo. |
| `crates/engine/` | Ciclo de vida, coordenação de sessão e estado econômico mínimo do jogador. |
| `crates/pokeplatinum/` | Wrappers Rust e compilação host de unidades de jogo autorizadas, começando por `src/coins.c`. |
| `crates/ds-services/` | Serviços hospedeiros sem ABI C ainda: arenas, heaps aninhados e modelo do header de alocação de Platinum; consulte `docs/HEAP_SERVICE.md`. |
| `crates/nds-format/` | Cabeçalho NDS, NitroFS/FAT/FNT, NARC e leitores binários. |
| `crates/ffi-probe/` | Fixture C sintética para verificar a chamada C/Rust e layout ABI; não é a ABI do DS nem contém lógica do jogo. |
| `crates/ds-abi/` | Tipos estáveis e interfaces de compatibilidade expostas ao código de jogo. |
| `crates/ds-services/` | Serviços hospedeiros de memória, arquivos, heap, relógio, interrupções e IPC. |
| `crates/renderer/` | Composição 2D/3D nativa, câmeras, texturas e apresentação. |
| `crates/audio/` | Decodificação, sequenciamento e mistura de áudio. |
| `crates/platform/` | Janela, entrada, diretórios, armazenamento e integração por SO. |
| `tools/` | Ferramentas genéricas e reproduzíveis, como o gerador do ícone. |
| `external/` | Checkout local e não versionado de fontes externos, somente quando permitido. |

O crate `arkeon-pokeplatinum` já compila a unidade upstream `Coins`; `GameRuntime` conecta esse estado a uma sessão headless durante a fase de carregamento. `PlayerSaveView` mede e confere o layout C/Rust e acessa o campo coins em uma página PlayerSave já isolada. `GameRuntime` pode restaurar e atualizar esse campo nessa página. O caminho upstream para encontrar a página no arquivo é `SaveData_GetCoins → PlayerSave → SaveData_SaveTable → pageInfo`; a resolução depende de `gSaveTable`, do alinhamento de todas as páginas e da validação dos blocos Normal/Boxes. A auditoria e os requisitos estão em `docs/SAVE_DATA_INTEGRATION_AUDIT.md`; o parser do arquivo bruto e a reconstrução dos setores ainda não foram implementados. Já existe um validador de footer/CRC16 para blocos reconstruídos e um construtor Rust que reproduz o cálculo de páginas/blocos a partir de tamanhos brutos fornecidos. Os tamanhos reais das 38 `sizeFunc` ainda não foram ligados; seleção de cópia e persistência transacional continuam pendentes. Os outros crates listados continuam sendo destinos planejados, não recursos implementados.

## Regras de integração de código de jogo

- Cada unidade integrada deve ter origem, revisão, dependências e símbolos externos documentados.
- A compilação para o host não deve alterar silenciosamente a semântica da unidade original.
- Substituições de serviços do DS ficam na camada de compatibilidade, não espalhadas pelo código de jogo.
- Uma unidade ainda sem implementação de dependências deve falhar explicitamente; não deve receber um stub que simule sucesso.
- Uma unidade compilada e testada em host não significa que o jogo inteiro já funcione.
- O checkout externo não será incluído no Git do Arkeon e arquivos da ROM não serão colocados no repositório.
- `GameRuntime` só avança para `Ready` depois de restaurar o estado econômico de uma página PlayerSave válida; a leitura dos setores e a gravação transacional do arquivo completo continuam responsabilidade de uma etapa de dados ainda não implementada.

## Fluxo do cartucho

1. O usuário escolhe um arquivo `.nds` local.
2. O leitor valida cabeçalho, CRC, tamanho e código de jogo.
3. A identidade regional/revisão é confrontada com os perfis conhecidos.
4. Os arquivos necessários são lidos ou extraídos para cache privado, verificável e reconstruível.
5. Os serviços de sistema de arquivos do DS resolvem caminhos para os dados locais.
6. O jogo e a camada hospedeira acessam os dados por interfaces documentadas.

## Renderização e sincronização

A apresentação nativa será separada da lógica do jogo. O runtime controla a cadência de simulação e os limites de frame/vblank; o renderer consome o estado e compõe as duas telas em layout adaptável. A primeira meta visual é uma cena de boot verificável, antes de avançar para mapas e batalhas. Geometria, projeção, textura, transparência, janelas 2D e efeitos devem ser implementados e testados por etapas.

## Testabilidade

- **ABI e serviços:** testes de contrato para parâmetros, memória, retornos e estados.
- **Formatos:** fixtures sintéticas para cabeçalhos, FAT/FNT, NARC e dados malformados.
- **Runtime:** testes sem janela e sem GPU.
- **Renderer:** testes de transformação e capturas com dados sintéticos.
- **Plataformas:** builds e smoke tests separados para Windows, Linux e Android.
- **Integração do jogo:** cada grupo de unidades só recebe status concluído com dependências atendidas e teste reproduzível.

## Paridade funcional com Eidos

A referência de comportamento e de cobertura funcional é mantida em [EIDOS_PARITY_MATRIX.md](EIDOS_PARITY_MATRIX.md). A matriz usa o HEAD mais recente consultado do Eidos, separa recursos compatíveis de funções específicas de Black/White e define critérios de validação antes de declarar paridade. Ela não altera a regra de implementação original do Arkeon nem substitui a prioridade do primeiro boot nativo de Pokémon Platinum.

## Backend multiplataforma

A decisão técnica de janela, event pump, gamepad e apresentação GPU está registrada em [PLATFORM_BACKEND_DECISION.md](PLATFORM_BACKEND_DECISION.md). A escolha ainda depende de um spike Windows/Linux/Android antes de adicionar dependências gráficas ao workspace.

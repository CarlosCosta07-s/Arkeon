# Auditoria preliminar de reutilização do Eidos

Data da auditoria documental: 2026-12-08  
Repositório: https://github.com/Project-Holon/eidos  
HEAD de `main` consultado: `279f67100a5cc5f2bccd255cd6f02e6a8a8ac4ce`  
Licença declarada na raiz do Eidos: MIT — copyright Oukil Ilias (2026).

> Esta é uma triagem de arquitetura baseada na documentação pública do Eidos. "Candidato a importar" não significa código já copiado, integrado, compilado ou validado no Arkeon. Antes da importação, cada arquivo, aviso de licença, dependência e chamada externa precisa ser inspecionado.

## 1. Candidatos prioritários

| Componente Eidos | Conteúdo descrito pelo upstream | Decisão preliminar | Adaptação exigida |
|---|---|---|---|
| `engine/platform/` | Janela SDL3, teclado/controle/toque, dispositivo de áudio e frame pacer | Candidato forte a importação direta | Adaptar lifecycle, diretórios, entrada e callbacks ao runtime Arkeon; validar Windows/Linux/Android |
| `engine/frame/` | Convenção de frame DS, VBlank e relógio/tick | Candidato forte a importação/adaptação | Ligar ao loop e scheduler reais de Platinum; manter ordem step/VBlank/render comprovada |
| `engine/g2d/` | BG, OBJ/OAM, affine, janelas, efeitos de cor e composição 2D; C99 puro, sem SDL | Candidato forte a importação direta | Confirmar registradores/VRAM e formatos efetivamente usados por Platinum; integrar com estado DS de Arkeon |
| `engine/g3d/` | Matrizes fx32, display lists GX, texturas Nitro, NSBMD/NSBTX e rasterização software; C99 puro, sem SDL | Candidato forte a importação/adaptação | Validar materiais, modelos, textura, comandos GX e convenções dos assets de Platinum; comparar imagens |
| `engine/audio/` | SDAT/SSEQ, SBNK/SWAR/SWAV, sequenciador e mixer de 16 canais; C99 puro, sem SDL | Candidato forte a importação/adaptação | Comparar opcodes e dados SDAT de Platinum; resolver aproximações documentadas pelo Eidos antes de declarar áudio completo |
| Backends em `engine/platform/` | OpenGL 3.3/ES 3.0, SDL3 GPU e shaders/backends nativos | Candidato forte, após o renderer software | Verificar dependências, suporte real no Android e contrato de snapshot; manter fallback software |

A documentação do Eidos descreve os módulos g2d, g3d e áudio como bibliotecas C99 sem SDL e sem código de terceiros. Isso favorece a separação do código do jogo, mas não substitui a inspeção dos arquivos nem a validação com dados Gen IV.

## 2. Candidatos que precisam de seleção por função

| Componente | O que pode ser reaproveitado | O que não deve ser transplantado sem adaptação |
|---|---|---|
| `sdk/dsmem.c` | Modelo de endereçamento DS, memória, VRAM/OAM e registradores genéricos | Mapeamentos de objetos, endereços e callbacks específicos do boot de Black/White |
| `sdk/os_alloc.c`, `sdk/os_arena.c` | Algoritmos genéricos de heap/arena e contratos NitroSDK | IDs, tamanhos, estruturas e pressupostos específicos do jogo-alvo |
| `sdk/os_irq.c`, `sdk/os_interrupt.c`, `sdk/os_tick.c`, `sdk/os_thread.c` | Estado de IRQ, espera, relógio e sincronização que correspondam ao contrato DS | Ordem, handlers, registros e dependências exclusivos dos callsites de Black/White |
| `sdk/fs.c`, `sdk/overlay.c`, `sdk/vfs.c`, `sdk/narc.c` | Algoritmos genéricos de NitroFS, overlays e leitura NARC | Tabelas de arquivo, IDs, nomes, chamadas e regras de mods exclusivas de Eidos/Black/White |
| `sdk/pxi.c` e `sdk/arm7/` | Modelo genérico de IPC FIFO/PXI, se compatível com Platinum | Respostas de comandos ARM7 e IDs que dependam do driver de Black/White |
| Ferramentas de revisão | Utilitários que aceitem fixtures e dados genéricos | Ferramentas dependentes de mapas, cenas e posições de câmera de Unova |

Arkeon já possui leitores de formatos, serviços de arquivo, estruturas de renderer e infraestrutura de mods. Não criar uma segunda implementação paralela sem antes comparar cobertura, maturidade, API e custo de manutenção. Quando o módulo Eidos for melhor, preferir substituição planejada do componente incompleto com uma camada de compatibilidade, em vez de manter dois motores concorrentes.

## 3. Fora do escopo de transplante

- Código de gameplay, overlays e lógica descompilada de Pokémon Black/White.
- Fontes de jogo, ferramentas ou conteúdo do repositório separado `aletheia`.
- ROMs, assets, tabelas, textos, mapas, modelos, músicas, efeitos sonoros e dados extraídos de Black/White.
- Posições de câmera, cenas ou receitas específicas de mapas de Unova.
- Spot Editor ou Scene Editor sem reescrita/adaptação para os dados e mapas de Platinum.
- Testes/oráculos que importem ferramentas ou dados do repositório `aletheia`. Criar testes sintéticos e oráculos independentes usando contratos e dados permitidos de Platinum.

## 4. Lacunas conhecidas que impedem declarar paridade automaticamente

- O documento de áudio do Eidos registra que os opcodes SSEQ `0xA0`, `0xA1` e `0xA2` são aproximações/argumentos ainda não derivados naquele projeto. A implementação só poderá ser considerada completa depois de confirmar o comportamento usado por Platinum.
- Os leitores NSBMD/NSBTX e o rasterizer precisam ser confrontados com os modelos, materiais, texturas e comandos de Platinum; a validação do Eidos em Black/White não prova compatibilidade universal.
- O frame loop do Eidos descreve a convenção DS, mas o scheduler e a ordem de inicialização de Platinum precisam ser ligados conforme o upstream autorizado.
- O backend SDL3 e os backends GPU devem ser compilados e exercitados nos três alvos do Arkeon, não presumidos portáveis porque existem no upstream.

## 5. Plano de integração recomendado

1. Comparar os módulos atuais do Arkeon com `engine/frame/` e `engine/platform/`; selecionar um único loop e um único presenter.
2. Importar o conjunto mínimo de `engine/g2d/` como componente C99 isolado e criar wrapper/API para o runtime Arkeon.
3. Integrar `engine/g3d/` e backends GPU depois que o caminho software 2D/3D for reproduzível.
4. Integrar `engine/audio/` com testes SDAT/SSEQ de Platinum e saída SDL3.
5. Auditar os shims `sdk/` um por um para reaproveitar algoritmos DS genéricos sem copiar o boot ou os callsites de Black/White.
6. Comparar e remover, quando seguro, as implementações parciais duplicadas do Arkeon, mantendo testes de regressão.
7. Atualizar o inventário de licenças e proveniência e executar builds/tests em Windows x64, Linux x64 e Android arm64.

## 6. Contratos multilíngues

- C99 pode fornecer o engine reutilizado do Eidos e as APIs compatíveis com Platinum.
- Rust pode continuar coordenando runtime, serviços, parsing e módulos que já ofereçam vantagem real.
- Fronteiras C/Rust devem usar C ABI estável, handles opacos quando útil e ownership/duração dos buffers documentados.
- Kotlin/Java ficam restritos à camada Android quando necessário; Python às ferramentas; shaders à GPU.
- C++ é permitido, mas só entra quando uma dependência ou um componente concreto justificar o custo.

## 7. Fontes consultadas

- `Project-Holon/eidos/LICENSE`
- `Project-Holon/eidos/CMakeLists.txt` — projeto declara C99.
- `Project-Holon/eidos/docs/architecture.md`
- `Project-Holon/eidos/docs/runtime.md`
- `Project-Holon/eidos/docs/engine-2d.md`
- `Project-Holon/eidos/docs/engine-3d.md`
- `Project-Holon/eidos/docs/audio.md`
- `Project-Holon/eidos/docs/graphics-backends.md`
- `Project-Holon/eidos/docs/files.md`
- `Project-Holon/eidos/docs/building.md`


## Status de importação após o primeiro incremento

Em 2026-12-08, o commit `781aeb90f66d92c1b63a99c81384f760dc98eef05f2f2e83e85be9bfd9ce4261` adicionou ao Arkeon os arquivos-fonte genéricos de `engine/g2d`, `engine/g3d`, `engine/audio`, `engine/frame`, a licença e os grupos SDL3/OpenGL/SDL3 GPU/shaders selecionados. O crate `arkeon-eidos-native` compila os motores C99 e está ligado ao `arkeon-renderer`.

O primeiro adaptador compara a identidade matricial 4x4 e os tamanhos dos sete formatos de textura com as rotinas Rust existentes. O passo seguinte também expõe uma chamada para o rasterizador GX software, permitindo que o renderer Rust execute a implementação nativa em testes de framebuffer.

A camada SDL3 ainda não substitui a janela Winit/WGPU: o host upstream depende de UI, embedding e fluxos de configuração específicos de Eidos. Os backends e shaders foram importados com licença preservada, mas ainda precisam de um adaptador Arkeon e validação nos alvos Windows, Linux e Android. A CI deve decidir o estado real do build C99; não marque o port como concluído apenas pela presença dos fontes.


## Atualização de cobertura — 17/12/2026

Esta auditoria preliminar foi complementada por [docs/EIDOS_FUNCTION_COVERAGE.md](EIDOS_FUNCTION_COVERAGE.md), que compara a árvore atual do Eidos, o snapshot vendorizado, a lista de compilação C, os equivalentes já existentes nos crates DS do Arkeon e os bloqueadores do primeiro boot. Consulte a matriz nova como fonte do estado atual; as decisões preliminares e o registro de importação acima permanecem como histórico da primeira auditoria.

# Modelo de port nativo inspirado no Eidos

Este documento registra como a arquitetura do Eidos será adaptada para Pokémon Platinum. Ele separa o que é intenção do projeto, o que foi observado nas fontes e o que ainda depende de prova técnica.

## O que significa seguir o Eidos

Eidos não é simplesmente um leitor de ROM com uma janela. A arquitetura documentada compila unidades de código de jogo descompiladas para o host e fornece uma implementação hospedeira das APIs do DS e das partes de hardware usadas por essas unidades.

Arkeon adotará a mesma direção:

1. selecionar unidades de código de Platinum que possam ser integradas;
2. compilar essas unidades para Windows/Linux/Android, sem executar instruções ARM;
3. implementar os serviços de sistema e dispositivos necessários em camadas próprias;
4. manter renderer, áudio, frame loop e plataforma separados;
5. ampliar a cobertura gradualmente, com símbolos faltantes declarados como não implementados.

O Eidos é a referência contínua de comportamento, capacidade funcional e princípios de alto nível do port. O código, os serviços, as ferramentas, a arquitetura interna e os assets do Eidos não são fontes de implementação para novas funcionalidades do Arkeon. Novos serviços de compatibilidade, memória, arquivos, OS, entrada, gráficos, áudio e UI serão escritos pelo Arkeon e adaptados aos contratos reais de Platinum.

O repositório já contém uma exceção histórica e limitada de primitivas genéricas MI e algumas rotinas matemáticas de baixo nível sob MIT, isoladas e identificadas em [SDK_REUSE.md](SDK_REUSE.md). Essa exceção não pode ser ampliada. Não copiar nem transplantar novos componentes do Eidos. Nenhum subsistema completo ou código de gameplay de Black foi incorporado.

## Fronteira de propriedade do código

| Parte | Origem |
| --- | --- |
| Compatibilidade DS e serviços específicos de Platinum | Implementações originais do Arkeon; somente a exceção MIT já existente em `crates/ds-sdk-compat` permanece isolada e não será ampliada |
| Leitores de formatos e ferramentas do projeto | Implementações originais do Arkeon |
| Unidades de código recuperadas do jogo | Fonte externa de descompilação, com origem e termos próprios |
| ROM e dados extraídos | Arquivos locais fornecidos pelo usuário; nunca versionados |

A expressão "código próprio" se aplica ao código de port e às ferramentas criadas neste repositório. Código de jogo proveniente de `pret/pokeplatinum` não será apresentado como autoria do Arkeon. O responsável pelo Arkeon informa ter recebido autorização direta do responsável pelo repositório para utilizar a fonte, sob a condição de manter os créditos de pret. A fonte upstream é obtida por script para `external/pokeplatinum`, uma pasta local ignorada pelo Git, e fica fixada na revisão registrada em `docs/UPSTREAM_ATTRIBUTION.md`. Cada arquivo integrado manterá avisos de autoria existentes; modificações do Arkeon serão identificadas e rastreadas.

## O que o ZIP de pret/pokeplatinum mostra

Na revisão do ZIP `pokeplatinum-main.zip` fornecido nesta conversa:

- O README descreve o projeto como uma descompilação ainda em andamento.
- O `Makefile` usa Meson/Ninja e gera a ROM `pokeplatinum.us.nds`.
- A configuração de compilação define `arm946e` e `arm5TE`, com compiladores `mwccarm`, `mwldarm` e `mwasmarm`.
- O build declara dependências NitroSDK, NitroSystem, NitroWiFi, NitroDWC, libvct e libsyscall.
- O README documenta revisões americanas Rev. 0 e Rev. 1.
- A raiz do repositório consultado não apresenta arquivo `LICENSE` nem uma licença geral declarada nos metadados do GitHub.
- Em 1º de dezembro de 2026, a branch `main` aponta para `79f40c44924565dc1e88a498db9728f633dabe01`; essa é a revisão inicial fixada pelo Arkeon.
- O responsável pelo Arkeon informa ter recebido autorização direta do responsável pelo upstream para utilizar a fonte, com a condição de preservar os créditos de pret.

Esses pontos mostram que a árvore upstream é uma base de descompilação para reconstruir uma ROM DS, não uma configuração de compilação host pronta. Não basta trocar o compilador ARM por Clang: as chamadas ao SDK, os registradores, o modelo de memória, interrupções, sincronização e formatos de build precisam de uma camada hospedeira.

A autorização específica para o Arkeon é registrada separadamente e não será descrita como uma licença geral do repositório upstream. O Arkeon preservará créditos, avisos existentes e proveniência por arquivo. A integração de fontes será incremental, com auditoria de dependências e respeito às condições comunicadas pelo responsável do upstream.

## Plano de integração

### 1. Auditoria de fonte e símbolos

- Manter a revisão exata da árvore de descompilação pelo script `scripts/sync_pokeplatinum.sh`; atualizações só entram após revisão e teste.
- Inventariar fontes C, assembly, bibliotecas e arquivos gerados.
- Identificar símbolos que chamam NitroSDK ou dependem de hardware.
- Mapear um caminho inicial pequeno: inicialização, relógio, alocação e leitura de arquivos.
- Registrar origem, autoria, avisos e condição de uso de cada implementação integrada; preservar os créditos de pret e identificar alterações feitas pelo Arkeon.

### 2. Prova de compilação host

- Trabalhar dentro da autorização direta recebida para uso da fonte, preservando os créditos de pret e registrando cada unidade integrada.
- Escolher uma unidade sem dependências de registradores ou assembly ARM.
- Compilar essa unidade para uma biblioteca host com ABI documentada.
- Testar a chamada a partir do runtime Rust.
- Registrar limitações de ABI, ponteiros, alinhamento, endianness e tipos fixos.

Uma função que compila isoladamente comprova apenas a prova de conceito da unidade; não comprova boot nem compatibilidade do jogo.

### Integração upstream atual: Coins

A primeira unidade real do jogo integrada ao build host é `src/coins.c`, obtida do checkout local de `pret/pokeplatinum` fixado em `79f40c44924565dc1e88a498db9728f633dabe01`. O crate `arkeon-pokeplatinum` compila o arquivo upstream diretamente por `crates/pokeplatinum/src/coins_upstream.c`, sem copiar `coins.c` para o Git do Arkeon. A sincronização usa checkout esparso de `src/coins.c` e `include/coins.h` para `external/pokeplatinum`, que é ignorado pelo Git.

A shim `nitro.h` fornece os tipos primitivos necessários às unidades e o comportamento fail-stop de `GF_ASSERT`; não é uma implementação completa do NitroSDK. O wrapper Rust `CoinCase` expõe as seis operações de moedas e seus testes preservam o wrap de `u16` observado no código upstream.

A prova de layout compila os headers upstream de `PlayerSave` em C e mede tamanho, alinhamento e offsets. A representação `#[repr(C)]` Rust é comparada em execução nos testes Linux/Windows: tamanho 44, alinhamento 4, `TrainerInfo` em 4, `coins` em 36, `PlayTime` em 38 e padding final em 42. `PlayerSaveView` exige correspondência exata e tamanho suficiente, lê e escreve coins little-endian sem tocar nos demais bytes. `GameRuntime` restaura economia de uma página PlayerSave já isolada e pode gravá-la de volta. A CI passa em Linux x64 e Windows x64; Android arm64 compila e liga o mesmo C/Rust, sem execução em dispositivo.

O validador `SaveBlockFooter::parse` está implementado para um bloco Normal/Boxes já reconstruído: confere layout, tamanho, assinatura, ID e CRC16/CCITT sobre os bytes anteriores ao footer. Também foi criado `build_save_data_page_map`, que reproduz a fórmula upstream de `SaveTableEntry_BodySize`, os offsets cumulativos de páginas, a adição de um footer por grupo de bloco e o arredondamento de setores. Testes sintéticos confirmam os offsets e limites. O construtor ainda recebe tamanhos brutos fornecidos: não obtivemos nem ligamos os 38 valores reais de `sizeFunc`. Ainda não reconstrói blocos a partir de setores do save bruto, não seleciona cópias primária/backup, não integra scripts, não inicializa o campo e não representa boot ou jogabilidade. A cadeia completa está em [SAVE_DATA_INTEGRATION_AUDIT.md](SAVE_DATA_INTEGRATION_AUDIT.md).

### Experimento local já realizado

A primeira unidade escolhida foi `src/coins.c`: seis funções de lógica de moedas, sem chamadas diretas a renderização ou registradores. Com Clang 17, foi compilada para um objeto ELF x86-64 usando apenas uma camada temporária de tipos e asserção, criada fora do repositório. Um harness C local exercitou as seis funções em cenários comuns e passou.

Esse experimento é uma **prova de viabilidade de compilação**, não uma integração. O objeto, o harness e os headers temporários permaneceram em `/tmp/arkeon-native-probe`; nada foi copiado para o Git, para a CI ou para releases. O ABI e a semântica dos serviços ainda precisam ser conferidos contra as versões corretas do SDK. Os detalhes da compilação estão em [HOST_C_PROBE.md](HOST_C_PROBE.md), e a auditoria de pré-cabeçalho, chamadores e casos de borda está em [COINS_UNIT_AUDIT.md](COINS_UNIT_AUDIT.md).

Para tornar a fronteira C/Rust reproduzível na CI sem depender de código de jogo, foi criado o crate `arkeon-ffi-probe`. Ele compila uma fixture C sintética, testa uma chamada nativa C a partir de Rust, compara `sizeof`, alinhamento e `offsetof`, e mantém o código `unsafe` isolado em um módulo privado. Essa fixture comprova o mecanismo genérico de interoperabilidade, mas não o ABI completo do NitroSDK nem a integração de gameplay. A unidade real `coins.c` possui testes próprios no crate `arkeon-pokeplatinum`. O contrato da fixture está em [ABI_CONTRACT.md](ABI_CONTRACT.md).

### 3. Camada de compatibilidade DS

A camada de compatibilidade será dividida por serviços. Novos componentes são implementações originais do Arkeon. A exceção MIT preexistente permanece isolada e documentada; não é um caminho de reutilização para novos serviços:

| Serviço | Escopo inicial |
| --- | --- |
| Tipos e ABI | Inteiros de largura fixa, estruturas compartilhadas, convenções de chamada |
| Memória e heap | Reservas, arenas e alocadores compatíveis com o contrato necessário |
| OS e tempo | Threads, mutexes, relógio, alarmes, espera e scheduler |
| FS | Leitura de arquivos do cartucho e resolução de arquivos/overlays |
| IRQ e IPC | Eventos e sincronização entre serviços usados pelo caminho integrado |
| Gráficos | Estado necessário ao código do jogo, com apresentação por renderer host |
| Áudio | Serviços necessários à inicialização e reprodução de som |

Cada função externa deve ter contrato, parâmetros, retorno, estado e testes. Funções ainda não cobertas falham de forma explícita.

### 4. Dados locais da ROM

O leitor de cartucho e os serviços FS do Arkeon validarão a ROM selecionada pelo usuário e disponibilizarão seus dados em cache privado. NitroFS, FAT/FNT, NARC, os fluxos LZ10/LZ11, o cabeçalho comum dos recursos Nitro e o leitor de metadados NCGR serão tratados como formatos de dados; eles não são uma CPU nem um núcleo de emulador. A auditoria estrutural da ROM e os limites do inventário estão em [ROM_RESOURCE_AUDIT.md](ROM_RESOURCE_AUDIT.md).

Nenhum arquivo extraído do jogo será enviado ao repositório, CI ou releases.

### 5. Renderer, áudio e plataformas

O runtime hospedeiro alimentará a camada gráfica e de áudio, sem acoplar esses serviços à lógica do jogo. A mesma interface interna será usada no PC e no Android, enquanto cada plataforma fornece janela, entrada, ciclo de vida e armazenamento nativos.

## Referência complementar

OpenPlatinum continuará útil para descobrir formatos e comparar comportamentos específicos de Platinum. Porém, sua VM e sua reimplementação do engine não serão a espinha dorsal do Arkeon. A espinha dorsal será a integração nativa do código de jogo com shims hospedeiros, conforme o modelo do Eidos.

## Critérios para marcar a direção como comprovada

- [ ] termos de integração da fonte externa esclarecidos;
- [x] primeira unidade upstream (`src/coins.c`) compilada e testada em um crate host separado; a conexão ao runtime maior continua pendente.
- [x] teste C/Rust reproduzível e integração controlada de Coins ao coordenador headless do runtime;
- [ ] integração ao leitor/escritor real de SaveData e ao primeiro grupo de comandos de jogo;
- [ ] primeira chamada de serviço DS resolvida por implementação própria;
- [ ] loop de frame headless funcional;
- [ ] carregamento de dados locais validado;
- [ ] primeiro boot visual reproduzível em desktop;
- [ ] caminho equivalente validado no Android.

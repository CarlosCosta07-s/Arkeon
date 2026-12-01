# Arquitetura do Arkeon

## Direção principal: port nativo guiado por descompilação

Arkeon seguirá o modelo arquitetural do Eidos, adaptado a Pokémon Platinum e às regras deste repositório. A meta não é emular ARM9/ARM7 nem reescrever manualmente cada rotina do jogo em um interpretador. A meta é construir um executável nativo que use unidades de código de jogo recuperadas por descompilação, quando tecnicamente compatíveis e legalmente utilizáveis, e forneça os serviços do Nintendo DS por meio de uma camada hospedeira original.

A arquitetura fica dividida em três grandes partes:

1. **Código do jogo:** unidades da descompilação de Platinum, mantidas como fonte externa e nunca misturadas com as implementações de plataforma do Arkeon. A integração está condicionada à verificação de licença, proveniência e compatibilidade de compilação.
2. **Camada de compatibilidade original:** implementa, em Rust e por interfaces FFI bem definidas quando necessárias, os serviços do sistema operacional e do hardware que o código do jogo espera encontrar.
3. **Runtime e plataformas Arkeon:** janela, entrada, renderer, áudio, armazenamento local, loop de frames, diagnóstico e empacotamento para PC e Android.

Nenhum código do Eidos ou OpenPlatinum será transplantado. O Eidos é o modelo de arquitetura; o código do Arkeon é próprio. A descompilação do jogo é uma fonte externa separada e não deve ser descrita como código escrito pelo Arkeon.

## Situação da descompilação candidata

O arquivo `pokeplatinum-main.zip` fornecido durante o desenvolvimento é uma árvore de trabalho do projeto `pret/pokeplatinum`. Seu README descreve a iniciativa como uma descompilação em andamento.

A configuração de build dessa árvore é voltada a produzir uma ROM Nintendo DS: usa compiladores Metrowerks (`mwccarm`, `mwldarm`, `mwasmarm`), configurações de CPU ARM946E/ARM5TE e dependências NitroSDK, NitroSystem, NitroWiFi e NitroDWC. Portanto, o build atual não é uma configuração pronta para Windows/Linux/Android. O trabalho nativo exigirá uma compilação hospedeira separada e uma camada de substituição para serviços e dispositivos do DS.

O repositório consultado não informa uma licença geral no campo de licença do GitHub e o ZIP fornecido não contém um arquivo LICENSE na raiz. Por isso, o código da descompilação não será copiado, incorporado, redistribuído ou usado em CI pública até que a permissão e os termos de uso estejam esclarecidos. Essa verificação é um gate explícito do projeto, não algo a presumir.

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

A camada de compatibilidade não emula uma CPU. Ela fornece APIs e comportamento de serviços que o código de jogo chama, além de representar somente os dispositivos e registradores necessários ao conjunto de unidades integrado.

## Organização planejada

| Caminho | Responsabilidade |
| --- | --- |
| `app/` | Inicialização, seleção do cartucho e composição do aplicativo. |
| `crates/engine/` | Ciclo de vida, frame loop, scheduler e coordenação do runtime. |
| `crates/nds-format/` | Cabeçalho NDS, NitroFS/FAT/FNT, NARC e leitores binários. |
| `crates/ffi-probe/` | Fixture C sintética para verificar a chamada C/Rust e layout ABI; não é a ABI do DS nem contém lógica do jogo. |
| `crates/ds-abi/` | Tipos estáveis e interfaces de compatibilidade expostas ao código de jogo. |
| `crates/ds-services/` | Serviços hospedeiros de memória, arquivos, heap, relógio, interrupções e IPC. |
| `crates/renderer/` | Composição 2D/3D nativa, câmeras, texturas e apresentação. |
| `crates/audio/` | Decodificação, sequenciamento e mistura de áudio. |
| `crates/platform/` | Janela, entrada, diretórios, armazenamento e integração por SO. |
| `tools/` | Ferramentas genéricas e reproduzíveis, como o gerador do ícone. |
| `external/` | Checkout local e não versionado de fontes externos, somente quando permitido. |

Os crates que ainda não existem são destinos planejados, não recursos implementados.

## Regras de integração de código de jogo

- Cada unidade integrada deve ter origem, revisão, dependências e símbolos externos documentados.
- A compilação para o host não deve alterar silenciosamente a semântica da unidade original.
- Substituições de serviços do DS ficam na camada de compatibilidade, não espalhadas pelo código de jogo.
- Uma unidade ainda sem implementação de dependências deve falhar explicitamente; não deve receber um stub que simule sucesso.
- Uma unidade compilada e testada em host não significa que o jogo inteiro já funcione.
- O checkout externo não será incluído no Git do Arkeon e arquivos da ROM não serão colocados no repositório.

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

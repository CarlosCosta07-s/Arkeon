# Política de reutilização direta do Eidos

Status: aprovada para o desenvolvimento do Arkeon. Esta política permite incorporar código reutilizável do projeto Eidos; não autoriza incorporar o código ou os dados de Pokémon Black/White.

## 1. Fonte e licença

O repositório `Project-Holon/eidos` declara a licença MIT em `LICENSE`, com copyright de Oukil Ilias (2026). A MIT permite usar, copiar, modificar, mesclar, publicar, distribuir, sublicenciar e vender o software coberto, desde que o aviso de copyright e o texto da licença acompanhem todas as cópias ou partes substanciais.

Fonte oficial: https://github.com/Project-Holon/eidos  
Licença consultada: https://github.com/Project-Holon/eidos/blob/main/LICENSE

Ao incorporar arquivos:
- preservar cabeçalhos e avisos originais;
- incluir uma cópia do texto MIT em `LICENSES/EIDOS-MIT.txt`;
- registrar caminho de origem, revisão/SHA, arquivos incorporados e alterações em um aviso de terceiros;
- registrar a licença própria de cada dependência;
- não remover atribuição de autores nem sugerir que o código importado foi escrito originalmente pelo Arkeon.

A licença MIT da raiz do Eidos não deve ser presumida para arquivos de terceiros, submódulos, dependências, o repositório separado `Project-Holon/aletheia`, assets ou conteúdo de jogos. Verifique os avisos de cada arquivo e a licença da dependência antes da incorporação.

## 2. Limites obrigatórios

É permitido reutilizar código genérico presente no próprio repositório Eidos quando sua licença e dependências forem compatíveis. Não é permitido usar esta política como justificativa para copiar:
- código descompilado ou lógica de gameplay de Pokémon Black/White;
- fontes de jogo provenientes do repositório separado `aletheia`;
- ROMs, dados extraídos, mapas, textos, sprites, modelos, músicas, efeitos sonoros ou outros assets de Black/White;
- arquivos com licença desconhecida ou incompatível;
- componentes externos apenas porque são dependências do Eidos.

O código específico de Pokémon Platinum continua vindo somente da fonte autorizada `pret/pokeplatinum`, conforme `docs/UPSTREAM_ATTRIBUTION.md`. A autorização relativa a Platinum não autoriza misturar código de Black/White.

## 3. Como classificar cada componente

Antes de importar um módulo, classifique-o:

| Classe | Decisão |
|---|---|
| Genérico e independente do jogo | Importar diretamente se a licença, dependências e testes forem adequados |
| Genérico, mas acoplado a interfaces Eidos/DS | Adaptar as fronteiras e manter registro das alterações |
| Parcialmente dependente de Black/White | Reutilizar apenas os arquivos ou funções isoláveis e auditados |
| Específico de Black/White ou dependente de `aletheia` | Não transplantar |
| Licença/procedência incerta | Bloquear até esclarecer |

Candidatos a auditoria incluem camada SDL/plataforma, janela, input, cadência de frames, composição de telas, backends gráficos, mixer/saída de áudio, sistema de arquivos host, mod loader, configurações e ferramentas. Essa lista não declara que esses módulos são portáveis; cada um precisa ser analisado quanto a símbolos de gameplay, estruturas, dependências, globals e pressupostos da quinta geração.

## 4. Política de linguagens

Arkeon é multilíngue. A linguagem deve seguir a natureza do componente e reduzir o custo total de integração.

- **C99:** opção natural para componentes Eidos existentes, contratos NitroSDK e ligação com unidades C de Platinum. O CMake atual do Eidos configura o projeto como C99.
- **Rust:** manter e ampliar onde os crates existentes, segurança de memória, parsing, serviços e lógica de alto nível oferecem vantagem real. Não reescrever código C reutilizado apenas para manter uniformidade.
- **C++:** permitido para bibliotecas ou backends que dependam concretamente dele; não é requisito para importar o código Eidos.
- **Kotlin/Java:** camada de aplicativo Android, ciclo de vida, permissões e integração com APIs nativas quando necessário.
- **Python:** ferramentas de geração, validação, conversão, build e diagnóstico.
- **GLSL/HLSL/MSL ou equivalente:** shaders conforme o backend gráfico utilizado.

Não introduzir todas as linguagens por padrão. Cada dependência e linguagem deve ter um motivo concreto e um responsável arquitetural claro.

## 5. Fronteiras e integração

- Usar C ABI estável nas fronteiras C/Rust/C++ sempre que possível; não depender de ABI C++ entre toolchains diferentes.
- Preferir handles opacos, structs com layout explícito, tamanhos fixos e códigos de erro definidos.
- Documentar propriedade e duração de buffers, alinhamento, threading, sincronização, callbacks e comportamento de shutdown.
- Evitar compartilhar ownership implícito ou estado global entre linguagens.
- Manter módulos importados isolados em uma área de terceiros ou crate claramente identificado, sem misturar silenciosamente código MIT a implementações próprias.
- Separar modificações locais em patches ou documentação de proveniência para facilitar atualização upstream.

## 6. Build e dependências

O Eidos usa C99, CMake e ferramentas Python; sua configuração também espera um checkout separado de `aletheia`, dados de Black/White e opções próprias daquele projeto. Não incorporar o CMakeLists completo do Eidos sem remover e auditar essas dependências.

Para cada módulo reutilizado:
1. identificar fontes e headers mínimos;
2. identificar bibliotecas, versões, licenças e recursos realmente usados;
3. construir um alvo isolado para o Arkeon;
4. manter o build Rust existente quando necessário;
5. testar a ligação e o shutdown em cada plataforma aplicável;
6. não transportar caminhos, scripts de extração, verificações de ROM ou dependências de Black/White.

A decisão sobre CMake como sub-build ou integração com `build.rs` deve ser tomada por módulo, após um protótipo reproduzível. Evitar manter duas listas divergentes de fontes.

## 7. Ordem de trabalho para reutilização

1. Registrar o HEAD do Eidos e a data da auditoria.
2. Identificar um módulo-alvo e ler sua documentação, fontes, headers e testes.
3. Mapear dependências diretas/indiretas e procurar chamadas a APIs ou estruturas específicas de Black/White.
4. verificar licença e avisos de cada arquivo/dependência.
5. importar o menor conjunto útil, preservando proveniência.
6. adaptar apenas as interfaces necessárias para Platinum e para os alvos do Arkeon.
7. criar testes sintéticos e testes de integração do contrato.
8. atualizar `docs/REFERENCES.md`, inventário de terceiros, arquitetura e estado do roadmap.
9. só marcar como concluído depois de compilar e testar no alvo correspondente.

## 8. Base técnica consultada

Na revisão consultada para esta política, o Eidos usa C99 no `CMakeLists.txt`, com CMake, Python 3 e SDL3 no fluxo de build. O README do projeto declara que seu código de port é MIT, não contém assets ou código descompilado do jogo, e consome fontes de jogo de `aletheia` separadamente. Essa separação deve ser preservada no Arkeon.

Nenhum módulo novo é considerado integrado apenas por ter sido copiado. É necessário compilar, ligar ao Arkeon e passar testes reais.

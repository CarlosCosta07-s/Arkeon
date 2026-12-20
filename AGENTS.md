# Instruções obrigatórias para agentes do Arkeon

Antes de qualquer alteração, leia:
1. `docs/EIDOS_REUSE_POLICY.md` — regras para reutilização direta de módulos licenciados do Eidos;
2. `docs/EIDOS_REFERENCE_POLICY.md` — referência funcional e adaptação de recursos;
3. `docs/EIDOS_PARITY_PLAN.md` — escopo completo de paridade e estado verificado;
4. `docs/REFERENCES.md` e, quando tocar em SDK/compatibilidade, `docs/SDK_REUSE.md`;
5. `CONTRIBUTING.md` e `docs/DATA_POLICY.md`.

## Regra central

Eidos é a referência principal e contínua de comportamento, experiência, funções, modos, opções e qualidade. Além de servir como referência, módulos do próprio repositório Eidos podem ser reutilizados diretamente quando passarem pela auditoria de licença, procedência, dependências e compatibilidade descrita em `docs/EIDOS_REUSE_POLICY.md`.

A meta é alcançar paridade funcional para os recursos que façam sentido em Pokémon Platinum. Não aceite simplificações ou placeholders como substitutos. Não apresente recurso como concluído sem implementação, integração e teste reproduzível.

## Reutilização do Eidos e limites de conteúdo

- A licença MIT declarada em `Project-Holon/eidos/LICENSE` permite reutilizar código coberto por ela, preservando o aviso de copyright e o texto da licença.
- Não presuma que a licença do Eidos cubra automaticamente dependências, submódulos, arquivos de terceiros ou o repositório separado `aletheia`. Audite cada componente e suas dependências.
- Priorize módulos genéricos de plataforma, apresentação, entrada, áudio, renderer, armazenamento, ferramentas e infraestrutura que possam ser separados da lógica específica de Black/White.
- Adapte ou exclua partes acopladas a estruturas, símbolos, rotinas, dados, assets ou protocolos exclusivos de Pokémon Black/White.
- Não copie código de gameplay descompilado de `aletheia`, nem assets, textos, mapas, tabelas ou dados extraídos de Black/White.
- Preserve os avisos originais, registre a revisão upstream, os arquivos importados, as modificações e as licenças em `docs/EIDOS_REUSE_POLICY.md`, `LICENSES/` e avisos de terceiros.
- O inventário histórico de primitivas está em `docs/SDK_REUSE.md`; ele não limita a nova política de reutilização, que é definida por `docs/EIDOS_REUSE_POLICY.md`.

## Linguagens e arquitetura

O Arkeon é um projeto multilíngue. Não imponha Rust como requisito universal nem reescreva módulos funcionais apenas para uniformizar a linguagem. Escolha a linguagem por compatibilidade, qualidade, custo de integração e manutenção:
- Rust para módulos existentes ou novos em que segurança de memória e integração com o workspace tragam vantagem;
- C99 para compatibilidade com o código C de Platinum e módulos portáveis reutilizados do Eidos;
- C++ somente quando uma biblioteca, backend ou componente justificar concretamente;
- Kotlin/Java para a camada de aplicativo Android quando necessário;
- Python para ferramentas de build, geração e diagnóstico;
- GLSL ou outra linguagem de shader para backends gráficos.

Use interfaces estáveis entre linguagens, preferencialmente C ABI para fronteiras C/Rust/C++, com regras explícitas de ownership, duração de buffers, erros e sincronização. Evite dependências circulares e proliferação de linguagens sem benefício técnico.

## Regras do repositório

- Trabalhe apenas em `main`. Nunca crie branches.
- Verifique o estado atual antes de editar; preserve trabalho de outros colaboradores e não o substitua sem autorização.
- Não inclua ROMs, firmware, saves reais, dados extraídos, arquivos NARC do jogo, assets protegidos, patches binários ou payloads em Git/CI/issues/releases.
- Não introduza emulador ou interpretador de CPU ARM.
- Não crie botões ou opções sem comportamento real e sem mensagem/fallback honesto.
- Execute os testes e verificações relevantes para cada linguagem e plataforma; informe claramente o que foi e o que não foi verificado.
- O escopo atual permanece Windows x64, Linux x64 e Android arm64; novas plataformas exigem decisão técnica explícita do usuário.

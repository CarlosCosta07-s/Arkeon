# Diretriz permanente de referência funcional: Eidos

> O Eidos é tanto a referência funcional contínua quanto uma fonte permitida de componentes reutilizáveis, desde que cada incorporação siga `docs/EIDOS_REUSE_POLICY.md`.

## Princípio central

O Eidos é a referência principal de comportamento, experiência de uso, amplitude de recursos e nível de acabamento do Arkeon. O objetivo é oferecer em Pokémon Platinum capacidades funcionalmente equivalentes às do Eidos para Pokémon Black/White sempre que o conceito também fizer sentido para Platinum.

Além de observar comportamento e arquitetura, o Arkeon pode importar e adaptar diretamente código do repositório `Project-Holon/eidos` coberto pela licença MIT declarada em sua raiz. Essa autorização não se estende automaticamente a `aletheia`, a dependências externas, a dados de jogo ou a componentes que tenham licença própria.

## O que significa equivalência

- O mesmo resultado funcional para o usuário quando o recurso também existe em Pokémon Platinum.
- Fluxos de interação completos: carregamento, confirmações, cancelamento, recuperação, atalhos, teclado, controle, toque e mensagens de erro.
- Opções que realmente controlam o subsistema correspondente, com valores persistidos e aplicados no momento correto.
- Fallback explícito e seguro quando um recurso não estiver implementado, não for suportado pelo dispositivo ou não tiver equivalente em Platinum.
- Testes reproduzíveis que comprovem o comportamento, não apenas a existência de telas, enums, botões ou arquivos.

A equivalência não exige reproduzir a aparência de Black, nem transferir detalhes exclusivos da quinta geração.

## Regra obrigatória para cada incremento

Antes de modificar um subsistema, registrar na documentação, PR ou commit quando houver impacto arquitetural ou funcional:

1. **Referência Eidos:** recurso, fluxo, documento, revisão e data consultados.
2. **Comportamento esperado:** capacidades, estados, erros e cancelamentos observáveis.
3. **Adaptação Platinum:** equivalência real no jogo, diferenças de quarta geração e dependências específicas.
4. **Origem da implementação:** código reutilizado do Eidos, código adaptado, código próprio do Arkeon ou código autorizado de pret/pokeplatinum.
5. **Licenças e proveniência:** arquivos, revisão upstream, avisos, dependências e modificações, conforme `docs/EIDOS_REUSE_POLICY.md`.
6. **Verificação:** testes e evidências que autorizam marcar o item como concluído.

Se não houver equivalente legítimo em Platinum, registrar a diferença e não inventar uma função de Unova com outro nome.

## Fronteira de reutilização

A reutilização direta de código Eidos está autorizada para componentes cobertos pela MIT, após auditoria individual. As classes de decisão são:

- **Importação direta:** módulo genérico, coberto pela MIT, com dependências compatíveis e separação suficiente da lógica de Black/White.
- **Adaptação:** componente MIT que contém contratos, nomes, limites ou pressupostos de Eidos/DS que precisam ser ajustados para Platinum.
- **Reimplementação seletiva:** módulo em que só partes isoladas são genéricas e o restante está acoplado a Black/White.
- **Não reutilizar:** código de gameplay de Black/White, código descompilado proveniente de `aletheia`, dados, assets ou componente sem licença/procedência verificável.

Não transplante o repositório inteiro nem integre o CMake do Eidos sem análise: o build upstream espera o checkout separado de `aletheia`, dados de Black/White e opções específicas daquele port. Reutilize componentes, não as dependências do jogo-alvo.

Os avisos de copyright e o texto MIT devem acompanhar qualquer código incorporado. Dependências e arquivos com licenças próprias mantêm seus próprios termos. Registre a revisão upstream, os arquivos copiados, alterações e testes; mantenha o código importado isolado sempre que possível.

A política detalhada, a matriz de linguagens e o procedimento de integração estão em `docs/EIDOS_REUSE_POLICY.md`. O inventário anterior de primitivas MIT permanece em `docs/SDK_REUSE.md`, como histórico e catálogo do que já foi incorporado.

## Adaptação de geração: Pokémon Black/White para Pokémon Platinum

O Eidos é um port de Pokémon Black/White (quinta geração); o Arkeon é para Pokémon Platinum (quarta geração). Recursos não podem ser transferidos mecanicamente entre os jogos.

Exemplos de adaptação:
- seletor Black/White → biblioteca de cartuchos, perfis e revisões suportadas de Platinum;
- Pokédex e dados de Unova → Pokédex, espécies, formas e textos efetivamente existentes em Platinum;
- C-Gear, Tag Log, Entralink, Join Avenue e Musical → não existem como tais em Platinum; avaliar Pokétch, Underground, Union Room, Contests, Battle Frontier e outros sistemas Gen IV apenas quando houver equivalência real;
- batalhas em mapas reais → usar mapas, modelos, dados e câmeras de Platinum;
- Mystery Gift e serviços online → mapear apenas protocolos e fluxos compatíveis com Platinum;
- mods de espécies, tipos, golpes, itens e efeitos → respeitar tabelas, lógica e formato de save da quarta geração.

## Áreas que exigem comparação contínua

- inicialização, título, carregamento, seleção de cartucho/perfil e execução standalone/launcher;
- modo dual-screen, layout de uma tela, escalonamento e transições;
- interface, temas, configurações e opções;
- teclado virtual, navegação, captura/remapeamento de controles e acessibilidade;
- cadência DS, VSync, avanço rápido, apresentação e recuperação;
- renderer 2D/3D, backends GPU, áudio e sincronização;
- perfis, saves, slots, backups e migração;
- mods, API, compatibilidade, permissões e ferramentas;
- conectividade e recursos online compatíveis;
- diagnóstico, logs, capturas, builds, instalação e atualização.

## Referências dinâmicas e honestidade

- Consultar a branch principal atual do Eidos antes de decisões relevantes; registrar SHA e data da consulta.
- Distinguir release publicada, changelog em desenvolvimento, recurso experimental e recurso descontinuado.
- Não congelar o planejamento numa versão antiga: revisitar os documentos quando o Eidos evoluir.
- Não declarar suporte, compatibilidade, desempenho ou funcionamento sem teste na plataforma correspondente.
- O escopo atual permanece Windows x64, Linux x64 e Android arm64.

## Linguagens

Arkeon não exige uma única linguagem. Manter módulos Rust já funcionais quando fizer sentido, mas reutilizar código Eidos em C99 quando essa for a melhor rota. C++ é permitido quando uma dependência ou componente concreto justificar; Kotlin/Java podem compor o aplicativo Android; Python pode cuidar de ferramentas; shaders usam a linguagem exigida pelo backend. A decisão deve minimizar complexidade total e respeitar as fronteiras documentadas em `docs/EIDOS_REUSE_POLICY.md`.

## Regras de repositório

- Trabalhar somente na branch `main`; não criar branches.
- Preservar alterações e autoria de outros colaboradores.
- Não inserir ROMs, firmware, saves, dados extraídos, assets protegidos, patches binários ou payloads de jogo no Git, CI, issues, artefatos ou releases.
- Uma funcionalidade só muda para concluída depois de implementação, integração e verificação reproduzível.

Esta diretriz deve ser consultada em qualquer retomada do desenvolvimento.

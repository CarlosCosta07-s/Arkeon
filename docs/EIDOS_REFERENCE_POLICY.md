# Diretriz permanente de referência funcional: Eidos

> Este documento é uma regra permanente de desenvolvimento: usar o Eidos como referência de comportamento, mantendo as implementações novas do Arkeon próprias.

## Princípio central

O Eidos é a referência principal e contínua de comportamento, experiência de uso, amplitude de recursos e nível de acabamento do Arkeon. O objetivo é que Pokémon Platinum no Arkeon ofereça capacidades funcionalmente equivalentes às que o Eidos oferece para Pokémon Black, sempre que o conceito também fizer sentido para Platinum.

A referência deve ser consultada repetidamente durante o desenvolvimento. Não basta olhar o Eidos uma vez no planejamento inicial. Antes de iniciar ou alterar um subsistema relevante, o responsável deve conferir como o Eidos atualmente apresenta e executa aquela capacidade, incluindo documentação, comportamento observável, changelog e testes públicos disponíveis.

## O que significa equivalência

- O mesmo resultado funcional para o usuário quando o recurso também existe em Pokémon Platinum.
- Fluxos de interação igualmente completos: estados de carregamento, confirmações, cancelamento, recuperação, atalhos, navegação por teclado/controle/toque e mensagens de erro.
- Opções que realmente controlam o subsistema correspondente, com valores persistidos e aplicados no momento correto.
- Fallback explícito e seguro quando um recurso não estiver implementado, não for suportado pelo dispositivo ou não tiver equivalente em Platinum.
- Testes reproduzíveis que comprovem o comportamento, não apenas a existência de telas, enums, botões ou arquivos.

A equivalência não exige reproduzir a aparência de Black, as estruturas internas do Eidos, ou qualquer detalhe exclusivo da quinta geração.

## Regra obrigatória para cada incremento

Antes de modificar um subsistema, registrar mentalmente e, quando houver impacto arquitetural ou funcional, na documentação/PR/commit:

1. **Referência Eidos:** qual recurso, fluxo, documento ou comportamento atual foi consultado.
2. **Comportamento esperado:** o que o jogador consegue fazer, quais estados existem e como erros/cancelamentos são tratados.
3. **Adaptação Platinum:** qual sistema equivalente de Platinum será usado; o que muda ou não existe na quarta geração.
4. **Implementação Arkeon:** solução própria, preferencialmente Rust, preservando a separação entre jogo, runtime, host e interface.
5. **Verificação:** testes e evidências reais que autorizam marcar o item como concluído.

Se não houver equivalente legítimo em Platinum, registrar a diferença e não inventar uma função de Unova com outro nome.

## Fronteira de reutilização

O Eidos pode ser consultado como referência de comportamento, capacidade e princípios técnicos de alto nível. As implementações novas do Arkeon devem ser próprias. Não copiar nem transplantar:

- código de gameplay, engine, renderer, áudio, UI, patches, stubs, módulos ou estruturas internas;
- assets, ícones, fontes, imagens, temas, layouts visuais ou textos do projeto;
- ferramentas internas, scripts, pipelines, arquivos ou configurações;
- receitas de câmera, cenas, mapas, dados extraídos, tabelas do jogo ou conteúdo de Pokémon Black/White;
- dependências ou arquitetura interna apenas para reproduzir a organização específica do Eidos.

**Exceção histórica já existente:** o repositório contém um conjunto limitado de primitivas genéricas MI e rotinas matemáticas de baixo nível licenciadas sob MIT, isoladas em `crates/ds-sdk-compat` e listadas arquivo por arquivo em `docs/SDK_REUSE.md`. Essa exceção é anterior a esta diretriz, tem proveniência e avisos preservados, e não autoriza novas incorporações. Não a amplie. Se o usuário decidir futuramente remover todo código reutilizado do Eidos, primeiro audite os contratos e substitua cada primitiva por uma implementação original em uma etapa separada e testada; não apague o suporte atual às cegas.

A semelhança do modelo geral de port nativo (compilar lógica de jogo descompilada para host e criar serviços hospedeiros próprios) é uma direção conceitual permitida, porque é o próprio objetivo do Arkeon. Não reproduza a organização interna do Eidos. A integração do código autorizado de pret/pokeplatinum segue exclusivamente sua atribuição/licença documentada em `docs/UPSTREAM_ATTRIBUTION.md`; isso não autoriza incorporar código de Black/White.

## Adaptação de geração: Pokémon Black para Pokémon Platinum

O Eidos é um port de Pokémon Black/White (quinta geração); o Arkeon é para Pokémon Platinum (quarta geração). Recursos não podem ser transferidos mecanicamente entre os jogos.

Exemplos de adaptação:
- seletor de Black/White → biblioteca de cartuchos/perfis/revisões de Platinum;
- Pokédex e dados de Unova → Pokédex, espécies, formas e textos realmente presentes em Platinum;
- C-Gear, Tag Log, Entralink, Join Avenue e Musical → não existem como tais em Platinum; avaliar Pokétch, Underground, Union Room, Contests, Battle Frontier e outros sistemas da quarta geração apenas quando houver equivalência funcional real;
- batalhas em mapas reais → usar mapas, modelos, dados e câmeras próprios de Platinum;
- Mystery Gift e serviços online → mapear apenas protocolos, eventos e fluxos compatíveis com Platinum, sem depender de serviços Nintendo encerrados;
- expansão de espécies, tipos, golpes, itens e efeitos por mods → respeitar limites, tabelas, lógica e formato de save da quarta geração; não prometer recursos de gerações posteriores sem implementação própria e compatível.

## Áreas que exigem comparação contínua

A revisão Eidos deve cobrir, ao longo do desenvolvimento:

- inicialização, título, carregamento, seleção de jogo/perfil e execução standalone/launcher;
- modo dual-screen, layout de uma tela, escalonamento, transições e cenas;
- interface, temas, configurações e opções do próprio jogo;
- teclado virtual, navegação, captura/remapeamento de controles e acessibilidade;
- cadência DS, VSync, avanço rápido, apresentação e recuperação de falhas;
- renderer 2D/3D, backends GPU, áudio e sincronização;
- perfis, saves, slots, backups, migração e manutenção;
- mods, API, compatibilidade, permissões, testes isolados e ferramentas;
- conectividade, salas, trocas/batalhas e serviços opcionais;
- diagnóstico, logs, capturas, builds, instalação e atualização.

A lista é uma obrigação de cobertura, não uma afirmação de que esses recursos já existem no Arkeon.

## Referências dinâmicas e honestidade

- Consultar sempre a branch principal atual do Eidos antes de decisões relevantes; registrar SHA e data da consulta.
- Distinguir claramente recursos presentes na última release publicada de recursos que aparecem apenas no changelog em desenvolvimento.
- Não congelar o planejamento numa versão antiga: revisitar os documentos quando o Eidos evoluir.
- Não declarar suporte, compatibilidade, performance ou funcionamento sem teste na plataforma correspondente.
- O plano atual de plataformas do Arkeon permanece Windows x64, Linux x64 e Android arm64; novas plataformas exigem decisão técnica explícita.

## Regras de repositório e colaboração

- Trabalhar somente na branch `main`; não criar branches.
- Preservar alterações e autoria de outros colaboradores; não reescrever trabalho alheio sem autorização expressa.
- Não inserir ROMs, firmware, saves, dados extraídos, assets protegidos, patches binários ou payloads de jogo no Git, CI, issues, artefatos ou releases.
- Preferir incrementos pequenos, testáveis e documentados.
- Uma funcionalidade só muda para concluída depois de implementação e verificação reproduzível.

## Regra de retorno ao caminho

Se uma implementação estiver se afastando da capacidade ou do comportamento esperado do Eidos, a prioridade é revisar a referência e corrigir o plano antes de continuar expandindo uma solução incompleta. Esta diretriz deve ser consultada em qualquer retomada do desenvolvimento, inclusive por novos agentes e sessões.

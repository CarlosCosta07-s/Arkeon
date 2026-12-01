# Plano de desenvolvimento

O plano prioriza fatias pequenas que possam ser verificadas sem precisar implementar o jogo inteiro antes do primeiro teste.

## Fase 0 — Fundação

- [x] Definir identidade e árvore de diretórios.
- [x] Criar workspace Rust.
- [x] Implementar leitura inicial do cabeçalho NDS e validação CRC16.
- [x] Identificar códigos `CPUE` e `CPUF`.
- [x] Criar ciclo de vida testável do motor.
- [x] Gerar emblema vetorial por código.
- [x] Definir política para ROM e dados extraídos.

## Fase 1 — Cartucho e formatos

- [ ] Leitura de NitroFS por FAT/FNT, com validação de intervalos e limites.
- [ ] Leitura de arquivos NARC e membros sem extração indiscriminada.
- [ ] Cache local versionado e verificável, fora do diretório do projeto.
- [ ] Identificação de revisões por hashes conhecidos e metadados consistentes.
- [ ] Testes negativos: arquivo truncado, offsets inválidos, sobreposição e tamanhos excessivos.

## Fase 2 — Dados visuais e primeira cena

- [ ] Decodificação independente de paletas, tiles e mapas 2D.
- [ ] Decodificação de modelos e texturas 3D necessários à cena inicial.
- [ ] Câmera, transformações e composição de telas.
- [ ] Primeira cena reproduzida a partir de dados fornecidos pelo usuário.
- [ ] Capturas de teste com fixtures sintéticas.

## Fase 3 — Campo e eventos

- [ ] Colisão, alturas e comportamento dos tiles.
- [ ] Movimento do jogador e transições de mapa.
- [ ] Objetos, NPCs, diálogos, gatilhos e warps.
- [ ] VM de scripts própria, documentada e testada por opcode.
- [ ] Ciclo de tempo e clima.

## Fase 4 — Sistemas de jogo

- [ ] Dados de Pokémon, itens, golpes e treinadores.
- [ ] Menus, equipe, mochila, Pokédex e armazenamento.
- [ ] Encontros e sistema de batalha.
- [ ] Salvamento compatível e recuperação de arquivos corrompidos.

## Fase 5 — Áudio, interface e acabamento

- [ ] Sequenciador e mixer para os formatos de áudio necessários.
- [ ] Interface do aplicativo e configurações.
- [ ] Layout de telas e controles remapeáveis.
- [ ] Controles táteis, orientação e ciclo de pausa/resume no Android.
- [ ] Diagnóstico de falhas e logs úteis para o usuário.

## Fase 6 — Distribuição multiplataforma

- [ ] Build e smoke test Windows x64.
- [ ] Build e smoke test Linux x64.
- [ ] Build e smoke test Android arm64 em dispositivo real.
- [ ] Instaladores/pacotes sem ROM e sem dados do jogo.
- [ ] Documentação de instalação, compatibilidade e limitações.

## Critério de conclusão

Um item só passa para concluído quando existe implementação, teste reproduzível e documentação atualizada. Capturas, compilações isoladas ou uma tela de demonstração não comprovam o funcionamento completo de um subsistema.

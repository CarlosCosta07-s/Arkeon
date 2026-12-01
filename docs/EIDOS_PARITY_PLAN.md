# Plano de paridade funcional do Arkeon com o Eidos

> Documento de planejamento. Os itens descritos como alvo ou planejados não são funcionalidades já disponíveis no Arkeon.

## 1. Objetivo

O Arkeon deve oferecer, para Pokémon Platinum, um conjunto de recursos e um nível de acabamento funcional comparáveis aos do Eidos: modos de tela, apresentação widescreen, controles completos, configurações dentro e fora do jogo, renderização acelerada, áudio nativo, gerenciamento de cartuchos e saves, modificação, ferramentas de diagnóstico e recursos online compatíveis com Platinum.

A paridade é de **capacidade**, não de aparência ou implementação. A interface, os componentes, a arquitetura, o código e as ferramentas do Arkeon serão próprios. As telas e os comportamentos de jogo serão os de Pokémon Platinum.

## 2. Referência e escopo

A referência funcional foi conferida no repositório Project-Holon/eidos, na documentação de arquitetura, temas, launcher, áudio, mods e multiplayer, e nas notas de versão. A versão publicada mais recente consultada é a **v0.2.7**, de 26/11/2026. O changelog da branch principal já contém uma seção 0.2.8 com recursos adicionais, mas ela não foi tratada como release publicada.

Referências:
- Eidos: https://github.com/Project-Holon/eidos
- Documentação de modos de tela: https://github.com/Project-Holon/eidos/blob/main/docs/unified-view.md
- Temas de interface: https://github.com/Project-Holon/eidos/blob/main/docs/ui-themes.md
- Configurações: https://github.com/Project-Holon/eidos/blob/main/docs/settings-design.md
- Áudio: https://github.com/Project-Holon/eidos/blob/main/docs/audio.md
- Mods: https://github.com/Project-Holon/eidos/blob/main/docs/modding.md
- Multiplayer: https://github.com/Project-Holon/eidos/blob/main/docs/multiplayer.md
- Launcher: https://github.com/Project-Holon/eidos/blob/main/docs/launcher.md
- Releases: https://github.com/Project-Holon/eidos/releases

### Plataformas dentro do escopo atual

- Windows x64.
- Linux x64.
- Android arm64.

macOS, iOS, Nintendo Switch e PlayStation Vita não são adicionados silenciosamente ao escopo. Uma expansão para essas plataformas exige avaliação técnica e decisão própria.

## 3. Estado verificado do Arkeon

O repositório já contém uma base de formatos e runtime, mas ainda não inicia Pokémon Platinum como jogo nativo jogável.

| Subsistema | Situação confirmada |
| --- | --- |
| Workspace Rust e integração C/Rust | Existe; a prova ABI e a unidade upstream Coins têm escopo limitado |
| Cartucho NDS e NitroFS | Leitura e validações iniciais implementadas |
| NARC, LZ10/LZ11, NCGR e NCLR | Leitores e testes iniciais implementados |
| Dados de save | Layout parcial e validação de alguns componentes; reconstrução completa, seleção de cópias e gravação transacional pendentes |
| Relógio e ciclo de vida | Fundação implementada; scheduler e boot ainda incompletos |
| Layout de tela | Cálculos para layouts dual e uma tela e mapeamento de toque implementados |
| Renderer 2D | Paletas, BG texto, OBJ e compositor por prioridade parciais |
| Renderer 3D | Não implementado como pipeline jogável |
| Áudio | Não implementado |
| Interface de aplicativo | Ainda não é um launcher gráfico completo |
| Controles e remapeamento | Ainda não integrados a uma sessão jogável |
| Extração/cache de dados | Pipeline privado completo ainda pendente |
| Mods | Não implementados |
| Multiplayer | Não implementado |
| Build jogável e APK | Ainda não existem |

Os testes de formatos, ABI e renderer não devem ser apresentados como prova de que o jogo já inicia ou pode ser concluído. O primeiro marco de integração continua sendo um boot visual reproduzível, com diagnósticos quando uma etapa falhar.

## 4. Catálogo de funcionalidades desejadas

### 4.1 Modos de tela e apresentação

- **Modo Dual Screen clássico:** preservar as duas telas do Nintendo DS e permitir composição vertical empilhada e horizontal lado a lado, com escala inteira quando possível.
- **Modo Remaster de uma tela:** apresentação widescreen unificada, com receitas próprias por cena, sem simplesmente esticar a imagem 4:3.
- **Fallback seguro por cena:** se uma cena ainda não tiver composição Remaster pronta, exibir o modo Dual Screen em vez de uma tela vazia ou de conteúdo inventado.
- **Batalhas Remaster:** usar o mapa 3D real de Platinum como cenário da batalha, com posicionamento e câmeras ajustados por local.
- **Layout adaptável:** redimensionamento de janela, tela cheia, proporções variadas, áreas seguras e escalas de interface consistentes.
- **Alternância durante a execução:** mudar o layout sem reiniciar a sessão, preservando o estado do jogo e o mapeamento de toque.

O modo Remaster já tem uma especificação própria em `docs/ONE_SCREEN_MODE.md`. Ele deve continuar como referência de projeto para Platinum, não como cópia de receitas ou cenas de Black/White.

### 4.2 Estilos visuais e interface

O Eidos oferece três estilos selecionáveis. O Arkeon deverá oferecer **três temas próprios**, com identidade visual original e o mesmo conjunto de funções:

1. **Clássico:** aproximação visual da apresentação do Nintendo DS, com as duas telas e elementos de interface familiares.
2. **Moderno:** interface limpa, painéis adaptáveis, hierarquia visual clara e controles adequados a monitores e dispositivos móveis.
3. **Remaster:** interface integrada ao canvas widescreen, com painéis redesenhados para uma tela única.

Os nomes finais e a arte serão definidos no próprio projeto. Não serão copiados os nomes, desenhos, cores, fontes, ícones ou implementações dos temas do Eidos.

O kit de interface deve cobrir:
- Tela inicial, continuar, novo jogo, seleção de perfil e opções.
- Menu de campo, diálogos, listas e caixas de confirmação.
- Equipe, resumo de Pokémon, mochila, Pokédex e armazenamento no PC.
- Mapa, Pokétch e aplicativos/telas auxiliares de Platinum.
- Lojas, trocas, evolução, captura, aprendizado de golpes e demais transições.
- Menus e HUD de batalha, seleção de golpes, itens, equipe e resultados.
- Cartão do treinador, salvamento e telas de progresso.
- Teclado virtual com letras maiúsculas/minúsculas, símbolos, cursor, navegação por controle/toque e entrada mascarada para campos sensíveis.
- Ícones e indicações de botões coerentes com teclado, cada controle e tela sensível ao toque.
- Escala consistente em 720p, 1080p, 1440p, 4K e telas móveis, sem esticar pixel art indevidamente.

A navegação precisa funcionar por teclado, mouse, controle e toque. A posição visual dos elementos e a área de clique/toque devem vir da mesma descrição de layout para evitar botões desenhados em um lugar e acionados em outro.

### 4.3 Gráficos e renderização

O objetivo é reconstruir o resultado do hardware DS no host, com aceleração por GPU e testes de referência:

- BG de texto, BG afim e bitmap.
- Sprites OBJ, sprites afins, janelas, tiles, paletas estendidas e mosaico.
- Mistura alfa, brilho, prioridade, transparência e demais modos usados pelo jogo.
- Pipeline 3D com geometria, transformação, projeção, câmeras, mapas, modelos e texturas.
- Névoa, iluminação, efeitos de contorno e antialiasing.
- Resolução interna configurável e escala da interface independente da resolução 3D.
- Backends gráficos adequados às plataformas-alvo, com seleção/fallback documentados.
- Sincronização de GPU, apresentação, captura de tela e recuperação de perda de dispositivo.
- Efeitos de clima e iluminação em campo e batalhas quando a lógica e os dados de Platinum forem confirmados.
- Testes visuais reproduzíveis, comparação de pixels e cenas sintéticas para cada recurso gráfico.

A ordem continua sendo: composição 2D correta, boot visual, 3D de campo, cenas completas e somente depois melhorias de imagem. Recursos não suportados devem produzir erro ou fallback explícito, nunca uma imagem aparentemente correta com dados incorretos.

### 4.4 Áudio

O subsistema de áudio deverá reproduzir os formatos e a temporização utilizados por Platinum:

- Leitura dos contêineres e tabelas de áudio necessários.
- Sequenciador de música e efeitos.
- Instrumentos, bancos, arquivos de ondas e vozes.
- PCM8, PCM16 e ADPCM, incluindo pontos de loop.
- Canais PSG e demais comportamentos efetivamente usados pelo jogo.
- Mistura, volume principal, balanço estéreo, envelopes, prioridades e temporização.
- Música, efeitos sonoros, cries e transições.
- Dispositivo de saída selecionável, latência configurável e pausa/resume.
- Testes headless de sequências e buffers, com referência independente e tolerâncias documentadas.

A implementação deve ser original do Arkeon e derivada dos contratos/formats que podem ser verificados. Não se deve importar o engine de áudio do Eidos.

### 4.5 Desempenho e atalhos

- VSync e cadência nativa do jogo, com frame pacing estável.
- Limite de FPS para apresentação sem alterar indevidamente a temporização de simulação.
- Avanço rápido configurável: 2×, 4× e sem limite, quando tecnicamente seguro.
- Modo de manter pressionado ou alternar, com teclas e botões remapeáveis.
- Texto instantâneo ou velocidade de texto selecionável, respeitando eventos que não podem ser acelerados.
- Tela cheia, janela e restauração da última geometria.
- Captura de tela por atalho.
- Indicadores opcionais de FPS, tempo de frame, uso de GPU, áudio e estado do runtime.
- Opções extras de renderização, como filtros e efeitos de imagem, somente quando não distorcerem a apresentação original.

### 4.6 Entrada e acessibilidade

- Teclado, mouse, controles XInput/SDL compatíveis e toque.
- Remapeamento de todos os comandos, inclusive atalhos do host.
- Perfis de controle por dispositivo e por perfil de jogo.
- Navegação completa por teclado/controle em todos os menus.
- Toque encaminhado para o ponto correto do painel virtual, inclusive em layouts escalados e Remaster.
- Ajuste de tamanho de interface e teclado virtual.
- Alternância de vibração, quando houver suporte confiável na plataforma.
- Indicação clara de dispositivo ativo, conflitos de teclas e comandos não mapeados.

### 4.7 Configurações do jogo e do aplicativo

Haverá duas camadas de configuração:

**Opções originais do jogo:** as opções de Pokémon Platinum que pertencem ao save continuarão sendo lidas e gravadas pelos caminhos corretos do jogo.

**Configurações do Arkeon:** preferências do aplicativo e do renderer, separadas do save, com aplicação imediata quando for seguro.

Seções planejadas:
- Jogo: velocidade do texto e outras opções originais disponíveis no jogo.
- Vídeo: resolução interna, VSync, tela cheia, filtro, antialiasing e backend.
- Layout: Dual Screen, Remaster, orientação, proporção e tema visual.
- Controles: mapa de teclado, controle, toque e atalhos.
- Áudio: volume, saída, latência e efeitos.
- Interface: escala, tamanho de texto, estilo e indicadores.
- Mods: lista, estado, compatibilidade e preferências.
- Rede: estado dos serviços online, sala e privacidade.
- Extras: efeitos gráficos opcionais e ajustes não essenciais.
- Diagnóstico: logs, captura, versão do runtime e informações da plataforma.

As configurações devem ter validação, valores padrão, migração de versão e recuperação de arquivo corrompido. Uma preferência do aplicativo não deve sobrescrever dados do save.

### 4.8 Cartuchos, perfis e versões

O seletor de versão Black/White do Eidos não se aplica literalmente a Platinum. A adaptação será um gerenciador de cartuchos e perfis:

- Selecionar uma ROM `.nds` local.
- Validar cabeçalho, código do jogo, tamanho, integridade e revisão suportada.
- Identificar região/idioma/revisão somente quando a assinatura tiver sido confirmada.
- Explicar erros de cartucho com mensagens específicas.
- Extrair dados necessários para cache privado, versionado e verificável.
- Permitir mais de um perfil/cartucho Platinum suportado sem sobrescrever dados de outro.
- Manter configurações, saves e mods separados por perfil.
- Reabrir o último perfil utilizado e permitir iniciar um perfil por linha de comando.

Não serão prometidas compatibilidades regionais antes de haver auditoria e testes próprios para cada revisão.

### 4.9 Saves e perfis de jogador

- Múltiplos slots de save por perfil, sem limite artificial pequeno.
- Criação, seleção, renomeação, importação e exportação de saves.
- Backup antes de operações destrutivas e recuperação após interrupção.
- Escrita transacional, validação de integridade e preservação de cópia anterior.
- Avisos claros quando o save não puder ser lido ou gravado.
- Separação entre saves do jogo e dados próprios de mods.
- Migração de saves somente quando a compatibilidade for comprovada.
- Nenhum save real ou dado de jogo será colocado no repositório, CI ou releases.

### 4.10 Sistema de mods

O objetivo é oferecer um ecossistema de mods com API estável e compatibilidade declarada:

- Substituição de dados e recursos por arquivos ou membros NARC.
- Modificações de texto e localização.
- Ajustes declarativos de regras, tabelas e parâmetros do jogo.
- Personalização de interface e temas próprios.
- Eventos tipados e pontos de extensão documentados.
- API para ler/alterar estado permitido do jogo, respeitando invariantes de save.
- Configurações próprias de cada mod e abas de configurações personalizadas.
- Notificações e mensagens de estado integradas à interface.
- Manifesto com nome, versão, autor, dependências, versão de API e revisões de Platinum compatíveis.
- Verificação de integridade dos pacotes e rejeição de versões incompatíveis.
- Gerenciador no aplicativo para ativar, desativar, instalar, atualizar e remover mods.
- Índice remoto opcional com download verificado e fonte visível.
- Logs por mod e modo de diagnóstico para falhas.
- Ferramentas para desenvolvedores e documentação dos formatos.

Mods de código só serão habilitados depois de existir uma fronteira de segurança e uma API estável. A prioridade será usar extensões declarativas ou sandbox; bibliotecas nativas arbitrárias não serão carregadas como padrão. Mods não poderão acessar ROMs, saves ou rede sem permissões explícitas do usuário.

As funções de modificação de espécies, formas, tipos, golpes, itens, TMs, efeitos de batalha e tabelas que aparecem no desenvolvimento do Eidos serão avaliadas conforme os limites reais de Pokémon Platinum. Não se deve prometer uma extensão que o código de Platinum não consiga suportar.

### 4.11 Multiplayer e serviços online

Depois de o jogo local e os saves estarem estáveis, avaliar a adaptação dos recursos online de Platinum:

- Salas privadas e presença de jogadores, quando compatíveis com as funções originais do jogo.
- Trocas e batalhas online para modos que Platinum realmente oferece.
- Recursos do Underground ou outras funções locais/online somente depois de mapear seus protocolos e estados.
- Distribuição de presentes/eventos por um serviço independente, com origem e formato documentados.
- Convites, códigos de sala, copiar/colar e mensagens claras de conexão.
- Relay próprio e opt-in, sem depender dos servidores Nintendo WFC encerrados.
- Proteção contra replay, pacotes inválidos, abuso e corrupção do save.
- Opção de jogar offline sem qualquer serviço de rede.

A implementação será experimental inicialmente. Nenhuma função online será marcada como pronta apenas porque a tela de sala aparece.

### 4.12 Launcher, execução independente e atualizações

O Arkeon terá duas formas de execução:

- **Aplicativo independente:** abrir diretamente, selecionar o perfil e iniciar o jogo.
- **Launcher gráfico:** instalar/atualizar o runtime, organizar perfis e cartuchos, gerenciar saves e mods e abrir o jogo.

Recursos do launcher:
- Página inicial com perfis e último jogo utilizado.
- Biblioteca de perfis/cartuchos.
- Página de saves e backups.
- Página de mods e índice.
- Configurações globais e por perfil.
- Atualizador com verificação criptográfica do pacote e recuperação em caso de falha.
- Download retomável, mensagens de erro e opção para desativar atualização automática.
- Atalho para abrir diretamente um perfil.
- Linha de comando com seleção de ROM/perfil, layout, janela/tela cheia, diagnóstico e logs.

O launcher não terá ROM, save, firmware ou asset de Platinum embutido.

### 4.13 Ferramentas de desenvolvimento e diagnóstico

- Editor próprio de pontos/câmeras de batalha por local, com preview e validação.
- Ferramenta de inspeção de recursos e arquivos Nitro para uso local.
- Captura de tela e, quando necessário, gravação curta de sequência para reproduzir falhas.
- Logs estruturados com fase do boot, subsistema, símbolo ausente e motivo de fallback.
- Painel de diagnóstico para renderer, áudio, entrada, memória e sincronização.
- Testes sintéticos e de contrato, separados de dados reais de cartucho.
- Testes visuais e de áudio reproduzíveis.
- Relatório de erro exportável sem incluir ROM, save ou conteúdo extraído.

### 4.14 Integrações opcionais

- Integração com sistemas de conquistas, quando houver suporte legítimo e compatível para Platinum.
- Metadados de jogo e atualizações do próprio Arkeon.
- Atalhos para frontends e launchers externos, sem exigir um launcher específico.
- Presets de controle para dispositivos portáteis e uso em sala de estar.

Essas integrações devem ser opcionais e não podem impedir o funcionamento offline.

## 5. Adaptações necessárias em relação ao Eidos

| Recurso da referência | Adaptação correta no Arkeon |
| --- | --- |
| Pokémon Black / White | Apenas Pokémon Platinum e revisões efetivamente suportadas |
| Seletor Black/White | Seletor de perfil, cartucho, região e revisão suportada |
| Telas e aplicativos de Unova | Telas, menus, Pokétch e recursos reais de Platinum |
| Batalhas no mapa de Unova | Receitas e câmeras próprias para mapas de Platinum |
| Três estilos de UI do Eidos | Três estilos originais do Arkeon, sem copiar a arte ou o código |
| WFC / Union Room | Serviços independentes mapeados para os recursos de Platinum |
| Ferramenta Spot Editor | Editor original de pontos e câmeras de Platinum |
| Mods de Black/White | API e formatos próprios com compatibilidade Platinum explícita |
| Builds para Switch/PS Vita/iOS/macOS | Fora do escopo atual, salvo decisão futura |

## 6. Regras obrigatórias de desenvolvimento

1. Trabalhar exclusivamente na branch `main`. Não criar branches alternativas.
2. Preservar o trabalho existente de cada colaborador. Não reescrever módulos ou commits de outro agente sem pedido explícito.
3. O código de plataforma, runtime, renderer, áudio, interface, ferramentas e serviços do Arkeon deve ser desenvolvido para o projeto, com Rust como linguagem central e C apenas nas fronteiras necessárias à integração autorizada.
4. Eidos é referência funcional e arquitetural. Não copiar seus subsistemas, gameplay, interface, temas, assets, cenas, receitas de câmera ou ferramentas.
5. Reutilização de pequenos componentes externos só pode ocorrer quando houver licença permissiva identificada, compatibilidade técnica comprovada e atribuição integral. O reúso existente está isolado e descrito em `docs/SDK_REUSE.md`; não amplia a permissão para novos componentes.
6. A fonte de jogo continua sendo a revisão autorizada de `pret/pokeplatinum`, obtida no checkout local ignorado pelo Git, com créditos de pret preservados e proveniência por unidade.
7. Não versionar ROMs, firmware, assets, NARC extraídos, saves, patches binários ou dados que reconstruam conteúdo protegido.
8. Não colocar dados de cartucho em CI, artefatos, releases ou issues.
9. Nenhum stub pode fingir que um serviço não implementado teve sucesso.
10. Não declarar o jogo jogável, um modo concluído ou uma plataforma suportada sem execução e testes reproduzíveis correspondentes.
11. Recursos online, downloads de mods e atualizações devem ser opcionais, verificados e desativáveis.
12. Não trocar a prioridade de um boot reproduzível e da progressão local por recursos avançados que dependam de um runtime ainda incompleto.

## 7. Ordem de implementação

A ordem abaixo evita construir menus, mods e serviços de rede sobre um jogo que ainda não inicia.

### Etapa A — Boot nativo confiável
- Completar ABI e serviços necessários ao caminho inicial do jogo.
- Completar cache e leitura dos dados privados do cartucho.
- Completar leitura e gravação segura de save.
- Iniciar o código de Platinum no host sem executar uma CPU ARM.
- Exibir uma primeira cena real ou um erro técnico específico, sem tela preta silenciosa.

**Saída verificável:** boot reproduzível em Windows e Linux; Android entra em seguida com o mesmo contrato de runtime.

### Etapa B — Modo clássico jogável
- Compositor 2D completo para as funções usadas pelo jogo.
- Pipeline 3D de campo.
- Entrada por teclado/controle/toque.
- Áudio do jogo.
- Menu, campo, transições e progressão inicial.

**Saída verificável:** início de jogo, movimentação, áudio, menus e save local funcionando.

### Etapa C — Experiência completa de jogo
- Sistemas de gameplay e batalhas integrados progressivamente a partir da descompilação autorizada.
- Cobertura dos menus e telas de Platinum.
- Saves, backups e recuperação.
- Testes de progressão e regressão por cena.

**Saída verificável:** percurso completo de uma nova partida até os créditos, com matriz de testes e limitações conhecidas.

### Etapa D — Remaster e opções
- Modo de uma tela, fallback por cena e tema.
- Receitas do campo, menus e batalhas.
- Batalhas no mapa real e ferramenta de câmeras.
- Três temas originais.
- Configurações no jogo e atalhos avançados.

**Saída verificável:** alternância Dual/Remaster, menus completos e batalhas Remaster em cenas validadas.

### Etapa E — Launcher e distribuição
- Interface de perfis/cartuchos.
- Gestão de saves, mods e preferências.
- Atualizador verificado e modo independente.
- Pacotes Windows/Linux e APK Android.
- Testes de instalação, atualização, remoção e recuperação.

**Saída verificável:** instalação limpa, seleção de ROM local, criação de perfil e execução sem depender do ambiente de desenvolvimento.

### Etapa F — Mods e ferramentas
- Formatos de mod, manifesto, overrides e compatibilidade.
- Gerenciador no jogo/launcher.
- API declarativa, eventos e sandbox.
- Ferramentas de edição e diagnóstico.
- Integrações opcionais de conquistas.

**Saída verificável:** instalar, verificar, habilitar, desabilitar, atualizar e remover um mod de teste sem corromper o save.

### Etapa G — Recursos online experimentais
- Relay independente.
- Salas, trocas e batalhas compatíveis com Platinum.
- Distribuição de eventos quando tecnicamente e legalmente apropriada.
- Segurança, observabilidade e teste de desconexão.

**Saída verificável:** sessões privadas testadas de ponta a ponta; offline continua funcionando sem rede.

## 8. Critérios de conclusão

Cada recurso terá um estado explícito: **não iniciado**, **em desenvolvimento**, **implementado parcialmente**, **implementado e testado**, **experimental** ou **fora do escopo**.

Um recurso só será considerado implementado e testado quando:
- o código estiver integrado à arquitetura real;
- houver testes apropriados;
- o comportamento tiver sido exercitado numa build da plataforma correspondente;
- limitações e condições de suporte estiverem documentadas;
- não houver dependência de ROM ou dados de jogo nos testes públicos.

Este plano define o alvo funcional do Arkeon. Não altera os critérios técnicos e legais já estabelecidos no README, em `docs/DATA_POLICY.md`, `docs/UPSTREAM_ATTRIBUTION.md`, `docs/SDK_REUSE.md` e `CONTRIBUTING.md`.

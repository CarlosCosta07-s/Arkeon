# Eidos → Arkeon: matriz geral de paridade de recursos

Este documento transforma a referência Eidos em um plano verificável para o
Arkeon. O objetivo é alcançar comportamento e qualidade equivalentes onde isso
faz sentido para Pokémon Platinum, com código próprio em Rust. Eidos é
referência de comportamento, experiência e critérios de validação; não é fonte
de código, assets, fixtures, tabelas copiadas ou dependências.

A paridade não significa copiar decisões específicas de Pokémon Black sem
confirmá-las em Platinum. Cada recurso precisa ser confrontado com os dados,
call sites, formatos e fluxos reais de Platinum. Recursos exclusivos de Black
só entram quando houver equivalente funcional ou uma decisão explícita de
produto.

## Princípios obrigatórios

1. Preservar a arquitetura Rust e o repositório existente.
2. Fazer commits pequenos somente na branch `main`.
3. Consultar a documentação e o comportamento observável do Eidos antes de
   implementar cada subsistema importante.
4. Implementar novamente: não copiar código, assets, fixtures ou estruturas
   internas do Eidos.
5. Manter ROMs, firmware, dados extraídos, saves e patches binários fora do
   repositório, CI, releases e issues.
6. Separar suporte planejado, implementação parcial, integração real e
   validação em hardware. Um parser ou teste sintético não comprova que o jogo
   funciona.
7. Registrar a evidência de Platinum para qualquer semântica que possa variar
   entre jogos ou regiões.

## Matriz geral

| Área | Comportamento-alvo observado no Eidos | Estado conhecido no Arkeon | Critério de conclusão |
|---|---|---|---|
| Inicialização | Fluxo nativo de inicialização do jogo, com serviços e recursos disponíveis antes do primeiro quadro | Bootstrap de Platinum ainda incompleto | Iniciar a partir da ROM selecionada e chegar ao título sem tela preta ou estado congelado |
| Dados do jogo | Seleção, verificação, extração inicial e acesso virtual aos arquivos | Leitores de cabeçalho, NitroFS, FAT/FNT e formatos parciais | Identidade Platinum validada, extração segura, integridade verificada e acesso por caminho |
| Saves | Slots, gravação, recuperação e avisos de falha | Leitura, validação, recuperação e persistência parciais | Ciclo real de salvar/carregar em Platinum, preservando dados e reportando falhas |
| Tela dupla | Layout DS clássico com as duas telas | Renderização 2D e composição em desenvolvimento | As duas telas de Platinum são compostas e apresentadas com escala e proporção corretas |
| Tela única | Composição por cena, usando elementos úteis das duas telas sem simplesmente esconder uma delas | Não demonstrado ponta a ponta | Inventário de cenas Platinum, layouts interativos e troca sem perder informação ou input |
| Estilos de interface | Estilos alternáveis com pré-visualização e persistência de opção | Não implementado | Estilos Platinum coerentes, preview seguro e configuração persistida |
| Batalhas remasterizadas | Batalha integrada visualmente ao cenário com câmeras específicas por local | Não implementado | Modo opcional, câmeras por cena Platinum, fallback clássico e testes de regressão |
| 2D | BG, sprites/OAM, affine, janelas, prioridades, blend e efeitos | Parsers e renderer 2D em evolução; integração pendente | Comparação de quadros e cenas de Platinum com referência verificável |
| 3D | Geometria, modelos, texturas, iluminação, fog, edge marking e antialiasing | Renderer 3D incompleto | Cobertura dos comandos e recursos usados por Platinum, com comparação de cenas |
| Backends gráficos | Backend nativo por plataforma e fallback quando indisponível | Não demonstrado | Backend selecionável/automático, fallback funcional e testes em cada plataforma |
| Resolução e escala | Renderização interna maior, proporções e janela ajustáveis | Não demonstrado | Escala sem distorção, resolução interna configurável e UI legível |
| VSync e ritmo | Sincronização com display, pacing estável e temporização de jogo independente do host | RTC/ticks e relógios DS parciais | Sem deriva de relógio, tearing controlado e ritmo estável em sessões longas |
| Áudio | Sequenciador, instrumentos, PCM/ADPCM/PSG, música, efeitos e cries | Decodificação e player host parciais; runtime compartilhado ainda sem integração ao ciclo de notas | Áudio real de Platinum em dispositivo, com 16 canais globais, key-off, prioridades e retomada corretos |
| Controles | Teclado, gamepad e toque; remapeamento e navegação coerente | Não demonstrado | Mapeamento configurável, hotplug e comportamento consistente entre plataformas |
| Velocidade | Texto instantâneo, fast-forward em níveis e modo sem limite, com controles configuráveis | Não implementado | Multiplicadores configuráveis sem quebrar áudio, RTC, animações ou temporização |
| Configurações | Tela interna organizada por categorias, com opções persistentes | Não implementado | Opções de vídeo, áudio, controles, layout e acessibilidade salvas e validadas |
| Modificações | Overrides de arquivos, regras e mods com isolamento e compatibilidade explícita | Não demonstrado | Formato documentado, validação, ordem determinística, desativação e recuperação segura |
| Launcher | Perfis, versões, instalações, gerenciamento de mods e inicialização | Não implementado | Launcher desktop com perfis independentes, integridade de download e execução reproduzível |
| Multiplayer | Recursos locais/online experimentais do Eidos | Não implementado; depende de escopo e compatibilidade de Platinum | Só declarar suporte após protocolo, segurança, compatibilidade e testes entre instâncias |
| Idiomas | Seleção/compatibilidade por região e textos corretos | Identificação de algumas edições Platinum; localização ainda incompleta | Cada região suportada passa por testes de texto, fontes, dados e fluxo de jogo |
| Diagnóstico | Logs, mensagens úteis, métricas e relatórios de benchmark | Diagnóstico ainda parcial | Erros acionáveis, logs sem dados privados e ferramentas de desempenho reproduzíveis |
| Distribuição | Builds desktop/mobile, atualização e verificação de integridade | CI de Rust em andamento; sem builds jogáveis confirmados | Pacotes reproduzíveis por plataforma, checksums e teste de instalação/execução |
| Acessibilidade e UX | Navegação por controle, feedback claro, preview e opções sem dependência do mouse | Não demonstrado | Fluxos completos por controle/toque, foco visível e mensagens de erro compreensíveis |

## Modos e opções que precisam entrar no inventário de produto

### Modos de apresentação
- Tela dupla clássica.
- Tela única/unificada com composição específica por cena.
- Estilos de interface selecionáveis e pré-visualização.
- Modo de batalha remasterizada, se Platinum permitir uma implementação fiel
  e se o modo puder permanecer opcional.

### Opções de vídeo
- Backend gráfico automático e seleção manual quando suportado.
- VSync e pacing.
- Escala e resolução interna.
- Filtros/qualidade visual somente quando houver implementação e validação.
- Tela cheia, janela e proporção.
- Diagnóstico do backend ativo e motivo de fallback.

### Opções de áudio
- Dispositivo de saída, volume mestre e níveis por categoria quando os
  callsites permitirem.
- Frequência de saída compatível com o mixer.
- Pausa, retomada, mute e recuperação após perda do dispositivo.
- Diagnóstico de underruns, canais e sequência ativa.

### Opções de entrada
- Teclado, gamepad e toque conforme plataforma.
- Remapeamento, deadzone e repetição.
- Navegação integral por controle.
- Separação entre input do launcher e input do jogo.

### Experiência de jogo
- Velocidade normal, texto instantâneo e fast-forward configurável.
- Saves com slots e mensagens de erro.
- Perfis isolados.
- Idioma/região suportados.
- Capturas e relatórios de diagnóstico.

### Extensibilidade
- Overrides de dados somente após definir formatos seguros e verificáveis.
- Mods com manifesto, versão de API, ordem de carregamento e conflitos claros.
- Ferramentas de inspeção/edição só depois que os formatos Platinum estiverem
  documentados e testados.

## Ordem de execução

1. **Fazer o jogo iniciar:** validar a cadeia de dados e completar o bootstrap
   nativo de Platinum.
2. **Fechar o caminho de apresentação:** composição 2D, geometria 3D,
   integração das telas e primeiro quadro estável.
3. **Fechar o runtime de jogo:** scheduler, input, relógios, arquivos, overlays
   e saves.
4. **Conectar o áudio real:** dispatcher das APIs usadas por Platinum,
   runtime global de canais, mixer e dispositivos host.
5. **Alcançar o fluxo jogável:** título, novo jogo, campo, menus, batalhas,
   eventos e salvamento.
6. **Adicionar paridade de produto:** tela única, estilos, controles,
   configurações, fast-forward, perfis e launcher.
7. **Adicionar recursos avançados:** remaster, mods e multiplayer apenas
   depois da estabilidade do fluxo básico.
8. **Validar e distribuir:** testes de regressão, benchmark e builds para
   Windows x64, Linux x86-64 e Android arm64.

## Referências consultadas

- Eidos README: recursos, plataformas, modos e controles.
- Eidos `docs/architecture.md`: separação entre código do jogo e camada host.
- Eidos `docs/runtime.md` e `docs/boot.md`: frame loop, scheduler e boot.
- Eidos `docs/engine-2d.md` e `docs/engine-3d.md`: comportamento gráfico.
- Eidos `docs/graphics-backends.md`: renderizadores e fallback.
- Eidos `docs/audio.md`: sequenciador, bancos, amostras, mixer e callback.
- Eidos `docs/unified-view.md`: composição por cena para tela única.
- Eidos `docs/launcher.md`: perfis, versões, mods e navegação por controle.
- Eidos `docs/modding.md`: superfície de extensibilidade.

Esta matriz é um plano, não uma declaração de que os recursos já existem no
Arkeon. Atualizar os estados somente quando o código e os testes fornecerem
evidência correspondente.

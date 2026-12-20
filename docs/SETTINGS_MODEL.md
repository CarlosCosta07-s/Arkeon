# Modelo e persistência das preferências do aplicativo

## Escopo

O módulo `arkeon_engine::settings` define um modelo tipado e independente das opções originais salvas por Pokémon Platinum. O módulo `arkeon_engine::settings_store` armazena as preferências do host e prepara a fronteira para a futura UI de configurações, o launcher e os adaptadores de plataforma.

A persistência é uma camada real, mas ainda não está ligada à inicialização de uma janela ou a uma tela de configurações. A existência de um campo no modelo não significa que a opção já tenha efeito no runtime.

## Grupos tipados

- **Janela:** janela normal, sem bordas ou tela cheia; geometria lembrada e validada.
- **Telas:** Dual Screen ou Remaster; orientação vertical/horizontal, inversão, espaço entre telas e escala inteira.
- **Gráficos:** seleção automática/OpenGL/Vulkan/Direct3D 12, composição 2D em software/automática/hardware, resolução interna separada para 2D e 3D, filtro, antialiasing, contorno e névoa.
- **Áudio:** volume principal, balanço estéreo, latência, modo mono/estéreo e identificador opcional de saída.
- **Desempenho:** VSync, descarte de apresentações atrasadas sem pular lógica de simulação e avanço rápido em modo segurar/alternar com 2×, 4× ou ilimitado.
- **Interface:** temas próprios Classic, Modern e Remaster; escala automática/inteira, ícones de controle, texto instantâneo, transições e fundo de batalha.
- **Entrada:** ações do DS e atalhos do aplicativo, com associações de teclado, controle, mouse ou toque.
- **Diagnóstico:** FPS, tempo de frame, backend gráfico e logs detalhados.

## Arquivo de preferências

O `SettingsStore` recebe o caminho do arquivo do host; a escolha do diretório por sistema operacional fica com o futuro launcher/adaptador. O formato textual próprio atual usa o cabeçalho `arkeon_settings=1`, chaves estáveis e uma linha por associação de controle. Identificadores de dispositivos são serializados em hexadecimal UTF-8 para evitar ambiguidades com separadores e quebras de linha.

Garantias implementadas:

1. O arquivo tem versão própria e o leitor rejeita versões futuras desconhecidas.
2. O esquema legado v0 é migrado para v1, preservando os padrões atuais para campos ainda não existentes.
3. A gravação valida o modelo antes de tocar no arquivo.
4. O conteúdo novo é escrito em arquivo temporário e sincronizado antes da substituição.
5. A geração anterior é preservada como `.bak`; um backup válido não é substituído por um arquivo principal corrompido.
6. Na inicialização, o carregador tenta primário, backup e então defaults, retornando a origem e um aviso de diagnóstico.
7. Arquivos com campos duplicados, campos desconhecidos, valores malformados, bindings conflitantes ou tamanho excessivo são rejeitados.
8. A persistência nunca abre, modifica ou grava o save de Pokémon Platinum.

O armazenamento preserva uma geração anterior, não um histórico ilimitado. O caminho final, permissões, concorrência entre processos e integração com o ciclo de vida do launcher ainda serão definidos no adaptador da plataforma.

## Comportamento de configuração inspirado no Eidos

A documentação atual de configurações do Eidos separa as opções do port das opções originais do jogo, oferece captura de controles e distingue preferências do host das opções que pertencem ao save. O Arkeon seguirá a mesma separação funcional:

- Preferências do Arkeon serão aplicadas e persistidas pelo aplicativo, sem contaminar o save.
- Opções originais de Platinum serão lidas e gravadas somente nos campos reais do save, após auditoria de seus contratos.
- A futura UI deverá oferecer navegação por teclado, controle e toque; captura e cancelamento de bindings; restauração de padrões; reversão de alterações ainda não confirmadas; e mensagens claras para opções indisponíveis.
- O acesso às configurações durante o jogo deverá retornar à mesma sessão, sem forçar o jogador a reiniciar ou perder o estado.

Isso descreve o comportamento-alvo, não uma UI já implementada.

## Regras de integridade

1. A configuração do aplicativo tem versão de esquema própria.
2. Valores de janela, escalas, gap, áudio e bindings são validados antes de serem aplicados.
3. Duas ações não podem disputar a mesma entrada física no mesmo escopo de dispositivo.
4. O identificador do controle físico é normalizado pelo adaptador, nunca exposto como código específico de SDL/DirectInput/Android no modelo compartilhado.
5. Restaurar padrões afeta somente preferências do aplicativo.
6. Opções do jogo que pertencem ao save devem ser modeladas e gravadas separadamente, após confirmar os campos e os caminhos de Platinum.

## Limites deste incremento

- Não existe ainda uma tela de configurações nem integração com backend de janela, GPU, mixer de áudio, dispositivo de entrada ou UI.
- O diretório de configuração por plataforma ainda não é escolhido pelo aplicativo.
- O modelo não é aplicado automaticamente ao runtime; persistir uma preferência não comprova suporte ao backend indicado.
- Modos Remaster, antialiasing, contorno, névoa e transições só poderão ser ativados por um adaptador quando o subsistema correspondente estiver implementado e validado.
- Modos de jogo, mods, rede e conquistas terão seções funcionais próprias quando seus serviços existirem; a UI não exibirá controles que não tenham comportamento real.

O código e os tipos foram escritos para o Arkeon. Nenhum código, tema, asset ou ferramenta do Eidos foi incorporado.

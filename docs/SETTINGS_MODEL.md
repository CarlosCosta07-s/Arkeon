# Modelo de preferências do aplicativo

## Escopo

O módulo `arkeon_engine::settings` define um modelo tipado e independente das opções originais salvas por Pokémon Platinum. Ele prepara a fronteira entre a futura UI de configurações, o launcher e os adaptadores de plataforma.

Este incremento não implementa uma tela de configurações, não cria janela e não persiste arquivos. A existência de um campo no modelo não significa que a opção já tenha efeito no runtime.

## Grupos tipados

- **Janela:** janela normal, sem bordas ou tela cheia; geometria lembrada e validada.
- **Telas:** Dual Screen ou Remaster; orientação vertical/horizontal, inversão, espaço entre telas e escala inteira.
- **Gráficos:** seleção automática/OpenGL/Vulkan/Direct3D 12, composição 2D em software/automática/hardware, resolução interna separada para 2D e 3D, filtro, antialiasing, contorno e névoa.
- **Áudio:** volume principal, balanço estéreo, latência, modo mono/estéreo e identificador opcional de saída.
- **Desempenho:** VSync, descarte de apresentações atrasadas sem pular lógica de simulação e avanço rápido em modo segurar/alternar com 2×, 4× ou ilimitado.
- **Interface:** temas próprios Classic, Modern e Remaster; escala automática/inteira, ícones de controle, texto instantâneo, transições e fundo de batalha.
- **Entrada:** ações do DS e atalhos do aplicativo, com associações de teclado, controle, mouse ou toque.
- **Diagnóstico:** FPS, tempo de frame, backend gráfico e logs detalhados.

## Regras de integridade

1. A configuração do aplicativo tem versão de esquema própria.
2. Valores de janela, escalas, gap, áudio e bindings são validados antes de serem aplicados.
3. Duas ações não podem disputar a mesma entrada física no mesmo escopo de dispositivo.
4. O identificador do controle físico é normalizado pelo adaptador, nunca exposto como código específico de SDL/DirectInput/Android no modelo compartilhado.
5. Restaurar padrões afeta somente preferências do aplicativo.
6. Opções do jogo que pertencem ao save devem ser modeladas e gravadas separadamente, após confirmar os campos e os caminhos de Platinum.

## Limites deste incremento

- O modelo não é serializado nem migrado ainda.
- Ainda não existe integração com um backend de janela, GPU, mixer de áudio, dispositivo de entrada ou UI.
- O valor de um backend representa uma preferência, não comprova que ele exista na plataforma atual.
- Modos Remaster, antialiasing, contorno, névoa e transições só poderão ser ativados por um adaptador quando o subsistema correspondente estiver implementado e validado.
- Modos de jogo, mods, rede e conquistas terão seções funcionais próprias quando seus serviços existirem; a UI não exibirá controles que não tenham comportamento real.

O código e os tipos foram escritos para o Arkeon. Nenhum código, tema, asset ou ferramenta do Eidos foi incorporado.

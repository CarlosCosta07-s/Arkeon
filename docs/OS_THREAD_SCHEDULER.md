# Núcleo de scheduler de threads host

## Referência de comportamento

A implementação foi iniciada depois de revisar:

- Eidos \`main\`, HEAD \`31a542acc007757dd01994fec61a02289ed066fe\`, especialmente \`docs/boot.md\` e \`docs/runtime.md\`.
- Contrato público NitroSDK para \`OS_InitThread\`, \`OS_CreateThread\`, \`OS_WakeupThread\`, \`OS_SleepThread\`, \`OS_YieldThread\`, \`OS_DisableScheduler\` e \`OS_EnableScheduler\`.
- Código de Platinum fixado pelo Arkeon em \`79f40c44924565dc1e88a498db9728f633dabe01\`.

A referência comportamental do Eidos confirma que o loop de \`NitroMain\` precisa continuar sendo o fluxo do jogo e que a espera por IRQ/VBlank deve permitir que o host avance o sistema quando o jogo estiver bloqueado. A implementação Arkeon é própria; nenhum scheduler, código, estrutura, fixture ou ferramenta Eidos foi copiado.

## Primeira fatia implementada

O módulo \`arkeon_ds_services::os_thread\` fornece um núcleo determinístico em Rust:

- cria a thread launcher com prioridade 16 e a idle com prioridade 32;
- inicia a launcher como corrente e deixa a idle pronta;
- cria threads de usuário em \`Sleeping\`, exigindo wakeup explícito;
- mantém filas de prontidão separadas por prioridade;
- seleciona primeiro a menor prioridade numérica;
- permite wakeup, preempção por prioridade superior, sleep, yield e encerramento de threads de usuário;
- preserva launcher/idle como threads do sistema;
- implementa o contador aninhado de desabilitação do scheduler;
- usa IDs monotônicos e snapshots sem expor ponteiros host.

A seleção de threads de mesma prioridade nesta primeira fatia usa a ordem de entrada na fila pronta e o yield move a corrente para o fim. A regra exata de inserção da lista interna Nitro para todas as combinações de criação, wakeup, sleep e prioridade ainda precisa de confirmação antes de declarar paridade integral. Os testes atuais verificam a política do modelo Arkeon e as transições explícitas, não comparam com o driver Nitro em execução.

## Limites intencionais desta etapa

Este núcleo **não**:

- cria \`std::thread\`, stacks ou contextos hospedeiros;
- transfere efetivamente o run token entre threads reais;
- executa a thread idle nem liga o Halt ao produtor VBlank;
- define o layout C de \`OSThread\`/ \`OSThreadQueue\`;
- exporta \`OS_InitThread\`, \`OS_CreateThread\`, \`OS_SleepThread\`, \`OS_WakeupThread\` ou outras funções C;
- substitui \`OS_WaitIrq\` nem a Condvar global já existente;
- declara \`OS_Init\` operacional.

A integração real deve manter uma única thread do jogo executando por vez, entregar interrupções em pontos permitidos e acordar as threads corretas por prioridade. O próximo incremento será a camada de execução hospedeira/espera e seu teste concorrente; depois virá a ABI C. Só quando todas as dependências ARM9 de \`OS_Init\` estiverem satisfeitas será criada a exportação completa de \`OS_Init\`.

## Validação CI da primeira fatia

A revisão que contém o núcleo do scheduler foi validada no run 2015:

- Linux: formatação, testes do workspace, SaveTable, ABI C/Rust, Clippy e SVG passaram.
- Windows: os mesmos passos passaram.
- Android arm64: compilação cruzada do runtime e das crates de compatibilidade passou.

Execução: https://github.com/CarlosCosta07-s/Arkeon/actions/runs/47480864714

Isso confirma compilação e testes automatizados nas configurações listadas; não significa que o scheduler esteja conectado ao loop de Platinum, nem que o jogo tenha sido executado em aparelho Android.

## Filas de espera

A revisão seguinte acrescenta \`OsThreadQueueId\` e filas de espera identificadas por sessão:

- \`create_wait_queue\` cria uma fila vazia após a inicialização do núcleo.
- \`sleep_current_on_queue\` põe a thread corrente em Sleeping e registra a associação à fila.
- \`wake_queue\` remove todos os waiters da fila, passa os válidos para Ready e executa uma única seleção por prioridade.
- \`wake_thread\` continua sendo o caminho de wakeup direto; se a thread aguardava numa fila, remove a identidade dessa fila antes de torná-la Ready.
- Snapshots expõem a fila de espera sem compartilhar ponteiros ou objetos mutáveis.

Isso modela a semântica central de \`OS_SleepThread(queue)\`/\`OS_WakeupThread(queue)\` e \`OS_WakeupThreadDirect(thread)\`; não implementa os layouts ou a ABI C Nitro. As filas ainda são estruturas Rust do modelo determinístico. Não existem threads de sistema operacional, run token, stacks, context switch ou ligação com \`OS_WaitIrq\`.

Referências comportamentais consultadas antes desta subetapa: Eidos \`docs/boot.md\` e \`docs/runtime.md\`, HEAD \`31a542acc007757dd01994fec61a02289ed066fe\`. A implementação das filas e do scheduler foi escrita independentemente em Rust. Os detalhes de empate de prioridade e as regras de filas Nitro mais específicas ainda devem ser validados contra o SDK fixado antes de declarar paridade integral.

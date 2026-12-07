# Integração Nitro PXI de Platinum

> Plano de integração e contrato de inserção. Este documento distingue o que já existe no Arkeon do que ainda precisa ser ligado aos callsites C originais. Não declara PXI completo nem boot funcional.

## Revisões de referência

- Arkeon: `main`, HEAD `512976577cd67e28d74063b4cf00babdabc9d6cce8d61697892b541eec0db0c1` (06/12/2026).
- Eidos: `main`, HEAD `5a0ea3f9ba0b20afb08a9e762999dbb31b58fc45` (consulta desta etapa).
- Platinum: `pret/pokeplatinum`, revisão autorizada `79f40c44924565dc1e88a498db9728f633dabe01`.
- NitroSDK: `ntrtwl/NitroSDK`, revisão `eaae40f199c0a8827947afbc33227b6ba2f9d45c`, fixada pelo wrap de Platinum.

Eidos foi consultado em `docs/boot.md` e `docs/runtime.md`. A regra aplicada é separar código original do jogo, memória DS e serviços de host. O loop do jogo continua sendo dono do fluxo; o host entrega interrupções, espera e serviços dependentes de hardware. Arkeon implementa suas próprias camadas Rust/C, sem transplantar código, estruturas, fixtures ou ferramentas do Eidos.

## 1. Contrato Nitro confirmado

A fonte NitroSDK fixada em `libraries/pxi/src/pxi_fifo.c` estabelece:

1. `PXI_InitFifo` é inicialização única protegida por desabilitação/restauração de interrupções.
2. O endpoint zera seu próprio `OSSystemWork.pxiHandleChecker[PXI_PROC_ARM]` e limpa as 32 entradas da tabela local de callbacks.
3. Configura IPC FIFO: limpa a fila de envio, habilita FIFO, habilita IRQ de recepção e limpa o estado de erro conforme os bits de controle Nitro.
4. Remove/instala a máscara e o handler `OS_IE_FIFO_RECV`, habilita a máscara e executa o handshake IPCSYNC com o outro processador. O lado ARM9 espera o ciclo de resposta do ARM7; o lado ARM7 publica os nibbles de sincronização.
5. `PXI_SetFifoRecvCallback` atualiza a entrada local e o bit correspondente em `pxiHandleChecker[PXI_PROC_ARM]` dentro de uma seção crítica.
6. `PXI_IsCallbackReady(tag, proc)` consulta a palavra publicada pelo processador indicado, não a tabela local do chamador.
7. `PXI_SendWordByFifo` valida tag de cinco bits e payload de 26 bits e retorna os status Nitro de erro, FIFO cheia ou sucesso.
8. `PXIi_HandlerRecvFifoNotEmpty` drena a FIFO até ficar vazia. Mensagens com callback registrado são entregues ao callback; mensagens sem callback e sem erro recebem resposta de erro. Mensagens já marcadas como erro não geram resposta recursiva.

A representação wire de `PXIFifoMessage` é: tag nos bits 0–4, erro no bit 5 e payload nos bits 6–31. `PXI_MAX_FIFO_TAG` é 32. Os status públicos observados são 0, -1, -2, -3, -4 e -5, conforme `include/nitro/pxi/common/fifo.h`.

## 2. O que o Arkeon já possui

### Serviços Rust

- `crates/ds-services/src/pxi.rs`: mensagem wire, FIFO bidirecional com profundidade 16, estado de controle, callbacks por endpoint, transporte compartilhado e primitiva de handshake IPCSYNC.
- `crates/ds-services/src/os_system_work.rs`: layout wire `OSSystemWork` de 0x400 bytes e campos PXI.
- `crates/engine/src/guest_memory.rs`: uma única instância compartilhada de `OsSystemWork` para a sessão guest; os dois endereços de `pxiHandleChecker` são acessíveis pelos dois processadores e escritas guest atualizam o mesmo backing.
- `crates/engine/src/platinum_bootstrap.rs`: preparação de memória host da Main Arena, ainda sem execução de `OS_Init`/ `InitSystem`/ `NitroMain`.

Os endereços medidos no mapa de Platinum/Nitro são:
- `HW_MAIN_MEM_SYSTEM_ADDRESS = 0x027FFC00`.
- `pxiHandleChecker[0]`: `0x027FFF88` (ARM9).
- `pxiHandleChecker[1]`: `0x027FFF8C` (ARM7).

A leitura/escrita do checker e seus limites de acesso já têm testes. Isso valida a palavra compartilhada, não o fluxo completo PXI.

### Lacunas

- A primitiva de handshake não executa um ARM7 real nem substitui o serviço peer de sistema.
- O transporte Rust não está conectado aos registradores IPC FIFO/IPC SYNC do mapa de registradores do guest.
- A tabela de callbacks Rust não está publicada por uma ABI C Nitro usada pelo código original.
- Não há ainda ABI host completa para `PXI_InitFifo`, `PXI_SetFifoRecvCallback`, `PXI_IsCallbackReady`, `PXI_SendWordByFifo` e `PXIi_HandlerRecvFifoNotEmpty`.
- O dispatcher IRQ ainda não liga o bit FIFO_RECV a uma drenagem real da FIFO e ao callback C registrado.
- O lado ARM7 ainda não fornece responders reais para tags de RTC, touch, som, PM, FS, OS, cartão e demais serviços efetivamente usados por Platinum.
- A inicialização e a ordem de encerramento da sessão PXI não estão conectadas a `OS_Init`/ `InitSystem`.

## 3. Inserção arquitetural obrigatória

Não colocar o protocolo PXI dentro de `NitroMain`, do renderer, do mixer de áudio ou do loop de frames. A inserção deve seguir estas fronteiras:

| Camada | Responsabilidade | Local recomendado |
|---|---|---|
| Código original NitroSDK/Platinum | Chamadas PXI e callbacks do jogo | Unidades C originais compiladas para host |
| ABI de compatibilidade | Símbolos C, tipos/status de largura fixa, callbacks e estado de sessão | `crates/ds-services` + módulo FFI privado |
| Sessão de hardware DS | IPCSYNC, IPCFIFOCNT, send/receive FIFO e IRQ | Serviço PXI da sessão guest em `crates/engine` |
| Memória compartilhada | `OSSystemWork.pxiHandleChecker` e parâmetros de sinalização | backing único de `GuestMemorySession` |
| Peer ARM7 | Respostas aos comandos realmente solicitados pelo ARM9 | serviço ARM7 hospedeiro separado, por domínio/tag |
| Runtime/frame | Entrega do IRQ no ponto correto e handoff de thread | dispatcher IRQ e scheduler host |
| Adaptador de plataforma | relógio, espera e eventos reais do host | adaptadores Windows/Linux/Android |

A sessão PXI deve ser criada antes de `InitSystem` chamar o caminho Nitro que a utiliza, e permanecer viva enquanto callbacks e threads puderem acessá-la. Os ponteiros de callback são válidos somente dentro do contrato de vida da sessão. Nenhum ponteiro host deve ser gravado em `OSSystemWork`; seus campos de endereço continuam sendo valores guest de 32 bits.

## 4. Ordem de implementação

### PXI-1 — Fechar contrato de sessão e ABI

- Criar um objeto de sessão PXI por instância guest, sem estado global cruzado entre sessões.
- Definir o binding C/Rust de duração explícita para o serviço PXI e o backing `OsSystemWork`.
- Exportar primeiro `PXI_SetFifoRecvCallback` e `PXI_IsCallbackReady`, com validação de tag/processador e seção crítica compatível com IE/IME.
- Garantir que a máscara de callback consultada seja a palavra do endpoint correto em `OSSystemWork`.
- Acrescentar fixture C/Rust com assinaturas Nitro e teste de duas sessões independentes.

### PXI-2 — Ligar registradores e FIFO

- Implementar hooks de leitura/escrita para `IPCSYNC`, `IPCFIFOCNT`, `IPCFIFOSEND` e `IPCFIFORECV` no register file guest.
- Preservar bits read-only, write-one-to-clear, comandos de limpeza, estados empty/full/error e IRQ-enable conforme o contrato Nitro.
- Conectar `PXI_SendWordByFifo` ao transporte e aos status Nitro exatos.
- Não simular sucesso quando o peer está ausente: retornar estado/erro definido e diagnóstico.

### PXI-3 — Handler e interrupção

- Implementar a drenagem de FIFO do handler Nitro, incluindo callback e resposta de erro quando não há callback.
- Ligar o evento receive-not-empty ao dispatcher `OS_IE_FIFO_RECV`.
- Entregar o handler somente quando IE/IME e a máscara de IRQ permitirem.
- Não executar callbacks sob mutex do transporte; retirar a mensagem, liberar o lock e então chamar o callback.
- Testar reentrância, callback que envia outra mensagem, FIFO vazia/cheia, erro sticky e encerramento durante callback.

### PXI-4 — Bootstrap e peer ARM7

- Inicializar a sessão e os registradores antes da chamada original de `InitSystem` que habilita FIFO_RECV.
- Implementar o handshake por dois endpoints cooperativos, sem tratar um modelo de handshake isolado como CPU ARM7.
- Adicionar responders somente para tags e protocolos comprovadamente usados por Platinum/NitroSDK; manter serviços não implementados explicitamente indisponíveis.
- Integrar o ciclo de vida ao reset/desligamento para não deixar callbacks ou ponteiros pendentes.

## 5. Call sites Platinum que devem permanecer originais

Na revisão fixada, `src/system.c::InitSystem` registra o handler VBlank, habilita `OS_IE_V_BLANK` e `OS_IE_FIFO_RECV`, habilita IRQ e ativa VBlank do GX. O Arkeon deve fornecer o comportamento dos registradores/dispatcher e do handler FIFO sem mover a ordem destas chamadas.

`src/main.c::NitroMain` permanece o proprietário do loop. O host não deve chamar um segundo `step` de gameplay enquanto NitroMain também está rodando. A espera `OS_WaitIrq(TRUE, OS_IE_V_BLANK)` é um ponto de handoff ao host: o host avança VBlank, entrega IRQs pendentes e acorda a thread correta. O serviço PXI não pode executar callbacks FIFO fora do dispatcher/contrato de interrupção.

A criação dos quatro `SysTaskManager` permanece em `InitSystem`, com capacidades 160/32/32/4. Os callbacks main/VBlank/post-VBlank/print continuam sendo executados pelos callsites originais documentados em `docs/PLATINUM_SYS_TASKS.md`; não os mover para o event pump PXI.

## 6. Critérios de aceite

- ABI C compilada contra os headers NitroSDK fixados e comparada com os protótipos públicos.
- Fixture C/Rust confirma status, layout e ownership; nenhum `bool`, `Vec`, `String` ou enum Rust sem representação cruza a ABI.
- Testes de duas sessões provam isolamento de callbacks e transporte.
- ARM9 e ARM7 leem os mesmos bytes do `OSSystemWork` compartilhado.
- Registradores IPC têm testes de semântica de leitura/escrita e efeitos colaterais.
- IRQ FIFO só é entregue quando as máscaras permitem e executa o handler correto.
- Nenhum callback roda sob lock interno do transporte.
- CI Linux/Windows e cross-compile Android arm64 passam.
- O primeiro boot headless executa a sequência original até um marco registrado, sem afirmar tela jogável antes de provar o caminho completo.

## Referências consultadas

- Eidos boot: https://github.com/Project-Holon/eidos/blob/main/docs/boot.md
- Eidos runtime: https://github.com/Project-Holon/eidos/blob/main/docs/runtime.md
- NitroSDK PXI FIFO (revisão fixada): https://github.com/ntrtwl/NitroSDK/blob/eaae40f199c0a8827947afbc33227b6ba2f9d45c/libraries/pxi/src/pxi_fifo.c
- NitroSDK PXI FIFO header (revisão fixada): https://github.com/ntrtwl/NitroSDK/blob/eaae40f199c0a8827947afbc33227b6ba2f9d45c/include/nitro/pxi/common/fifo.h
- Platinum InitSystem: https://github.com/pret/pokeplatinum/blob/79f40c44924565dc1e88a498db9728f633dabe01/src/system.c
- Platinum NitroMain: https://github.com/pret/pokeplatinum/blob/79f40c44924565dc1e88a498db9728f633dabe01/src/main.c
- Arkeon SystemWork: https://github.com/CarlosCosta07-s/Arkeon/blob/main/crates/ds-services/src/os_system_work.rs
- Arkeon PXI: https://github.com/CarlosCosta07-s/Arkeon/blob/main/crates/ds-services/src/pxi.rs


## 7. ABI C de callbacks PXI vinculada à sessão (06/12/2026)

### Referências de comportamento

A revisão atual de Eidos consultada para esta etapa é `Project-Holon/eidos/main` em `ecd5b2010821d343b34ab2cee8b46dd5f67a9afc` (06/12/2026). Em `sdk/pxi.c` e `sdk/pxi.h`, `PXI_SetFifoRecvCallback` mantém a tabela e publica o bit da tag em `OSSystemWork`; `PXI_IsCallbackReady` consulta a palavra do processador solicitado. A inicialização das FIFOs e a cooperação ARM7 continuam sendo uma responsabilidade distinta de `PXI_InitFifo`.

O contrato C foi conferido no NitroSDK fixado em `eaae40f199c0a8827947afbc33227b6ba2f9d45c`: `PXI_SetFifoRecvCallback(int, PXIFifoCallback)`, `PXI_IsCallbackReady(int, PXIProc)`, `PXI_PROC_ARM9 = 0`, `PXI_PROC_ARM7 = 1`. O Arkeon preserva esses contratos sem copiar a implementação do Eidos.

### Implementação do Arkeon

- `arkeon-engine::pxi_ffi` exporta os símbolos C `PXI_SetFifoRecvCallback` e `PXI_IsCallbackReady`.
- `GuestMemorySession::bind_pxi_c_api(domain)` cria um binding explícito para a sessão e o endpoint que estão executando o código C. O chamador mantém o guarda vivo durante a chamada nativa.
- Os bindings são locais à thread, empilháveis e restaurados por RAII. Uma sessão aninhada não mistura tabelas com a sessão externa; o guarda não pode ser enviado para outra thread.
- A callback C é armazenada pelo `PxiReceiveService` e o bit de prontidão é publicado no mesmo `OsSystemWork` compartilhado que a memória guest consulta. `PXI_IsCallbackReady` lê o endpoint indicado pelo argumento `proc`.
- Tags fora de 0..31, processadores desconhecidos e chamadas sem uma sessão vinculada falham de forma fechada: registro não altera estado e a consulta retorna FALSE.

### Limites

Esta etapa fecha somente a borda C dos dois símbolos de callback. Ela **não** implementa `PXI_InitFifo`, o handshake completo ARM9/ARM7, firmware/responders ARM7 ou o caminho C original de `OS_Init`/`NitroMain`. O runtime ainda precisa instalar o guarda em torno das chamadas às unidades nativas; sem um binding ativo, os símbolos retornam FALSE/ignoram registro. O dispatcher IRQ18 existente continua responsável pela entrega das mensagens, sem executar callbacks durante a inscrição.

Os testes desta etapa são sintéticos e verificam publicação no checker compartilhado, isolamento entre sessões aninhadas, remoção de callbacks e entradas inválidas. Eles não equivalem a um boot de Platinum nem demonstram comunicação com firmware real.



## 8. Inicialização one-shot PXI e handler IRQ18 (06/12/2026)

### Referências verificadas

A revisão atual consultada de Eidos é `Project-Holon/eidos/main`, commit `ecd5b2010821d343b34ab2cee8b46dd5f67a9afc`. Em `sdk/pxi.c`, `PXI_InitFifo` é o shim que prepara o FIFO, registra o handler de recepção e avança a metade ARM7 do handshake IPCSYNC durante a espera. O runtime entrega o handler depois do retorno da espera/halt, não no instante da escrita FIFO.

O contrato do SDK foi conferido em `ntrtwl/NitroSDK`, revisão `eaae40f199c0a8827947afbc33227b6ba2f9d45c`: `libraries/pxi/src/pxi_fifo.c`, `include/nitro/pxi/common/fifo.h` e `include/nitro/os/common/interrupt.h`. A inicialização limpa a tabela local de callbacks e o checker do processador, prepara `IPCFIFOCNT`, limpa o pedido IRQ18, instala `PXIi_HandlerRecvFifoNotEmpty` e habilita a máscara de recepção. `OS_ResetRequestIrqMask` retorna a máscara IF anterior e limpa apenas os bits solicitados.

### Implementação própria

- `PxiReceiveService::initialize_endpoint` mantém o estado one-shot por sessão e endpoint. A operação é serializada com o registro de callback; limpa somente a tabela e o `pxiHandleChecker` do endpoint, ativa a FIFO e o receive IRQ e limpa a fila de envio daquele endpoint.
- `PXI_InitFifo` agora é exportado com a assinatura C Nitro. Para o endpoint ARM9, chama o serviço one-shot, prepara a vista ARM7 host, limpa o pedido IRQ18, registra o handler e habilita a máscara.
- O handshake é limitado e reproduzível: `PxiArm7StartupPeer` avança o nibble 8→0 dentro da espera de inicialização. Esse peer implementa somente o protocolo IPCSYNC; não é execução de firmware ARM7 nem um processador.
- `PXIi_HandlerRecvFifoNotEmpty` é exportado e registrado como handler IRQ18. Ele drena a FIFO pelo serviço da sessão ativa; a tabela e o transporte são liberados antes de cada callback C.
- `OS_ResetRequestIrqMask` foi acrescentado à ABI host com o retorno do IF anterior e sem consumir pedidos de outras fontes.
- A fixture `arkeon-ffi-probe` agora compila código C que chama `PXI_InitFifo`, `PXI_SetFifoRecvCallback` e `PXI_IsCallbackReady`. O teste envia uma mensagem pelo endpoint ARM7 e confirma que o dispatcher de IRQ entrega o callback C registrado para ARM9.

### Limites que permanecem

O peer ARM7 continua sendo um conjunto de serviços host, não a execução do firmware ARM7 nem das unidades ARM7 completas do NitroSDK. Os responders próprios já disponíveis são OS (tag 12), PM (tag 8), CARD (tag 14) e RTC (tag 5, quando a plataforma configura o relógio antes de PXI_InitFifo). Touch, som, FS/backup, NVRAM, Slot-2, microfone e wireless ainda exigem seus protocolos específicos. A inicialização do endpoint ARM9 e a preparação do peer ARM7 permanecem ligadas ao binding explícito da sessão.

O binding PXI deve permanecer vivo na mesma thread que executa o código guest e recebe o dispatcher IRQ. Sem binding ativo, os símbolos C falham de forma fechada e o handler não consome a FIFO. O código original `OS_Init`, `InitSystem` e `NitroMain` ainda não está conectado a uma sessão executável. Portanto, esta etapa não declara boot headless nem primeira tela de Platinum.



## 9. Envio C por PXI_SendWordByFifo (06/12/2026)

### Contrato NitroSDK conferido

Na revisão fixada ntrtwl/NitroSDK (eaae40f199c0a8827947afbc33227b6ba2f9d45c), libraries/pxi/src/pxi_fifo.c implementa PXI_SendWordByFifo(int fifotag, u32 data, BOOL err) empacotando PXIFifoMessage e delegando a PXIi_SetToFifo. A rotina consulta primeiro IPCFIFOCNT.ERR, reconhece o erro e retorna PXI_FIFO_FAIL_SEND_ERR (-1); depois desabilita interrupções, verifica SEND_FULL e retorna PXI_FIFO_FAIL_SEND_FULL (-2) sem escrever; se houver espaço, escreve a palavra em IPCFIFOSEND, restaura o estado de interrupções e retorna sucesso (0).

### Implementação própria do Arkeon

- PxiTransport::try_send_from_arm9/arm7 modela o caminho não bloqueante da API separadamente da escrita bruta em IPCFIFOSEND. A fila cheia é observada antes do envio e não cria um erro sticky novo; erros anteriores continuam sendo reconhecidos e devolvidos uma vez.
- PxiReceiveService::acknowledge_send_error reconhece o estado ERR antes da seção crítica, e PxiReceiveService::send_word serializa a tentativa de envio no endpoint da sessão.
- arkeon-engine::pxi_ffi exporta PXI_SendWordByFifo(int, u32, BOOL) com os status Nitro 0, -1 e -2, e protege a verificação de fila e a escrita por OS_DisableInterrupts/OS_RestoreInterrupts.
- A fixture C chama o símbolo exportado e o teste Rust confere: chamada antes da inicialização, transferência ARM9→ARM7 com os campos tag/data/error preservados, código -2 repetido para FIFO cheia e reconhecimento -1 de um ERR anterior gerado por escrita bruta.

### Limites

Este incremento implementa o contrato de envio da API no transporte host, mas não adiciona firmware ARM7 nem responders de serviço (SOUND, RTC, PM, FS, OS, cartão). O envio com sucesso comprova enfileiramento e entrega a um callback sintético de teste; não comprova ainda que NitroMain, OS_Init ou os serviços reais de Platinum concluam o boot.


## 10. Responder ARM7 para o tag OS (06/12/2026)

### Comportamento de referência

O NitroSDK declara PXI_FIFO_TAG_OS = 12; OS_InitReset espera que o endpoint ARM7 anuncie esse callback antes de registrar sua própria callback ARM9. OS_ResetSystem envia o comando 0x10 pelo tag OS e aguarda a confirmação recebida pelo endpoint ARM9. O Eidos descreve o mesmo fluxo e esclarece que o comando de término não deve ser ecoado, pois isso provocaria uma segunda terminação.

### Implementação no Arkeon

- PXI_InitFifo inicializa o endpoint host ARM7 e registra o responder OS no tag 12, publicando a disponibilidade em OSSystemWork.
- O responder ignora mensagens marcadas como erro, confirma apenas o comando RESET (0x10) com uma resposta tag 12 contendo 0x1000 e não ecoa comandos de término.
- A resposta ARM7 solicita IRQ18 no endpoint ARM9 apenas depois de entrar na FIFO, respeitando a habilitação de receive IRQ.
- OS_RestoreInterrupts entrega o passo FIFO ARM7 somente quando o OsThreadHostRuntime confirmou que a thread atual possui o run-token e há um peer ARM7 instalado. O dispatcher usa guarda contra reentrância.
- O teste C/Rust confirma prontidão do tag 12 em ARM7, ida e volta do comando RESET e entrega da resposta pela IRQ18.

### Limites

Na revisão que introduziu o responder OS, ele era o único serviço PXI ARM7 disponível. As seções 11–13 documentam os responders CARD, RTC e PM adicionados depois. Ainda não há firmware ARM7 completo nem execução do fluxo total de desligamento/reboot de OS_ResetSystem; esta etapa apenas disponibiliza e valida a confirmação PXI exigida por esse fluxo.


## 11. Responder ARM7 do cartão Slot-1 (06/12/2026)

### Referência e comportamento de Platinum

O código original de Platinum consulta o estado do cartão por meio de CARD_IsPulledOut e espera operações de backup por CARD_TryWaitBackupAsync no loop principal. O NitroSDK identifica o canal de notificação do slot como PXI_FIFO_TAG_CARD = 14. No Eidos, o ARM7 registra o tag 14 e consome comandos sem gerar resposta enquanto o cartão permanece inserido; notificações de remoção/reset são eventos do dispositivo, não confirmações genéricas de cada comando.

### Implementação no Arkeon

- PXI_InitFifo instala um callback C/Rust próprio no endpoint ARM7 para o tag 14, além do responder OS no tag 12.
- O responder CARD consome mensagens sem enviar eco nem resposta artificial. Assim, um comando não é confundido com remoção do cartão ou reset de slot.
- A fixture C/Rust confirma a publicação do checker ARM7, a recepção do comando no tag 14 e a ausência de mensagem de retorno.

### Limites

Este incremento não implementa remoção física do cartão, a interface SPI AUXSPIDATA/identificação infravermelha, o protocolo de backup/salvamento no tag FS 11, nem a persistência da mídia. O callback tag 14 é somente a resposta mínima para a mídia fixa presente na sessão host; detecção e operações reais continuam pendentes.


## 12. Responder RTC ARM7 (06/12/2026)

### Contrato observado

O NitroSDK define o tag PXI RTC como 5 e comandos de leitura de data/hora como 0x10, 0x11 e 0x12. A resposta usa a mesma identificação do comando, com o resultado nos oito bits baixos. O código de Platinum chama RTC_Init e depois RTC_GetDateTimeAsync em InitRTC; a conclusão do callback depende dessa resposta e dos oito bytes compartilhados real_time_clock em OSSystemWork. O Eidos implementa o mesmo contrato com a hora civil do host.

### Implementação

- A sessão pode configurar um HostRtcClock com o offset UTC local fornecido pelo adaptador de plataforma; UTC não é presumido como horário local.
- PXI_InitFifo anuncia o callback ARM7 do tag 5 somente quando o relógio foi configurado antes da inicialização.
- Os comandos 0x10/0x11/0x12 gravam data/hora BCD no intervalo real_time_clock de OSSystemWork. Os comandos 0x13–0x19 e 0x23–0x29 também são atendidos; writes de data/hora são reconhecidos sem alterar o relógio host. Comandos desconhecidos retornam resultado 1.
- O teste C/Rust fixa 2024-02-29 23:05:09, envia READ_DATETIME pelo PXI, valida a resposta e confere os bytes compartilhados do DS.

### Limites

A plataforma ainda precisa configurar o offset UTC local na sessão antes de PXI_InitFifo; sem isso, o callback RTC não é anunciado. Alarmes e interrupções físicas RTC não são gerados, e alterações de data/hora solicitadas pelo jogo não modificam o relógio real do host.


## 13. Responder PM ARM7 (06/12/2026)

### Chamadas verificadas em Platinum

Na revisão fixa do código original, `src/main.c` usa PM_GetBackLight, PM_GoSleepMode, PM_ForceToPowerOff e PM_SetBackLight em NitroMain e HandleConsoleFold. `src/applications/poketch/backlight_toggle/main.c` consulta PM_GetBackLight. O Eidos usa o tag PXI 8 e documenta pacotes de até quatro palavras: bit 25 FIRST, bit 24 LAST; o comando ocupa bits 8–14 da primeira palavra e um parâmetro opcional de 16 bits segue na segunda palavra.

### Implementação no Arkeon

- O responder tag 8 reagrupa pacotes antes de executar os comandos, descarta pacote incompleto quando chega um novo FIRST e limita o buffer a quatro palavras.
- O utilitário 0x0F responde bateria (0), estado das duas telas (3), amplificador (6) e padrão LED (8). Os utilitários 4–9 alteram os bits de backlight; 1–3 alteram LED; 0x0E registra pedido de desligamento; 0x10 controla o amplificador e 0x12 o padrão LED.
- Comando 0x60 confirma preparação de suspensão. O comando 0x62 retorna 0x6200 seguido de 0x6300 para modelar o retorno do modo de suspensão ao host.
- A fixture C/Rust verifica o callback tag 8, um comando de uma palavra, um pedido de duas palavras para consultar backlight, e as duas respostas do ciclo de suspensão.

### Limites

O PM é um modelo de estado do console: backlight, LED, amplificador, bateria e pedido de desligamento. Ele não altera o brilho físico do monitor host, o volume real do sistema, a energia da máquina nem coloca o processo em suspensão real. O comportamento do hardware do PMIC, wake triggers físicos e estado de tampa/teclas continua sob responsabilidade de futuras integrações de entrada e plataforma.


## 14. Entrada DS por sessão host (06/12/2026)

### Sinais de hardware de referência

O NitroSDK separa KEYINPUT (0x04000130, bits A–L active-low) do espelho que o ARM7 publica em HW_BUTTON_XY_BUF (0x02FFFFA8): X, Y e DEBUG ocupam os bits 10, 11 e 13, também active-low, e o bit 15 indica tampa fechada. A amostra bruta do stylus ocupa HW_TOUCHPANEL_BUF (0x02FFFFAA): X nos bits 0–11, Y nos bits 12–23, contato no bit 24 e validade nos bits 25–26. O Eidos usa esse mesmo layout e publica os sinais no limite de frame.

### Implementação no Arkeon

- DsInputDevice é propriedade de cada GuestMemorySession; não há estado global compartilhado entre instâncias.
- O adaptador host define botões em máscara active-high, uma posição opcional do stylus e estado da tampa. Bits não suportados e coordenadas fora da tela 256×192 são rejeitados.
- publish_input_frame converte botões para os sinais active-low e atualiza o snapshot do frame. A leitura de 0x04000130, 0x02FFFFA8 e 0x02FFFFAA pela API GuestMemorySession retorna os valores publicados.
- A calibração de dois pontos segue o cálculo inteiro do Eidos e começa com o padrão (640,800) em (32,32) e (3328,3104) em (224,160). Com tampa fechada, a amostra do stylus é suprimida.
- Testes cobrem valores iniciais liberados, active-low, X/Y/DEBUG, tampa, layout ADC, leitura nos endereços DS e isolamento entre duas sessões.

### Limites

A entrada host já pode ser injetada e lida pelo modelo GuestMemorySession, mas o adaptador SDL/teclado/gamepad ainda não está conectado. publish_input_frame é explícito e ainda não equivale à execução da rotina real ARM7 de amostragem. O responder PXI do Touch Panel (tag 6) foi conectado posteriormente; a amostragem automática ainda precisa ser chamada pelo ciclo de frame do runtime.


## 15. Publicação de entrada no limite de frame (06/12/2026)

### Sincronização

A referência Eidos `sdk/input.c` executa `bw_input_frame` uma vez por frame antes da interrupção VBlank: aplica as entradas devidas, publica KEYINPUT e deixa o ARM7 atualizar XY e a amostragem automática de toque. O Arkeon preserva essa ordem usando o contador único de `GameRuntime::FrameClock`.

### Implementação

- `GuestMemorySession::ds_input_service` cria um handle clonável para o mesmo dispositivo que atende as leituras guest; ele pode ser instalado no `GameRuntime` sem copiar a memória nem criar estado global.
- `GameRuntime::publish_ds_input_frame(frame_number)` publica com o número de frame fornecido pelo FrameClock. O mesmo número é idempotente, evitando publicação dupla quando um fluxo controlado chama a publicação antes da lógica e outro hook chega ao VBlank depois.
- O `FrameDriver` publica antes de `FrameCallbacks::step`, de modo que a lógica do frame já leia KEYINPUT/buffers atualizados.
- `signal_vblank_after_render` publica depois de avançar o contador e antes do commit/render/entrega de IRQ. `prepare_vblank_after_render` publica o próximo frame antes de confirmar o commit e levantar IF no halt hook do boot real.

### Limites

A conexão entre o dispositivo por sessão e o contador de frame está pronta, mas a plataforma ainda precisa alimentar `GuestMemorySession::set_input_state` com teclado/gamepad/mouse. Não há ainda mapeamento SDL nem composição de múltiplas fontes. O responder Touch Panel PXI tag 6 foi integrado; a rotina `advance_frame` do dispositivo ainda não está ligada ao ciclo de frame do runtime, portanto a amostragem automática e suas notificações continuam pendentes.


## 16. Responder Touch Panel PXI ARM7 (07/12/2026)

### Integração na sessão

- `TouchPanelArm7Device` e `DsInputDevice` pertencem à mesma `GuestMemorySession`. O serviço PXI recebe handles `Arc<Mutex<_>>` para ambos, sem criar estado global entre sessões.
- `PXI_InitFifo` registra o responder no tag 6 (Touch Panel) junto aos responders OS, PM, CARD e RTC.
- O callback ARM7 encaminha as palavras para o parser de pacotes do Touch Panel. Quando um comando completo produz resposta, ela é enviada de volta pela FIFO ARM7→ARM9 com o mesmo tag.
- O comando `TP_SAMPLING` executa a leitura ADC da entrada pendente e atualiza o snapshot compartilhado, que também alimenta a leitura guest de `HW_TOUCHPANEL_BUF`.
- Teste de integração C/Rust exercita `PXI_InitFifo`, readiness do tag 6, envio ARM9→ARM7, amostragem ADC e resposta ARM7→ARM9.

### Limites na revisão desta etapa

A integração inicial cobria amostragem sob demanda e resposta PXI. A ligação da amostragem automática ao ciclo de frames foi concluída na seção 17. A origem de entrada host ainda não recebe eventos de SDL, teclado, gamepad ou mouse. Isso não representa firmware ARM7 completo nem um boot de Platinum.


## 17. Amostragem automática do Touch Panel no FrameClock (07/12/2026)

### Referência funcional consultada

A revisão atual consultada de `Project-Holon/eidos/main` foi `19ba700de30ceeedaa20c7fbd4c0a69a1839c8b4` (commit de 06/12/2026 às 23:01:36 UTC). Foram verificados `docs/input.md`, `sdk/input.c` e `sdk/arm7/tp.c`.

O fluxo observado é: a camada host fornece a entrada; `bw_input_frame` mescla e publica os sinais físicos; em seguida `bw_arm7_tp_frame` realiza até quatro amostras automáticas e envia as notificações command `0x10` pela tag PXI 6, antes de o frame avançar e o VBlank ser entregue. Quando a FIFO ARM9 está cheia, a amostra ainda atualiza o buffer, mas a notificação é descartada. O Eidos também mantém o stylus como uma fonte host independente, mapeada pela janela para as coordenadas do painel.

A adaptação de Platinum segue o mesmo resultado de hardware e a mesma fronteira temporal, mas usa os tipos Rust e o transporte de sessão próprios do Arkeon. Não foi copiado código do Eidos.

### Implementação integrada

- `PxiReceiveService::advance_touch_panel_frame` chama `TouchPanelArm7Device::advance_frame` com o número fornecido pelo FrameClock e usa o mesmo `DsInputDevice` da sessão.
- Cada notificação automática é empacotada com a tag 6 e enviada pelo endpoint ARM7. O transporte solicita IRQ18 quando a FIFO ARM9 aceita a palavra; callbacks continuam sendo executados somente pelo dispatcher de recepção.
- `GameRuntime::publish_ds_input_frame` avança o Touch Panel antes de publicar KEYINPUT e o snapshot compartilhado. O caminho é comum ao `FrameDriver`, ao VBlank controlado pelo host e ao halt hook usado pelo boot nativo.
- A repetição do mesmo número de frame não amostra nem notifica novamente. O runtime expõe um contador cumulativo para notificações não enfileiradas, incluindo FIFO cheia ou endpoint indisponível.
- O teste de regressão habilita AUTO_ON com frequência 2, verifica que a amostra já está visível durante a lógica do jogo, recebe duas notificações PXI no ARM9 e confirma que a publicação repetida do frame não duplica notificações.

### Limites

A integração executa as conversões no limite do frame e entrega as notificações por PXI; não simula temporização analógica exata por linha LCD. A amostragem depende de um estado de stylus que o adaptador host deve fornecer. O adaptador SDL/teclado/gamepad/mouse ainda não está conectado, e não há ainda execução do firmware ARM7 original. Este avanço não declara boot real de Platinum.


## 18. Entrada pública PXI_Init no contrato C (07/12/2026)

### Referência e comportamento esperado

A referência de comportamento do Eidos foi atualizada para `Project-Holon/eidos/main` em `0c81629e7cc720aa484e047ae3275cbe0351fdd0` (07/12/2026). A divisão de responsabilidade em `sdk/pxi.c` mantém a chamada pública `PXI_Init` como parte simples da API compatível e concentra no shim host a coordenação de `PXI_InitFifo` com o peer ARM7. O Arkeon preserva essa fronteira sem transportar o código do Eidos.

O NitroSDK fixado para Platinum confirma em `libraries/pxi/src/pxi_init.c` que `PXI_Init(void)` chama `PXI_InitFifo(void)`. A função também pode incluir uma verificação de middleware em builds não finais; essa integração de middleware não é substituída por um falso sucesso no runtime host.

### Implementação do Arkeon

- `arkeon-engine::pxi_ffi` exporta agora o símbolo C `PXI_Init`, com assinatura void e sem parâmetros, delegando à implementação session-aware `PXI_InitFifo`.
- A lógica de handshake, configuração de FIFO, registro do handler IRQ18 e responders permanece em `PXI_InitFifo`; não foi duplicada na entrada de alto nível.
- A fixture C passa a chamar `PXI_Init` no teste de integração e mantém uma segunda chamada C direta a `PXI_InitFifo`, cobrindo as duas entradas e a semântica one-shot.
- Como a assinatura Nitro não retorna status, uma chamada sem binding ativo ou com endpoint diferente de ARM9 incrementa `pxi_init_binding_failure_count`. O host pode inspecionar o diagnóstico e bloquear a continuação do bootstrap; a chamada não cria nem seleciona uma sessão implicitamente.

### Limites

O incremento fecha a entrada C `PXI_Init`, mas ainda não conecta o símbolo ao `OS_Init` original compilado, nem executa `InitSystem` ou `NitroMain`. O binding explícito precisa envolver a closure de código nativo e permanecer ativo até que o dispatcher deixe de poder entregar callbacks PXI. O contador é um diagnóstico do host, não um status Nitro nem prova de boot.

### Validação exigida

A fixture C/Rust deve confirmar: chamada pública `PXI_Init` → `PXI_InitFifo`, inicialização one-shot, manutenção dos callbacks registrados após a segunda chamada e diagnóstico de invocação sem sessão. A CI Linux/Windows e a compilação cruzada Android arm64 continuam obrigatórias; nenhuma dessas provas equivale a execução física em Android ou a uma partida jogável.


## 19. Prefixo de OS_Init ligado à sessão (07/12/2026)

### Contrato de ordem

A revisão fixada do NitroSDK em `subprojects/NitroSDK.wrap` contém, em `libraries/os/src/os_init.c`, a sequência ARM9: `OS_InitArena`, `PXI_Init`, `OS_InitLock`, `OS_InitArenaEx`, `OS_InitIrqTable`, `OS_SetIrqStackChecker`, `OS_InitException`, `MI_Init`, `OS_InitVAlarm`, inicialização de VRAM, threads e serviços de cartão/energia, terminando na espera por VCount 0. As condicionais de compilação do SDK continuam aplicáveis. Essa ordem é a referência para o bootstrap Platinum, não a ordem de conveniência do host.

A documentação de boot/runtime do Eidos na revisão `0c81629e7cc720aa484e047ae3275cbe0351fdd0` separa o código original que só calcula ou acessa memória/registradores dos shims host que precisam substituir CPU, ARM7, DMA ou cartridge. O Arkeon adota essa separação como princípio organizacional, sem reutilizar código, assets ou pipeline do Eidos.

### Implementação nesta etapa

- `GuestMemorySession::with_pxi_c_api` instala o binding TLS da sessão apenas durante uma closure C síncrona e restaura o binding anterior ao retornar ou desenrolar um panic. Isso reduz o risco de chamadas PXI acidentais para a sessão errada.
- `PxiReceiveService::is_endpoint_initialized` permite consultar o estado real dos endpoints ARM9/ARM7 da sessão, sem usar um contador global como substituto de estado local.
- `initialize_platinum_os_init_foundation` agora executa o prefixo `OS_InitArena → PXI_Init → OS_InitLock`. Antes de permitir o handshake de locks, exige os dois endpoints inicializados e os dois nibbles IPCSYNC em zero.
- A fixture C/Rust testa a inicialização através da API C dentro do escopo e confirma que os endpoints e callbacks permanecem associados à sessão após a remoção do binding temporário.

### Limites deliberados

Isto fecha somente o prefixo host de três operações. Não é a função original `OS_Init` compilada, não executa `OS_InitArenaEx`, IRQ table, stack checker, exceções, MI, VAlarm, VRAM, threads, reset, cartão, power management nem `OSi_WaitVCount0`. Também não inicia `InitSystem` ou `NitroMain`.

A closure curta é apropriada para a chamada de inicialização. Quando o código C original for executado por vários frames e puder chamar PXI ou receber IRQs, o runner deverá manter `bind_pxi_c_api` vivo durante toda a execução e o despacho correspondente; a API curta não substitui esse binding de runtime.


## 20. OS_InitArenaEx e OS_InitIrqTable após OS_InitLock (07/12/2026)

Na sequência ARM9 de `libraries/os/src/os_init.c` do NitroSDK fixado, `OS_InitArenaEx` e `OS_InitIrqTable` vêm imediatamente após `OS_InitLock`. A implementação host passa a executar as duas chamadas nessa ordem.

- `OS_InitArenaEx` mantém a MainEx desabilitada no perfil SDK_4M de Platinum, conforme o serviço de arena próprio do Arkeon.
- `OS_InitIrqTable` prepara a infraestrutura de espera IRQ host e, conforme a implementação ARM9 do NitroSDK, não apaga a tabela `OS_IRQTable`.
- O bootstrap consulta `OS_GetIrqFunction(OS_IE_FIFO_RECV)` após as duas chamadas e falha fechado caso o handler IRQ18 instalado por PXI não esteja presente.
- `PlatinumOsInitFoundationReport` informa a conclusão das etapas ArenaEx/IRQ e a retenção do handler PXI.

Limites: `OS_SetIrqStackChecker`, `OS_InitException`, `MI_Init`, `OS_InitVAlarm`, VRAM, threads, reset/cartão/energia e `OSi_WaitVCount0` ainda não estão conectados ao fluxo original. O helper continua sendo uma composição host parcial, não o `OS_Init` nativo completo.

# Integração das unidades originais de entrada Platinum

**Estado:** `src/system.c` é compilado no host pelo wrapper `crates/pokeplatinum/src/system_upstream.c`; o runner `run_platinum_init_system` chama o `InitSystem` original dentro da sessão guest. A chamada original `OS_Init` é atendida pelo orquestrador C ABI em `platinum_boot_ffi`, que encadeia a fundação de arenas/PXI/locks/IRQ/exceções, MI, VAlarm, VRAM-exclusive, launcher/idle, reset, CTRDG, CARD e PM, registrando falhas em vez de declarar sucesso parcial. Em seguida, o runner continua por FX/GX, tick, heaps, task managers e NitroFS, e `run_platinum_post_init` chama `InitVRAM` e `InitKeypadAndTouchpad` originais. O diagnóstico `--run-init-system` também consulta PM, executa a inicialização original do estado de cena e chama `InitRTC`. Desde 10/12/2026 o `GameRuntime` é o proprietário persistente desse boot: ele retém a sessão ARM9 e o NitroFS (com leitor próprio), executa as rotinas por `run_platinum_init_system` e reabre as bindings por `with_platinum_system_bindings` até `Stopped` (ver `NATIVE_BOOTSTRAP_AUDIT.md`, 18.53). Já `src/main.c` continua apenas no preflight: `NitroMain` ainda não está compilado, ligado ou executado.

## Referências fixadas

- Pokémon Platinum: `pret/pokeplatinum` em `79f40c44924565dc1e88a498db9728f633dabe01`.
- Eidos como referência arquitetural: `Project-Holon/eidos` HEAD `e997721357ff9ec634cbc370f48262f01c686c40`, consultado em 07/12/2026.
- Política de referência/reimplementação: `docs/EIDOS_REFERENCE_POLICY.md`.
- Proveniência do código autorizado: `docs/UPSTREAM_ATTRIBUTION.md`.

Fontes de Platinum:

- `src/main.c` — `NitroMain`, fila inicial de aplicações, laço principal e espera de VBlank.
- `src/system.c` — `InitSystem`, `InitVRAM`, inicialização de task managers, IRQ/VBlank, NitroFS e estado global.
- `include/main.h` e `include/system.h` — contratos de entrada e estrutura `System`.

## Ordem real observada nas fontes

`NitroMain` inicia por `InitSystem()`, `InitVRAM()` e `InitKeypadAndTouchpad()`. Em seguida prepara estado de sistema e fontes, chama `SaveData_Init()`, inicia áudio e timer, escolhe a aplicação inicial conforme o estado do save/reset, inicializa RNG e estado global e entra no laço original. Esse laço processa entrada, aplicação e tarefas; espera VBlank por `OS_WaitIrq`; e depois atualiza callbacks, áudio e tarefas post-VBlank.

`InitSystem` começa com `OS_Init()`, depois FX/GX, tick e heaps, cria os quatro task managers originais (main, VBlank, post-VBlank e print), configura display/IRQ, ativa VBlank, executa `FS_Init(1)` e carrega a tabela de filesystem. A ordem não deve ser substituída por um segundo loop de jogo do host.

## Mudanças desta etapa

`scripts/sync_pokeplatinum.sh` agora solicita `src/main.c` e `src/system.c` e exige os dois arquivos, além de `include/main.h` e `include/system.h`. `crates/pokeplatinum/build.rs` passa a monitorar os quatro caminhos como entradas obrigatórias do upstream.

O checkout esparso e o preflight continuam exigindo `src/main.c`, `src/system.c`, `include/main.h` e `include/system.h`. Diferentemente da etapa inicial de inventário, `system.c` agora entra no build host por `system_upstream.c`, e `run_platinum_init_system` chama seu símbolo original `InitSystem` com os bindings de memória guest e NitroFS ativos. Os testes de ABI verificam o prefixo `System` que mantém os quatro task managers. As rotinas `InitVRAM` e `InitKeypadAndTouchpad` também são chamadas pelo estágio pós-init.

O preflight de `crates/pokeplatinum/build.rs` extrai os corpos de `NitroMain` e `InitSystem` e verifica a presença e a ordem de chamadas centrais. Essa auditoria protege a sequência upstream, mas não substitui testes de execução. **Somente `InitSystem` e as rotinas pós-init citadas estão no caminho de diagnóstico atual; `NitroMain` ainda não é compilado, ligado ou executado.** O comando termina após a inicialização de RTC e do estado de cena; não chega a `InitApplication`, `SaveData_Init`, overlays, tela de título ou loop de frames.

## Bloqueios para compilação e execução

1. Acessos de C a endereços DS precisam chegar ao backing correto do processo host. A resolução de ponteiros de RAM comum já começou em `GuestMemoryMap`/`GuestMemorySession`; os serviços MMIO/VRAM/Palette/OAM/entrada/PXI permanecem separados e não podem ser expostos como RAM.
2. O tradutor de endereços precisa ser implementação própria e auditável do Arkeon. Deve reescrever somente casts de ponteiro e expressões cuja semântica de endereço DS esteja comprovada. Literais usados em máscaras, comparações, argumentos inteiros, assembly, ponteiros de função e inicializadores estáticos exigem tratamento distinto ou relatório de resíduos.
3. O orquestrador host de `OS_Init` já encadeia os serviços disponíveis e falha de forma explícita; ainda precisa de validação com uma ROM local em uma sessão de jogo persistente. `OSi_WaitVCount0` permanece sem espera até o produtor de VBlank do loop persistente existir.
4. O `GameRuntime` já mantém `PlatinumArm9GuestSession`, NitroFS, heaps, `System` e task managers vivos depois do InitSystem e só os libera após `Stopped`. `GameRuntime::reset_platinum_machine` devolve heaps, `gSystem`, IRQ, tick, alarmes e RTC ao power-on depois de `Stopped` (18.54). Falta o aplicativo interativo manter esse runtime durante o loop da janela.
5. `NitroMain` também depende de SaveData, fontes, áudio, ApplicationManager, overlays e um produtor/dispatcher de VBlank/IRQ real. `src/main.c` ainda não está compilado, ligado ou executado.

## Próxima sequência

- ~~Promover o caminho de diagnóstico para um proprietário persistente no `GameRuntime`~~ — feito em 10/12/2026 (18.53). Reset de máquina feito em 10/12/2026 (18.54). Pendente: usar o mesmo runtime no host de janela e ligar o soft reset `OS_ResetSystem`.
- Ligar o produtor de frames/VBlank/IRQ ao loop de janela/apresentação e validar `OS_WaitIrq` sem criar um segundo loop de gameplay no host.
- Concluir a inicialização real de SaveData para imagem vazia, válida e corrompida, executando os inicializadores originais da SaveTable e verificando persistência/recovery.
- Inventariar e compilar os callsites mínimos de fontes, ApplicationManager e overlays requeridos pela aplicação inicial; manter as APIs não usadas fora do caminho crítico.
- Só então compilar e executar `NitroMain` até a tela de título e o primeiro frame produzido pelo estado e recursos reais de Platinum.

ROM, firmware, saves e dados extraídos permanecem fora de Git, CI, artefatos e releases.

## Inventário de chamadas diretas nas unidades

O inventário abaixo foi extraído dos corpos completos de `src/system.c` e `src/main.c` da revisão fixada. Ele registra chamadas diretas observadas, não declara que todas já estejam no caminho mínimo do primeiro frame nem que suas implementações estejam ligadas ao Arkeon.

### `system.c`

- **Boot OS/GX:** `OS_Init`, `FX_Init`, `GX_SetPower`, `GX_Init`, `OS_InitTick`.
- **Arenas/heaps/task managers:** `OS_GetLowEntropyData`, `MATH_CalcMD5`, `Heap_InitSystem`, `OS_AllocFromMainArenaLo`, `SysTaskManager_GetRequiredSize`, `SysTaskManager_Init`, `SysTaskManager_ExecuteTasks`.
- **IRQ/VBlank/HBlank:** `OS_SetIrqCheckFlag`, `OS_SetIrqFunction`, `OS_GetIrqMask`, `OS_SetIrqMask`, `OS_EnableIrqMask`, `OS_DisableIrqMask`, `OS_EnableIrq`, `OS_DisableIrq`, `GX_HBlankIntr`, `GX_VBlankIntr`, `MI_WaitDma`.
- **NitroFS e cartão:** `FS_Init`, `FS_GetTableSize`, `FS_LoadTable`, `FS_InitFile`, `FS_OpenFile`, `FS_GetLength`, `FS_ReadFile`, `FS_CloseFile`, `CARD_SetCacheFlushThreshold`.
- **VRAM e memória:** `GX_SetBankForLCDC`, `GX_DisableBankForLCDC`, `MI_CpuClearFast`, `MI_CpuFillFast`.
- **Input/touch:** `TP_Init`, `TP_GetUserInfo`, `TP_SetCalibrateParam`, `TP_RequestRawSampling`, `TP_GetLatestRawPointInAuto`, `TP_GetCalibratedPoint`, `PAD_DetectFold`, `PAD_Read`.
- **Outros serviços do módulo:** funções de leitura de arquivo para heap/buffer, canário de heap e locks de reset/sleep.

### `main.c`

- **Save e áudio:** `SaveData_Init`, `SaveData_GetChatotCry`, `SaveData_GetOptions`, `SaveData_BackupExists`, `SaveData_SaveStateCancel`, `SoundSystem_Init`, `SoundSystem_Tick`, `Timer_Start`.
- **Aplicações e overlays:** `ApplicationManager_New`, `ApplicationManager_Exec`, `ApplicationManager_Free`, `Overlay_LoadByID`, `Overlay_UnloadByID`, `EnqueueApplication`.
- **Loop e temporização:** `CommSys_Update`, `SysTaskManager_ExecuteTasks`, `OS_WaitIrq`, `UpdateRTC`, `PlayTime_IncrementTimer`, `BrightnessController_Update`, `ExecScreenFade`.
- **RTC, RNG e sistema:** `InitRTC`, `GetCurrentDateTime`, `InitRNG`, `MTRNG_SetSeed`, `LCRNG_SetSeed`.
- **Comunicação, reset e energia:** `CommManager_CheckResetFinished`, `CommManager_GetResetType`, `CommManager_ExitOrReset`, `CommManager_IsConnectedToWifi`, `CARD_TryWaitBackupAsync`, `OS_GetResetParameter`, `OS_ResetSystem`, `PM_GetBackLight`, `PM_SetBackLight`, `PM_GoSleepMode`, `PM_ForceToPowerOff`, `CTRDG_IsPulledOut`, `BeforeSleep`, `AfterSleep`, `PAD_DetectFold`.
- **Outras dependências do fluxo inicial:** fontes, texto, comunicação, erro de rede, brilho e managers de jogo.

### Como usar este inventário

1. Separar chamadas executadas antes do primeiro VBlank, chamadas do laço normal e chamadas de caminhos condicionais (reset, sleep, Wi-Fi, erro).
2. Para cada símbolo, identificar a declaração/ABI de Platinum, o serviço correspondente já implementado no Arkeon, a região de memória tocada e as dependências transitivas.
3. Compilar `system.c` primeiro com a configuração de warnings estritos; não exportar um símbolo C até que a implementação real esteja ligada.
4. Ligar `NitroMain` somente quando o conjunto mínimo da inicialização, SaveData, input, áudio, aplicações/overlays e espera IRQ estiver coerente na mesma sessão.
5. Manter uma lista explícita de dependências ainda ausentes; nenhum caminho de execução deve cair em um stub que reporte sucesso sem executar o serviço.

## Ponte C de memória adicionada ao shim (07/12/2026)

O shim Nitro agora inclui `<arkeon/ds_address.h>`, que declara `Arkeon_DsPtr` com endereço guest, tamanho do objeto/acesso e alinhamento requeridos. `crates/engine/src/ds_address_ffi.rs` implementa o símbolo ligado por guarda TLS à sessão ARM9/ARM7. O resolvedor já tem caminhos específicos para RAM comum, palette/OAM do ARM9 e páginas VRAM contíguas; registradores MMIO e outras áreas de dispositivo continuam fora dele.

O novo contrato é uma pré-condição para compilar as unidades de Platinum após a tradução auditada dos casts de endereço. Não é ainda essa tradução: nenhuma unidade original recebeu reescrita automática nesta etapa, e a simples declaração no header não torna um cast literal seguro. O preflight ainda exige `src/main.c`, `src/system.c`, `include/main.h` e `include/system.h`; o build atual não declara que esses arquivos foram compilados, ligados ou executados.

A fixture C de `arkeon-ffi-probe` valida escrita na mesma sessão. A CI do commit desta atualização gráfica/de shim ainda está em execução; somente o commit com todos os jobs verdes pode ser tratado como validado. Depois da validação, o próximo trabalho deve ser a tradução sistemática e auditável dos callsites de ponteiro usados pelas unidades do boot, seguida do inventário e da implementação dos símbolos reais de `system.c`. Não avançar para `NitroMain` enquanto o contrato de ponteiros persistentes, MMIO e run-token não estiver fechado.

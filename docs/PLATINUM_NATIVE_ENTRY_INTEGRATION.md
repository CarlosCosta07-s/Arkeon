# Integração das unidades originais de entrada Platinum

**Estado:** `src/system.c` é compilado no host pelo wrapper `crates/pokeplatinum/src/system_upstream.c`; o runner `run_platinum_init_system` chama o `InitSystem` original dentro da sessão guest. A chamada original `OS_Init` é atendida pelo orquestrador C ABI em `platinum_boot_ffi`, que encadeia a fundação de arenas/PXI/locks/IRQ/exceções, MI, VAlarm, VRAM-exclusive, launcher/idle, reset, CTRDG, CARD e PM, registrando falhas em vez de declarar sucesso parcial. Em seguida, o runner continua por FX/GX, tick, heaps, task managers e NitroFS, e `run_platinum_post_init` chama `InitVRAM` e `InitKeypadAndTouchpad` originais. O diagnóstico `--run-init-system` também consulta PM, executa a inicialização original do estado de cena e chama `InitRTC`. Desde 10/12/2026 o `GameRuntime` é o proprietário persistente desse boot: ele retém a sessão ARM9 e o NitroFS (com leitor próprio), executa as rotinas por `run_platinum_init_system` e reabre as bindings por `with_platinum_system_bindings` até `Stopped` (ver `NATIVE_BOOTSTRAP_AUDIT.md`, 18.53).

**Nova etapa:** `src/main.c` da revisão Platinum fixada agora é compilado como objeto C11 hospedeiro por `crates/pokeplatinum/src/main_upstream.c` e incluído no arquivo estático da crate. O wrapper exporta `NitroMain`, renomeia internamente a função original para executar a limpeza de BSS equivalente ao `crt0` antes de entrar nela, e mantém o corpo original intacto. Os contratos extras em `main_upstream_abi.h`, `nnsys.h` e nos shims Nitro são declarativos; não implementam serviços. **O objeto não é chamado pelo aplicativo: NitroMain não está ligado ao caminho de execução, não foi executado e não inicia uma partida.**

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

O preflight de `crates/pokeplatinum/build.rs` continua verificando a presença e a ordem das chamadas centrais nos corpos de `NitroMain` e `InitSystem`. Agora, além dessa auditoria textual, `main.c` é compilado para o host como membro do arquivo estático `arkeon-pokeplatinum`. A compilação passou na CI #48610411051 em Linux e Windows, junto dos testes completos; SDL3/OpenGL também passou. Essa evidência confirma compilabilidade da unidade, não sua closure de link nem sua execução.

**Limite atual:** nenhum caminho ativo chama `NitroMain`. O objeto ainda não foi integrado ao executável da aplicação, não foi executado com uma ROM local e não alcançou `InitApplication`, `SaveData_Init`, ApplicationManager, overlays, título ou frames. Os shims novos expõem apenas as declarações necessárias para compilar; serviços sem implementação real continuam pendentes e não são tratados como sucesso.

## Bloqueios para compilação e execução

1. O objeto `main_upstream.o` precisa de um inventário reproduzível dos símbolos indefinidos e da closure transitiva ainda ausente; a compilação do objeto, por si só, não prova que o host consiga ligá-lo.
2. Acessos de C a endereços DS precisam chegar ao backing correto do processo host. A resolução de ponteiros de RAM comum já começou em `GuestMemoryMap`/`GuestMemorySession`; serviços MMIO/VRAM/Palette/OAM/entrada/PXI permanecem separados e não podem ser expostos como RAM.
3. O orquestrador host de `OS_Init` já encadeia os serviços disponíveis e falha de forma explícita; ainda precisa de validação com uma ROM local numa sessão de jogo persistente. `OSi_WaitVCount0` permanece sem espera até o produtor de VBlank do loop persistente existir.
4. O `GameRuntime` mantém `PlatinumArm9GuestSession`, NitroFS, heaps, `System` e task managers vivos após InitSystem; `reset_platinum_machine` devolve os estados globais ao power-on depois de `Stopped` (18.54). Falta o aplicativo interativo manter esse runtime durante o loop da janela e parar todas as threads antes do reset.
5. Para executar o entrypoint original ainda é necessário integrar, na mesma sessão, SaveData_Init, fontes, áudio, ApplicationManager, overlays, OS_WaitIrq e produtor/dispatcher VBlank/IRQ real.

## Próxima sequência

- ~~Promover o caminho de diagnóstico para um proprietário persistente no `GameRuntime`~~ — feito em 10/12/2026 (18.53); reset de máquina feito em 18.54.
- Mapear os símbolos indefinidos de `main_upstream.o`, separar os que já são definidos por outros objetos Arkeon dos serviços realmente externos e resolver a closure mínima com implementações reais.
- Conectar o `GameRuntime` persistente ao host de janela; ligar o produtor/dispatcher VBlank/IRQ e o scheduler Nitro ao ciclo de halt/`OS_WaitIrq` sem criar um segundo loop de gameplay.
- Concluir SaveData_Init para save vazio/válido/corrompido, SaveTable_Clear e os 38 inicializadores, depois integrar fontes, ApplicationManager e overlays exigidos pela aplicação inicial.
- Só depois ligar e executar o `NitroMain` original até a tela de título e o primeiro frame real.
- Carregamento de NARC (`narc.c` original + `FS_SeekFile`) feito em 10/12/2026 (18.61). Fontes (`Fonts_Init`/`Font_InitManager`, `font_manager.c`, `charcode.c`) feitas em 10/12/2026 (18.62); pendentes no mesmo bloco: `render_text.c`, `string_gf.c` e paletas de texto.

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

## Auditoria reproduzível da closure de NitroMain (11/12/2026)

A CI do PR [#1](https://github.com/CarlosCosta07-s/Arkeon/pull/1), execução [48691951768](https://github.com/CarlosCosta07-s/Arkeon/actions/runs/48691951768), executou `scripts/audit_nitromain_symbols.sh` depois da compilação do objeto `main_upstream.o`. Nesta revisão, o inventário separa referências presentes no objeto das funções realmente alcançáveis pelas relocações diretas a partir de `NitroMain`.

### Resultado medido

| Medida | Resultado |
|---|---:|
| Referências indefinidas diretas em `main_upstream.o` | 65 |
| Resolvidas por outros membros de `arkeon-pokeplatinum` | 19 |
| Externas à biblioteca Platinum | 46 |
| Símbolos encontrados como exports em outros crates do workspace | 6 |
| Símbolos sem definição encontrada nos arquivos estáticos/rlibs do workspace | 40 |
| Funções internas alcançáveis no primeiro objeto | 13 |
| Referências externas alcançáveis por relocações diretas | 64 |
| Referências alcançáveis sem definição encontrada no workspace | 39 |

Os seis exports do workspace encontrados pelo relatório são `CARD_TryWaitBackupAsync`, `OS_WaitIrq`, `PAD_DetectFold`, `PM_GetBackLight`, `SysTaskManager_ExecuteTasks` e `Timer_Start`. A presença de um nome no arquivo estático/rlib é somente uma correspondência de símbolo: antes de ligar o entrypoint, ainda é necessário verificar assinatura, ABI, ownership e se o binding aponta para a mesma sessão `GameRuntime`.

### Referências alcançáveis ainda sem definição

O primeiro grafo de relocações aponta estes símbolos como pendentes:

- **SaveData:** `SaveData_Init`, `SaveData_Ptr`, `SaveData_BackupExists`, `SaveData_GetChatotCry`, `SaveData_GetOptions` e `SaveData_SaveStateCancel`.
- **Aplicações e overlays:** `Overlay_LoadByID`, `Overlay_UnloadByID`, `gOpeningCutsceneAppTemplate`, `SDK_OVERLAY_game_opening_ID` e `SDK_OVERLAY_game_start_ID`.
- **Áudio:** `SoundSystem_Init` e `SoundSystem_Tick`.
- **Frame, comunicação e transições:** `CommSys_Update`, `CommManager_CheckResetFinished`, `CommManager_ExitOrReset`, `CommManager_GetResetType`, `CommManager_IsConnectedToWifi`, `CommSys_Update`, `BrightnessController_ResetAllControllers`, `BrightnessController_Update`, `ExecScreenFade`, `SetScreenColorBrightness`, `PlayTime_FlagNotStarted` e `PlayTime_IncrementTimer`.
- **Cartucho, energia e reinicialização:** `CARD_IsPulledOut`, `CTRDG_IsPulledOut`, `PM_ForceToPowerOff`, `PM_GoSleepMode`, `PM_SetBackLight`, `OS_GetResetParameter` e `OS_ResetSystem`.
- **Fluxos de erro e helpers externos:** `AfterSleep`, `BeforeSleep`, `NetworkError_DisplayNetworkError`, `sub_02038FFC`, `sub_02039A64` e `sub_0209A74C`.

O relatório também encontra símbolos de runtime C, como `abort` e `__stack_chk_fail`, que precisam ser resolvidos pela configuração de link do host. A lista acima é a closure de primeiro objeto: não segue callbacks indiretos, tabelas de funções externas nem dependências transitivas dos objetos chamados. Portanto, 39 é um limite inferior medido para a closure ausente, não o total final de símbolos necessários.

### Consequências para a próxima implementação

1. **SaveData primeiro:** conectar a estrutura C original a uma sessão de backup/save real. A SaveTable tem 38 tamanhos medidos, mas somente 27 inicializadores foram isolados com dependências e comportamento testados. Os 11 restantes não devem ser declarados seguros por meio de stubs: alguns atualizam checksums, dependem do singleton `SaveData_Ptr`, DWC ou carregamento de texto.
2. **Overlay depois:** a resolução de IDs, catálogo de fontes e staging de imagem/BSS já existem no Rust, mas isso não equivale a `Overlay_LoadByID` funcional. Ainda faltam a ponte C, a residência vinculada à sessão persistente e a ligação das unidades de código nativas necessárias aos templates de aplicação.
3. **Áudio e frame:** integrar `SoundSystem_Init/Tick` ao runtime SDAT/SSEQ e ligar as transições de brilho/comunicação ao frame producer/consumer real. Não executar um segundo loop paralelo ao loop original de Platinum.
4. **Somente então ativar NitroMain:** a declaração de `OS_ResetSystem(s32)` adicionada ao shim resolve o contrato de compilação C, mas não implementa reinicialização no host. `NitroMain` continua compilado dentro do arquivo estático e ainda não é chamado pelo aplicativo.

### Validação da plataforma

Na execução 48691951768, Linux, Windows e SDL3/OpenGL concluíram com sucesso os testes, Clippy, probes de ABI e a compilação do host. O job Android arm64 ainda estava executando a compilação da biblioteca nativa no momento deste registro; o APK de diagnóstico não representa uma versão jogável de Platinum.

**Estado declarado:** `NitroMain` compilável como objeto host; closure de link incompleta; execução real ainda não iniciada. Nenhum dos números deste relatório é uma afirmação de que o jogo já abriu.

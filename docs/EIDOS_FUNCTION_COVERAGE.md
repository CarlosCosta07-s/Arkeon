# Auditoria de cobertura funcional: Eidos → Arkeon → Pokémon Platinum

**Data da auditoria:** 17/12/2026  
**Arkeon:** `main`, HEAD `7815a1f793ca5421167c215522b62edcea13a53051d331574f63efde1d6f57e6`  
**Eidos vendorizado:** revisão registrada em `third_party/eidos/THIRD_PARTY_NOTICES.md`, `279f67100a5cc5f2bccd255cd6f02e6a8a8ac4ce`  
**Eidos atual consultado:** `main`, `c2624cf264163c4746adf4f370f443485cc692a9`  
**Pokémon Platinum fixado no Arkeon:** `79f40c44924565dc1e88a498db9728f633dabe01`  
**pret atual consultado:** `main`, `016c9ff9eccc6ba438c44bc84b89d6f7520abf79`

> Esta auditoria separa quatro estados que não podem ser confundidos: arquivo presente no repositório, fonte incluída no build, integração por bridge/ABI e execução comprovada pelo loop original de Platinum. Os testes sintéticos e as auditorias de símbolos são evidências úteis, mas não equivalem a executar o jogo.

## 1. Resultado executivo

A estratégia proposta já está parcialmente executada. O Arkeon contém o núcleo genérico C do Eidos para 2D, 3D, áudio e frame; os fontes selecionados são compilados pelo crate `arkeon-eidos-native`. O que falta não é importar outro renderer inteiro. O bloqueio principal é fechar os serviços NitroSDK e o ciclo de vida necessários para que o `NitroMain` original de Platinum execute de forma persistente, carregue a aplicação inicial e entregue frames reais ao host.

A comparação de árvores encontrou:

- `engine/g2d`: **12/12 arquivos** do upstream presentes no Arkeon.
- `engine/g3d`: **9/9 presentes**.
- `engine/audio`: **7/7 presentes**.
- `engine/frame`: **4/4 presentes**.
- `engine/platform`: **41/50 presentes**; nove arquivos não foram importados.
- `sdk/`: o Eidos possui **447 arquivos**; o Arkeon não copiou implementações C desse diretório para `third_party/eidos/sdk`. Sete headers selecionados estão vendorizados, e primitivas MI/MTX escolhidas já foram integradas separadamente em `arkeon-ds-sdk-compat`.
- `tools/`: o Eidos possui 92 arquivos; o Arkeon mantém somente `fetch_shadertools.py` e `shaders.py` dessa área.

O conjunto de código e ferramentas presente em `third_party/eidos` contém 82 arquivos upstream, além de licença, avisos e documentação local. Presença não significa compilação: a lista de fontes de `crates/eidos-native/build.rs` compila 23 unidades C, e não compila os backends de plataforma do Eidos.

## 2. Matriz dos módulos nativos do Eidos

| Área | Arquivos upstream | Vendorizados | Compilados em `arkeon-eidos-native` | Integração Arkeon observada | Estado real |
|---|---:|---:|---:|---|---|
| `engine/g2d` | 12 | 12 | 9 unidades C | `hwcompose.c` recebe snapshots de registradores, paletas, OAM, janelas BG/OBJ e VRAM; compositor host usa a saída. | **Integrado parcialmente.** Faltam validação completa com cenas reais e ligação ao ciclo persistente de Platinum. `par.c` fica fora por depender do contrato de workers/thread do Eidos. |
| `engine/g3d` | 9 | 9 | 7 unidades C | `hw3d.c`, GX, matrizes, luz, NSBMD, raster e textura estão ligados ao bridge da FIFO guest. `SWAP_BUFFERS` publica RGBA e alguns resultados GX/MMIO voltam à memória guest. | **Integrado parcialmente.** A rota testada usa sessão guest sintética; existem operações/estados não suportados e a cena real de gameplay ainda não foi comprovada. É rasterização software, não o backend GPU acelerado. |
| `engine/audio` | 7 | 7 | 6 unidades C | Sessão de áudio recebe SDAT lido pelo NitroFS, indexa INFO e prepara sequências; os símbolos host `SoundSystem_Init/Tick` têm bridge. | **Integração parcial.** O shim ainda não equivale ao driver NNS completo; os callsites do jogo para iniciar/parar/ajustar sequências não controlam o player host de ponta a ponta. |
| `engine/frame` | 4 | 4 | 1 unidade C | `frame.c`, frame clock, VBlank, pacer e `IdleFramePump` possuem implementação/testes no Arkeon. | **Integração parcial.** O pump ainda não está associado ao loop real de `NitroMain`; faltam o scheduler/ABI de threads completo e a geração automática de todas as bordas sub-frame/alarme. `prof.c` fica fora. |
| `engine/platform` | 50 | 41 | 0 fontes upstream no build do core | O Arkeon tem um adaptador SDL3 próprio, mas Winit/WGPU continua sendo o host ativo para janela/apresentação; SDL3/OpenGL tem build de diagnóstico. | **Vendorizado parcialmente, não migrado.** Os backends OpenGL/SDL3 GPU do Eidos não são o caminho ativo do jogo. Não são pré-requisito para o primeiro boot visual usando o presenter atual. |

### 2.1 Fontes da plataforma Eidos ainda não vendorizadas

Os nove arquivos ausentes de `engine/platform` são:

- `icon_rgba.h`
- `mod_options_proc.c`
- `mod_panel_draw.c` e `mod_panel_draw.h`
- `settings_ui.c` e `settings_ui.h`
- `shaders/shaders_gen.h`
- `wizard.c` e `wizard.h`

A maior parte está ligada à interface, gerenciamento de mods, configurações ou wizard do Eidos. Não deve ser importada como um bloco: a UI e os fluxos de Black/White precisam ser substituídos por componentes próprios do Arkeon. `shaders_gen.h` é gerado e deve ser produzido pelo pipeline de shaders, não copiado às cegas. Os 41 arquivos de plataforma já vendorizados permanecem disponíveis para uma integração futura e auditada.

### 2.2 O que não foi transplantado

- `engine/ui`, `engine/world` e `engine/avatar`: não foram copiados em bloco; contêm fluxos, receitas de UI, mundo e avatar próprios da quinta geração.
- A maior parte de `sdk/`: 447 arquivos upstream não são uma biblioteca universal pronta para substituir os serviços de Platinum.
- A maior parte de `tools/`: vários scripts dependem de `aletheia`, fontes matched, assets, mapas, câmeras ou pipelines específicos de Black/White.
- Nenhum código de gameplay, overlay, mapa ou dado de Pokémon Black/White e nenhuma fonte de `aletheia` deve ser trazido para o Arkeon.

## 3. Matriz dos serviços Nintendo DS

A coluna Eidos indica a melhor fonte para estudar ou adaptar. Não é uma autorização para copiar a unidade inteira. As implementações Eidos frequentemente dependem de globals, layout de structs, callsites e serviços ARM7 do próprio port.

| Sistema DS | Referência Eidos | Base existente no Arkeon | Classificação | Lacuna que importa para Platinum |
|---|---|---|---|---|
| Endereçamento e memória guest | `sdk/dsmem.c`, `sdk/dsmem.h` | `guest_memory`, `guest_memory_storage`, `platinum_arm9_memory`, memória ARM9/ARM7 separada. | **Reutilizar o modelo; manter o mapa próprio.** Não criar um segundo espaço de endereços em paralelo. | Fechar todos os endereços/aliases usados pelas unidades compiladas de Platinum, ownership dos backings e acesso C sem converter tokens guest em ponteiros host. |
| Heap e arenas | `sdk/os_alloc.c`, `sdk/os_arena.c` | `os_arena`, `exp_heap`, `nns_exp_heap`, `platinum_heap*`, blocos e tabelas de heap. | **Adaptação por ABI Platinum.** O allocator Eidos usa substituições host e pressupostos da sua árvore de jogo. | Confirmar alinhamento, IDs, headers, ownership, ordem de teardown e todas as chamadas alcançáveis no boot. |
| IRQ, CPU flags e dispatcher | `sdk/os_irq.c`, `sdk/os_interrupt.c` | `irq.rs`, `os_irq_ffi`, flags IE/IME, handlers e fila de espera. | **Base parcial existente.** O contrato deve seguir os callsites Platinum e o mesmo `GameRuntime`. | Fechar despacho de IRQ no ponto seguro, máscaras, handlers internos, retorno de `OS_WaitIrq` e integração contínua ao loop original. |
| Threads e scheduler Nitro | `sdk/os_thread.c`, `sdk/plat_thread.h` | Coordenador cooperativo, filas, run-token e prefixo `OS_InitThread`. | **Bloqueador P0; adaptar, não transplantar cegamente.** O scheduler Eidos depende de structs e do host-thread model dele. | ABI/layout de `OSThread`, `OSThreadQueue` e `OSThreadInfo`; `OS_CreateThread`, sleep/wakeup/exit e associação automática ao bootstrap. |
| Tick, alarmes e timers | `sdk/os_tick.c`, `sdk/os_alarm.c` | `os_tick`, `v_alarm`, `timer3`, `scanline_clock`, `IdleFramePump`. | **Parcial.** O relógio monotônico do DS e alguns timers já têm base. | Armar e despachar alarmes no ritmo correto; ligar Timer 3, VBlank e eventos sub-frame ao halt/idle do boot. |
| DMA, VRAM e registradores | `sdk/dsmem.c`, `sdk/mi_dma.c`, `sdk/mi_gx.c`, `sdk/gx.c` | `dma.rs`, `vram_control`, `vram_memory`, `display_memory`, FIFO GX e MMIO. | **Parcial/adaptação por callsite.** O DS não deve ser simulado por cópia do comportamento de BW sem validação. | Cobrir transferências usadas na inicialização e no primeiro overlay; validar canais, timing, interrupções e coerência do backing guest. |
| NitroFS, arquivos e NARC | `sdk/fs.c`, `sdk/vfs.c`, `sdk/vfs_narc.c`, `sdk/narc.c` | `nds-format`, NitroFS FAT/FNT, NARC, VFS, archives, file registry, runtime e `nitro_fs_ffi`. | **ABI C síncrona do archive ROM principal implementada; closure parcial.** O Arkeon exporta `FS_Init`, `FS_IsAvailable`, `FS_GetTableSize`, `FS_LoadTable`, `FS_InitFile`, `FS_OpenFile`, `FS_ReadFile`, `FS_SeekFile` e `FS_CloseFile`. `run_platinum_init_system` mantém o binding durante a execução do `InitSystem` original. Uma fixture C/Rust nova verifica o caminho sintético completo; a CI dessa fixture ainda precisa passar. | Fechar a ABI exigida pelos overlays e callsites restantes: operações FAST/DIRECT, comprimento/posição, archives arbitrários, escrita e I/O assíncrono/cancelamento. A existência desse subconjunto não prova a closure NitroFS de `game_opening` nem `NitroMain`. |
| Overlays | `sdk/overlay.c`, `sdk/overlay.h`, `sdk/overlay_image.c` | Loader Nitro original de Platinum, tabela y9, residência e registro de módulos nativos. | **Não substituir pelo loader Eidos.** Eidos assume overlays compilados em executável; Platinum mantém seu próprio fluxo e IDs. | O módulo nativo registrado é `game_start` (57). `game_opening` (77) já tem unidades compiladas, mas ainda não está registrado/executável; falta a closure real e transitiva. |
| PXI/IPC e funções ARM7 | `sdk/pxi.c`, `sdk/pxi.h`, `sdk/arm7/` | `pxi.rs`, bridge FFI e serviços offline de comunicação. | **Referência seletiva.** O dispatcher ARM7 Eidos contém respostas e drivers do próprio jogo. | Implementar os contratos que Platinum realmente chama, inclusive respostas/estado de dispositivos necessários ao boot; não fingir conectividade WFC. |
| Input e touchscreen | `sdk/input.c`, `sdk/input.h`, `sdk/arm7/pad.c`, `sdk/arm7/tp.c` | `input.rs`, `touch_panel.rs`, `input_router`, adaptadores Winit/SDL3. | **Base presente; caminho de jogo precisa ser fechado.** | Garantir a publicação de KEYINPUT, touch/ADC e eventos no frame certo para chamadas originais de Platinum. |
| RTC e PM | `sdk/arm7/rtc.c`, `sdk/arm7/pm.c`, helpers OS | RTC hospedeiro, offset civil explícito e serviços PM parciais. | **Adaptação.** O relógio do host não substitui automaticamente toda a semântica Nitro. | Ligar leitura/estado civil ao boot e SaveData; garantir estados de tampa/energia coerentes sem inventar hardware não existente. |
| Áudio ARM7 | `engine/audio/`, `sdk/arm7/snd*.c` | Player Eidos, parser SDAT, saída PCM e shims `SoundSystem_Init/Tick`. | **Engine integrado; driver incompleto.** Não transportar todo o ARM7 de BW. | Ligar as chamadas reais SND/NNS de Platinum, instrumentos, prioridades, envelopes, efeitos e saída contínua de áudio. |

## 4. Compatibilidade dos dados e fontes de Platinum

O código do jogo deve continuar vindo de `pret/pokeplatinum`. O Eidos fornece motores/contratos genéricos; não fornece a lógica de Platinum.

### 4.1 Revisão fixada versus upstream atual

O Arkeon permanece fixado em `79f40c44924565dc1e88a498db9728f633dabe01`. O `main` consultado do pret avançou nove commits. A mudança mais relevante para o inventário de overlays é em `platinum.us/main.lsf.in`: a entrada `src/colored_arrow.c` foi substituída por `src/menu_cursor.c`. Também foram observadas alterações de portabilidade em `src/system.c`, o novo typedef `uPtr` em `include/pch/global_pch.h` e a troca de `ColoredArrow` para `MenuCursor` em `include/menu.h`.

`src/main.c` permaneceu idêntico entre a revisão fixada e o HEAD atual consultado. Mesmo assim, **não atualizar o pin automaticamente**: o script sparse atual não inclui explicitamente `src/menu_cursor.c`; se a revisão for avançada, o sync script, o manifesto de overlays, a lista de fontes host e as provas de ABI precisam ser atualizados e testados juntos. A revisão fixada continua sendo a base reproduzível até essa migração ser concluída.

### 4.2 Regra para cada função e dado

Cada candidato de Platinum deve ser classificado como:

1. **Código original compilável para host:** unidade de `pret/pokeplatinum` pode entrar com seus headers e dependências auditados.
2. **Dependência NitroSDK/NitroSystem:** implementar provider C/Rust com contrato ABI medido e cobertura de callsites.
3. **Dado ou recurso do jogo:** carregar pela ROM/NitroFS local do usuário; não colocar o conteúdo no Git.
4. **Código de outra geração:** não reutilizar como substituto de lógica Platinum sem equivalência comprovada.
5. **Símbolo com nome conhecido, ABI não comprovada:** não ligar como função genérica nem registrar overlay até validar assinatura, layout, ownership e dependências transitivas.

A autorização específica para uso da descompilação e os créditos de pret permanecem descritos em [UPSTREAM_ATTRIBUTION.md](UPSTREAM_ATTRIBUTION.md). A raiz do upstream não apresenta licença geral; não descrever a autorização comunicada ao Arkeon como licença geral para terceiros.

## 5. Bloqueadores para o primeiro boot no PC

| Prioridade | Trabalho | Por que bloqueia | Critério de conclusão verificável |
|---|---|---|---|
| **P0** | Completar ABI OS/threads/IRQ e ligar o `IdleFramePump` ao mesmo runtime persistente de `NitroMain`. | O loop original precisa suspender e retomar as threads corretas; o frame pump isolado não pode avançar o gameplay por fora. | `NitroMain` executa e espera em IRQ/VBlank no host sem deadlock; testes exercitam criação, sleep/wakeup/exit e dispatcher no perfil real de Platinum. |
| **P0** | Fechar a closure NitroFS exigida pela aplicação inicial. | O subconjunto síncrono da ABI C para o archive ROM principal já existe e é chamado por `InitSystem`; overlays podem exigir outras APIs/semânticas. | Os callsites de arquivo/archive alcançáveis pelo fluxo `game_opening` possuem providers com assinatura e contrato comprovados, incluindo async/overlay quando necessário; testes usam cartucho sintético e o runtime usa o cartucho local. |
| **P0** | Integrar SaveData ao caminho real de `NitroMain`. | A rotina original e as 38 funções de inicialização têm cobertura em diagnóstico, mas isso não comprova o fluxo completo de carga/criação, persistência ou recuperação. | Boot real aceita estados de save suportados, cria/abre o save conforme Platinum e grava/reabre sem perder páginas ou checksums. |
| **P0** | Fechar e registrar `game_opening` (overlay 77) e os providers transitivos. | A tabela e o loader existem, mas o overlay de abertura ainda não está registrado para execução nativa. | Link completo das unidades e dependências do overlay; ABI/estruturas/globais verificadas; load/execute/unload da aplicação original passa em teste host. |
| **P0** | Conectar frame RGBA real ao host de janela. | O `WgpuPresenter` e a janela existem, mas o executável de diagnóstico não chama `NitroMain` nem apresenta frames reais de Platinum. | A abertura/tela de título original aparece na janela; screenshot/framebuffer comparável e sequência reproduzível. |
| **P1** | Fechar DMA, entrada, PXI e serviços ARM7 exigidos pelos callsites seguintes. | O prefixo de boot pode avançar para estados que dependem desses serviços; os stubs offline atuais não representam o subsistema completo. | Testes de integração de cada callsite alcançável, sem respostas fictícias de sucesso. |
| **P1** | Completar os callsites do driver de áudio e validar cenas 2D/3D reais. | Motores Eidos já estão integrados, mas testes sintéticos não provam gameplay/áudio completos. | Reprodução de áudio chamada pelo jogo e comparação de frames com dados reais de Platinum. |
| **P2** | Migrar a janela para SDL3 e ligar OpenGL/SDL3 GPU do Eidos. | Não é necessário para o primeiro boot se Winit/WGPU continuar apresentando o framebuffer. | Backend Arkeon próprio validado em Windows/Linux/Android, com fallback e sem importar UI de Black/White. |
| **P2** | Ampliar a cobertura dos demais overlays e gameplay. | Necessário para uma partida jogável completa, mas depois da primeira abertura/tela de título. | Fluxos de New Game/Continue, campo, menus, batalha e saves executados por código original de Platinum. |

## 6. Ordem de execução recomendada

1. Fechar a ABI de threads/IRQ/VBlank e ligar o `IdleFramePump` ao runtime persistente de Platinum. O prefixo `OS_InitThread`/`OS_Sleep` não substitui `OSThread`/wakeup/exit nem o produtor contínuo de VBlank.
2. Executar `InitSystem` original com NitroFS C vinculado — o subconjunto síncrono já está implementado — e seguir a closure das operações FS adicionais chamadas pelo fluxo de abertura.
3. Integrar completamente o SaveData e fechar `game_opening`, provando o ciclo original do `ApplicationManager` com overlay 77 carregado e descarregado.
4. Alimentar o presenter Winit/WGPU com o primeiro framebuffer produzido pelo jogo.
5. Depois da tela de título, completar input, serviços ARM7, áudio e overlays do fluxo New Game/Continue.
6. Só então reavaliar a migração de plataforma para SDL3/OpenGL/SDL3 GPU e ampliar o alvo Android.

## 7. Atualização do upstream Eidos

O HEAD atual consultado está sete commits à frente da revisão registrada no vendor. O diff entre as revisões consultadas não mostrou mudanças nas árvores genéricas `engine/g2d`, `engine/g3d`, `engine/audio`, `engine/frame` ou `engine/platform`; as alterações observadas concentram-se em UI, dados/visão de batalha e SDK/eventos específicos do Eidos. Portanto, a atualização imediata dos motores genéricos não é o bloqueio P0. A triagem dos arquivos `sdk/` deve usar o HEAD atual antes de qualquer nova importação.

A revisão atual do Eidos continua sob a licença MIT declarada na raiz do repositório. Ao importar novas fontes, manter o arquivo de licença, os cabeçalhos de copyright, a revisão, as modificações e a licença de cada dependência. Esta auditoria não amplia a licença do Eidos a dependências externas ou ao repositório separado `aletheia`.

## 8. Fontes e evidências

**Eidos**
- [Repositório Eidos](https://github.com/Project-Holon/eidos), `main` em `c2624cf264163c4746adf4f370f443485cc692a9`.
- [Arquitetura](https://github.com/Project-Holon/eidos/blob/main/docs/architecture.md), [boot](https://github.com/Project-Holon/eidos/blob/main/docs/boot.md) e [runtime](https://github.com/Project-Holon/eidos/blob/main/docs/runtime.md).
- [Engine 2D](https://github.com/Project-Holon/eidos/blob/main/docs/engine-2d.md), [engine 3D](https://github.com/Project-Holon/eidos/blob/main/docs/engine-3d.md), [áudio](https://github.com/Project-Holon/eidos/blob/main/docs/audio.md) e [backends gráficos](https://github.com/Project-Holon/eidos/blob/main/docs/graphics-backends.md).
- Fontes examinadas: `sdk/dsmem.c`, `sdk/os_alloc.c`, `sdk/os_arena.c`, `sdk/os_irq.c`, `sdk/os_interrupt.c`, `sdk/os_thread.c`, `sdk/os_tick.c`, `sdk/os_alarm.c`, `sdk/fs.c`, `sdk/overlay.c`, `sdk/narc.c`, `sdk/pxi.c` e `sdk/input.c`.

**Arkeon**
- [Política de reutilização](EIDOS_REUSE_POLICY.md), [avisos de terceiros](../third_party/eidos/THIRD_PARTY_NOTICES.md) e [integração Eidos](../third_party/eidos/ARKEON_INTEGRATION.md).
- [Plano do primeiro boot PC](PC_FIRST_BOOT_PLAN.md), [auditoria do bootstrap](NATIVE_BOOTSTRAP_AUDIT.md), [runtime de overlays](OVERLAY_RUNTIME.md), [API NitroFS](NITRO_FS_API.md), [execução de frames](FRAME_EXECUTION.md), [scheduler de threads](OS_THREAD_SCHEDULER.md), [integração de áudio](AUDIO_RUNTIME_INTEGRATION.md) e [inventário SDK](SDK_REUSE.md).
- Build source list: `crates/eidos-native/build.rs`; adaptadores de plataforma: `crates/platform-host`.

**Pokémon Platinum**
- [pret/pokeplatinum](https://github.com/pret/pokeplatinum), revisão fixada `79f40c44924565dc1e88a498db9728f633dabe01` e HEAD consultado `016c9ff9eccc6ba438c44bc84b89d6f7520abf79`.
- [Atribuição e fixação de fonte](UPSTREAM_ATTRIBUTION.md), [inventário de overlays](OVERLAY_SOURCE_INVENTORY.md) e [política de dados](DATA_POLICY.md).

## 9. Limite desta auditoria

Esta matriz é uma auditoria estática da árvore, da lista de compilação e da documentação/código de integração. Ela não executa builds, não prova compatibilidade de todas as funções e não afirma que Pokémon Platinum já inicia. A próxima prova de progresso é o primeiro `NitroMain` real executando no host e produzindo a tela de abertura/título, não o aumento da quantidade de fontes copiadas.


## 10. Incremento NNS G3D — matrizes de modelo e SendDL (17/12/2026)

O adaptador host de NitroSystem usado pelos callsites originais de Platinum agora mantém a SRT base do modelo e expõe seu snapshot à camada Rust. Os três flushes NNS possuem semânticas próprias: P separado com view+SRT no estado de posição/vetor; V×P em projeção e SRT separado; W×V×P em projeção com identidade na pilha de posição/vetor. A composição base segue a convenção row-vector do Nitro/Eidos: S×R×T. A sequência GX T, R, S pré-multiplica a pilha e produz essa matriz local.

A primeira implementação de `NNS_G3dGeSendDL` + ` usa parser CPU síncrono, tabela de aridade DS GX e pré-validação do fluxo compactado antes do primeiro comando. Busy/Wait/ImmOK não simulam DMA; o sink de sessão é requisito para comandos imediatos. Probes sintéticos verificam parâmetros de SRT, as sequências de flush, uma display list compactada e o caso truncado. O callback de captura do probe restaura o sink anterior após a execução.

**Status de integração:** implementação gravada na `main`; CI Linux/Windows ainda precisa concluir build, testes, ABI e Clippy. O parâmetro de `SendDL` deve ser ponteiro host válido. A resolução de endereço guest via `GuestMemorySession` e a validação com listas NSBMD reais continuam abertas. A matriz, a transferência sintética e os testes não demonstram cena real nem execução de `game_opening`.

Ver [NNS G3D: matrizes de modelo e SendDL](NNS_G3D_MODEL_MATRIX_SENDDL.md) e [plano do primeiro boot PC](PC_FIRST_BOOT_PLAN.md).

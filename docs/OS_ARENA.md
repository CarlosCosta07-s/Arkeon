# ABI hospedeira de arenas Nitro (Main/MainEx)

## Referência e escopo

A semântica de baixo/alto e os acessores seguem o contrato NitroSDK de `OS_InitArena`, `OS_GetArenaLo/Hi`, `OS_SetArenaLo/Hi` e `OS_AllocFromArenaLo/Hi`:

- [NitroSDK — OS_InitArena](https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/os/arena/OS_InitArena.html)
- [NitroSDK — OS_AllocFromArenaLo](https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/os/arena/OS_AllocFromArenaLo.html)
- [NitroSDK — OS_AllocFromArenaHi](https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/os/arena/OS_AllocFromArenaHi.html)
- [NitroSDK — OS_SetArenaLo](https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/os/arena/OS_SetArenaLo.html)
- [Eidos — implementação de referência do comportamento host](https://github.com/Project-Holon/eidos/blob/d6b69d45afee3117e151639b7a9293ad4c632789/sdk/os_arena.c)

A revisão atual consultada de `Project-Holon/eidos/main` em 05/12/2026 está fixada em `d6b69d45afee3117e151639b7a9293ad4c632789`. O Eidos reserva um backing host antes da inicialização do jogo e mantém a lógica de heaps do jogo sobre essa região; o Arkeon usa essa separação apenas como referência comportamental, sem copiar código.

O código do Eidos é consultado como evidência de comportamento e não foi copiado. O detalhe do endereço inicial da Main Arena vem do layout de Platinum; os endereços constantes do Eidos pertencem ao executável/linker do Pokémon Black e não são reutilizados.

## Perfil de memória de Platinum

O build de Platinum fixado neste repositório usa explicitamente `SDK_TS` e `SDK_4M`: os argumentos de compilação do subprojeto NitroSDK incluem `-DSDK_TS` e `-DSDK_4M`. Portanto, o perfil correto não é o ramo default sem `SDK_TS`.

| Limite | Valor | Origem |
|---|---:|---|
| Início da Main RAM | `0x02000000` | `HW_MAIN_MEM` |
| Tamanho reservado ao ARM9/Main | `0x003E0000` | `HW_MAIN_MEM_MAIN_SIZE` com `SDK_TS` |
| Fim exclusivo da Main Arena | `0x023E0000` | `HW_MAIN_MEM_MAIN_END` |
| Início da janela dummy/MainEx | `0x023E0000` | `dummy.MAIN_EX` no linker template |
| Alinhamento de `SDK_MAIN_ARENA_LO` | 32 bytes | `ARM9-TS.lcf.template` |

O template de linker define `SDK_MAIN_ARENA_LO = SDK_SECTION_ARENA_START`. O símbolo `SDK_SECTION_ARENA_START` é atribuído dentro de `.arena.MAIN`, depois de alinhar o cursor a 32 bytes. A região `.arena.MAIN` começa com `AFTER(static, overlays classificados em MAIN)`. Assim, o Arkeon reconstrói o limite low pelo maior fim residente dentro da janela Main entre a imagem estática, o BSS estático, as seções ARM9 que intersectam a janela e os overlays ARM9 cujo endereço de destino pertence a Main; o resultado é arredondado para 32 bytes.

**`0x023E0000` é o high correto para o build de Platinum.** A constante `0x00380000` pertence ao ramo do NitroSDK quando `SDK_TS` não está definido e não se aplica ao build fixado. O valor `0x023E0000` também aparece como origem da região dummy que posiciona MainEx; isso é compatível com o high exclusivo da Main Arena neste layout.

O leitor `NitroFs::measure_platinum_main_arena()` agora executa a leitura limitada do ARM9, expande BLZ quando necessário, interpreta module params e usa a tabela ARM9 de overlays já validada. `PlatinumSdkTsMainArenaLayout` só aceita footprints medidos sobre a janela exata `0x02000000..0x023E0000`; um mapa de memória diferente é rejeitado. O resultado contém:
- `linker_low()`: endereço DS reconstruído para `SDK_MAIN_ARENA_LO`;
- `arena_high()`: endereço DS high exclusivo;
- `capacity()`: bytes disponíveis no intervalo `[low, high)`;
- `footprint()`: as faixas residentes utilizadas como evidência.

O bootstrap deve validar `low/high` por `PlatinumArm9MainArenaBounds` e repassar **somente `capacity()`** ao backing host. Endereços DS não são ponteiros do processo hospedeiro. A medição de imagem é uma reconstrução a partir dos metadados finais; ela não é uma extração de símbolo de um mapa de linker e não deve ser usada para perfis diferentes de SDK_4M/SDK_TS.

Fontes do contrato:
- [Build Meson do NitroSDK fixado por Platinum](https://github.com/ntrtwl/NitroSDK/blob/eaae40f199c0a8827947afbc33227b6ba2f9d45c/meson.build) — define `SDK_TS` e `SDK_4M`.
- [Template ARM9-TS do NitroSDK](https://github.com/ntrtwl/NitroSDK/blob/eaae40f199c0a8827947afbc33227b6ba2f9d45c/specfiles/ARM9-TS.lcf.template) — define `SDK_MAIN_ARENA_LO`.
- [mmap_global.h](https://github.com/ntrtwl/NitroSDK/blob/eaae40f199c0a8827947afbc33227b6ba2f9d45c/include/nitro/hw/ARM9/mmap_global.h) e [mmap_main.h](https://github.com/ntrtwl/NitroSDK/blob/eaae40f199c0a8827947afbc33227b6ba2f9d45c/include/nitro/hw/ARM9/mmap_main.h) — mapa de memória.
- [main.lsf.in de Platinum](https://github.com/pret/pokeplatinum/blob/79f40c44924565dc1e88a498db9728f633dabe01/platinum.us/main.lsf.in) — composição do programa estático e autoloads.
- [os/arena.h](https://github.com/ntrtwl/NitroSDK/blob/eaae40f199c0a8827947afbc33227b6ba2f9d45c/include/nitro/os/common/arena.h) — contrato de arenas Nitro.

## Preparação da Main Arena antes de OS_Init

O motor expõe `prepare_platinum_main_arena`, usado pelo diagnóstico `arkeon <arquivo.nds> --prepare-main-arena`. O fluxo executa, nesta ordem:

1. Abre a imagem já classificada estruturalmente como Platinum e lê module params ARM9 + a tabela de overlays ARM9.
2. Reconstrói `SDK_MAIN_ARENA_LO` com `NitroFs::measure_platinum_main_arena` sobre o intervalo SDK_4M/SDK_TS.
3. Valida low/high por `PlatinumArm9MainArenaBounds` e confirma que a capacidade cobre o orçamento conhecido de `InitSystem`, usando `preSize = 256` como pior caso.
4. Chama `Arkeon_ConfigurePlatinumMainArena` com os endereços DS e alinhamento de 32 bytes.
5. Consulta novamente o serviço host e exige que a capacidade configurada seja idêntica a `high - low`.

O comando imprime low, high, capacidade, orçamento mínimo conhecido e alinhamento do backing. Ele prepara o backing antes de `OS_Init`, mas **não chama `OS_InitArena`, `OS_Init`, `InitSystem` nem `NitroMain`**. Como o CLI termina após o diagnóstico, esta etapa é uma prova reproduzível do caminho de preparação; o próximo trabalho é invocar a mesma função pelo launcher/sessão que manterá o backing vivo durante a execução do jogo.

## Superfície C implementada

O módulo `arkeon_ds_services::os_arena_ffi` exporta:

- `Arkeon_ConfigureHostArena(id, capacity, base_alignment)`: função host de configuração, chamada pelo futuro launcher antes do jogo. Atualmente aceita IDs 0 (Main) e 2 (MainEx).
- `OS_InitArena()`: inicializa a tabela interna uma única vez e exige que Main esteja configurada. MainEx é opcional.
- `Arkeon_HostArenaIsConfigured(id)`, `Arkeon_HostArenaIsInitialized()` e `Arkeon_HostArenaCapacity(id)`: consultas do launcher, sem efeito colateral, para verificar backing/capacidade antes de entrar no código do jogo.
- `Arkeon_HostArenaInvalidCallCount()`: contador de falhas que o serviço registrou, útil porque `OS_InitArena` tem retorno `void` na ABI Nitro.
- `OS_GetArenaLo/Hi` e `OS_SetArenaLo/Hi`: lê e reposiciona os limites.
- `OS_AllocFromArenaLo/Hi` e wrappers `OS_AllocFromMainArenaLo/Hi` / `OS_AllocFromMainExArenaLo/Hi`: reserva regiões e retorna ponteiros nativos estáveis.

A alocação low alinha o começo e reserva o fim arredondado para o mesmo alinhamento; a high alinha o começo para baixo. O serviço valida alinhamento, IDs, limites e espaço restante, retornando NULL em chamadas inválidas ou sem espaço. Quando `OS_SetArenaLo/Hi` move o limite para trás, as reservas top correspondentes são liberadas de forma LIFO.

Os blocos são mantidos em armazenamento alinhado estável, pertencente ao `OsArenaManager` global do serviço. Os ponteiros retornados são ponteiros host do mesmo processo, não endereços DS de 32 bits. A operação depende da disciplina de single-run-token do runtime; não é um allocator concorrente para threads arbitrárias.

`Arkeon_ResetHostArenas` é apenas um hook de teste/teardown. Como invalida os ponteiros retornados, exige que o chamador garanta que o jogo, heaps, callbacks e threads não os estejam usando.

## Probe C/Rust

A fixture `crates/ffi-probe/src/os_arena_abi_probe.c` chama os símbolos implementados em Rust. Além da configuração, limites, alocação low/high, alinhamento, `OS_SetArenaLo/Hi`, recuo, reutilização, falta de espaço e teardown, ela testa a tentativa de `OS_InitArena` sem Main: a inicialização permanece inativa e o contador de diagnóstico registra a falha. Depois verifica os estados configurado/inicializado, as capacidades e a limpeza do diagnóstico no reset.

A CI 2075 passou em Linux e Windows e fez cross-compile Android arm64:
https://github.com/CarlosCosta07-s/Arkeon/actions/runs/47542295124

O job Android é compilação cruzada e não demonstra execução num aparelho.

## Limites importantes

- Só Main e MainEx (IDs 0 e 2) estão implementadas. Os demais IDs Nitro não retornam regiões neste estágio.
- A capacidade já é reconstruída por `PlatinumSdkTsMainArenaLayout` e `prepare_platinum_main_arena` configura/verifica o backing host no comando `--prepare-main-arena`. A sessão que executará `NitroMain` ainda não está conectada a esse preparador.
- `OS_InitArena` ainda não foi chamado por uma implementação completa de `OS_Init`.
- Ainda não existe a tabela compartilhada OSiArenaInfo nos endereços guest do DS; essa camada exporta a API C e mantém os limites como estado host.
- O código original `InitSystem` ainda não foi executado com esses serviços. Os quatro `SysTaskManager` podem ser reservados pelo C quando o launcher configurar Main e o fluxo `OS_Init` for ligado.

A próxima etapa é chamar `prepare_platinum_main_arena` no launcher/sessão real antes de `NitroMain` e ligar o símbolo `OS_InitArena` ao `OS_Init` original, preservando a ordem NitroSDK. Não se declara ainda um bootstrap completo nem um primeiro boot visual.


## Diagnóstico antes da entrada em NitroMain

A assinatura Nitro de `OS_InitArena` é `void`; por isso, o launcher não deve deduzir sucesso apenas porque a chamada retornou. As consultas `Arkeon_HostArenaIsConfigured`, `Arkeon_HostArenaIsInitialized` e `Arkeon_HostArenaCapacity` permitem verificar o estado do backing e sua capacidade sem modificar os cursores. `Arkeon_HostArenaInvalidCallCount` expõe as falhas registradas pelo serviço, incluindo a tentativa de inicializar sem Main e erros de alocação/reposicionamento.

Essas funções são diagnósticos privados do host, não APIs adicionais do NitroSDK e não substituem a configuração da arena a partir do layout real da imagem Platinum. A sessão nativa deverá manter a capacidade preparada durante toda a execução; nenhum endereço fixo de Pokémon Black/Eidos foi reutilizado.

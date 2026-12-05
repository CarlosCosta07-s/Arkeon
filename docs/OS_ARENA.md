# ABI hospedeira de arenas Nitro (Main/MainEx)

## Referência e escopo

A semântica de baixo/alto e os acessores seguem o contrato NitroSDK de `OS_InitArena`, `OS_GetArenaLo/Hi`, `OS_SetArenaLo/Hi` e `OS_AllocFromArenaLo/Hi`:

- [NitroSDK — OS_InitArena](https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/os/arena/OS_InitArena.html)
- [NitroSDK — OS_AllocFromArenaLo](https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/os/arena/OS_AllocFromArenaLo.html)
- [NitroSDK — OS_AllocFromArenaHi](https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/os/arena/OS_AllocFromArenaHi.html)
- [NitroSDK — OS_SetArenaLo](https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/os/arena/OS_SetArenaLo.html)
- [Eidos — implementação de referência do comportamento host](https://github.com/Project-Holon/eidos/blob/ecd7e11debd815eecf207845022f1656efe172ec/sdk/os_arena.c)

O código do Eidos é consultado como evidência de comportamento e não foi copiado. O detalhe do endereço inicial da Main Arena vem do layout de Platinum; os endereços constantes do Eidos pertencem ao executável/linker do Pokémon Black e não são reutilizados.

## Perfil de memória de Platinum

O Arkeon agora possui `PlatinumRetailMainArenaLayout::measure`, que reconstrói o `SDK_MAIN_ARENA_LO` a partir dos parâmetros ARM9 e da tabela completa de overlays da imagem selecionada. O perfil suportado é o build retail de Platinum, sem `SDK_TS`:

| Limite | Valor | Origem |
|---|---:|---|
| Início da Main RAM | `0x02000000` | `HW_MAIN_MEM` |
| Tamanho Main ARM9 | `0x00380000` | `HW_MAIN_MEM_MAIN_SIZE`, quando `SDK_TS` não está definido |
| Fim exclusivo da Main Arena | `0x02380000` | `HW_MAIN_MEM_MAIN_END` |
| Alinhamento de `SDK_MAIN_ARENA_LO` | 32 bytes | `ARM9-TS.lcf.template` |

**`0x023E0000` não é o topo da Main Arena retail.** No layout NitroSDK fixado, esse endereço inicia a região dummy usada para posicionar MainEx. A diferença de `0x60000` não pode ser adicionada à capacidade da Main Arena.

O template de linker define `SDK_MAIN_ARENA_LO = SDK_SECTION_ARENA_START`. O símbolo `SDK_SECTION_ARENA_START` é atribuído dentro de `.arena.MAIN`, depois de alinhar o cursor a 32 bytes. A região `.arena.MAIN` começa com `AFTER(main, overlays classificados em MAIN)`. Assim, o limite é reconstituído pelo maior fim residente dentro da janela Main entre imagem estática, BSS estático, seções autoload destinadas a essa janela e overlays ARM9; o resultado é arredondado para 32 bytes.

As fontes de contrato são o [template ARM9-TS do NitroSDK fixado pelo wrap de Platinum](https://github.com/ntrtwl/NitroSDK/blob/eaae40f199c0a8827947afbc33227b6ba2f9d45c/specfiles/ARM9-TS.lcf.template), [mmap_global.h](https://github.com/ntrtwl/NitroSDK/blob/eaae40f199c0a8827947afbc33227b6ba2f9d45c/include/nitro/hw/ARM9/mmap_global.h), [mmap_main.h](https://github.com/ntrtwl/NitroSDK/blob/eaae40f199c0a8827947afbc33227b6ba2f9d45c/include/nitro/hw/ARM9/mmap_main.h), [main.lsf.in de Platinum](https://github.com/pret/pokeplatinum/blob/79f40c44924565dc1e88a498db9728f633dabe01/platinum.us/main.lsf.in) e [os/arena.h](https://github.com/ntrtwl/NitroSDK/blob/eaae40f199c0a8827947afbc33227b6ba2f9d45c/include/nitro/os/common/arena.h).

A API retorna três valores de endereço/capacidade distintos: `linker_low()` (símbolo DS reconstruído), `arena_high()` (limite superior DS) e `capacity()` (número de bytes disponíveis). O bootstrap deve passar **somente a capacidade** ao backing host; os endereços DS não são ponteiros do processo hospedeiro.

O resultado depende de metadados válidos e completos da imagem final: parâmetros ARM9, copy/autoload table e tabela de overlays ARM9. A API não lê símbolos de uma ROM genérica nem usa uma constante para o low. Builds com `SDK_TS`, outras configurações de memória ou imagens sem metadados completos exigem outro perfil explícito e não devem cair silenciosamente neste perfil retail. A ligação dessa derivação ao loader e a chamada efetiva de `OS_InitArena` ainda são etapas seguintes.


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
- A capacidade agora pode ser reconstruída pelo `PlatinumRetailMainArenaLayout` a partir dos metadados ARM9/overlays da imagem final. O loader ainda não chama essa API nem repassa a capacidade para `Arkeon_ConfigureHostArena`.
- `OS_InitArena` ainda não foi chamado por uma implementação completa de `OS_Init`.
- Ainda não existe a tabela compartilhada OSiArenaInfo nos endereços guest do DS; essa camada exporta a API C e mantém os limites como estado host.
- O código original `InitSystem` ainda não foi executado com esses serviços. Os quatro `SysTaskManager` podem ser reservados pelo C quando o launcher configurar Main e o fluxo `OS_Init` for ligado.

A próxima etapa é conectar `PlatinumRetailMainArenaLayout::measure` ao loader, configurar a região com `capacity()` antes de entrar em `NitroMain`, e integrar `OS_InitArena` ao caminho verdadeiro de `OS_Init`. Não se declara ainda um bootstrap completo nem um primeiro boot visual.


## Diagnóstico antes da entrada em NitroMain

A assinatura Nitro de `OS_InitArena` é `void`; por isso, o launcher não deve deduzir sucesso apenas porque a chamada retornou. As consultas `Arkeon_HostArenaIsConfigured`, `Arkeon_HostArenaIsInitialized` e `Arkeon_HostArenaCapacity` permitem verificar o estado do backing e sua capacidade sem modificar os cursores. `Arkeon_HostArenaInvalidCallCount` expõe as falhas registradas pelo serviço, incluindo a tentativa de inicializar sem Main e erros de alocação/reposicionamento.

Essas funções são diagnósticos privados do host, não APIs adicionais do NitroSDK e não substituem a configuração da arena a partir do layout real da imagem Platinum. A capacidade continua sendo responsabilidade do futuro loader; nenhum endereço fixo de Pokémon Black/Eidos foi reutilizado.

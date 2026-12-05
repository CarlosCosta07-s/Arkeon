# ABI hospedeira de arenas Nitro (Main/MainEx)

## Referência e escopo

A semântica de baixo/alto e os acessores seguem o contrato NitroSDK de `OS_InitArena`, `OS_GetArenaLo/Hi`, `OS_SetArenaLo/Hi` e `OS_AllocFromArenaLo/Hi`:

- [NitroSDK — OS_InitArena](https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/os/arena/OS_InitArena.html)
- [NitroSDK — OS_AllocFromArenaLo](https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/os/arena/OS_AllocFromArenaLo.html)
- [NitroSDK — OS_AllocFromArenaHi](https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/os/arena/OS_AllocFromArenaHi.html)
- [NitroSDK — OS_SetArenaLo](https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/os/arena/OS_SetArenaLo.html)
- [Eidos — implementação de referência do comportamento host](https://github.com/Project-Holon/eidos/blob/47f24e5d8721e3535ac6a2d9cfd2170c1d457341/sdk/os_arena.c)

O código do Eidos é consultado como evidência de comportamento e não foi copiado. O detalhe do endereço inicial da Main Arena precisa vir do layout de Platinum; os endereços constantes do Eidos pertencem ao executável/linker do Pokémon Black e não são reutilizados.

## Superfície C implementada

O módulo `arkeon_ds_services::os_arena_ffi` exporta:

- `Arkeon_ConfigureHostArena(id, capacity, base_alignment)`: função host de configuração, chamada pelo futuro launcher antes do jogo. Atualmente aceita IDs 0 (Main) e 2 (MainEx).
- `OS_InitArena()`: inicializa a tabela interna uma única vez e exige que Main esteja configurada. MainEx é opcional.
- `OS_GetArenaLo/Hi` e `OS_SetArenaLo/Hi`: lê e reposiciona os limites.
- `OS_AllocFromArenaLo/Hi` e wrappers `OS_AllocFromMainArenaLo/Hi` / `OS_AllocFromMainExArenaLo/Hi`: reserva regiões e retorna ponteiros nativos estáveis.

A alocação low alinha o começo e reserva o fim arredondado para o mesmo alinhamento; a high alinha o começo para baixo. O serviço valida alinhamento, IDs, limites e espaço restante, retornando NULL em chamadas inválidas ou sem espaço. Quando `OS_SetArenaLo/Hi` move o limite para trás, as reservas top correspondentes são liberadas de forma LIFO.

Os blocos são mantidos em armazenamento alinhado estável, pertencente ao `OsArenaManager` global do serviço. Os ponteiros retornados são ponteiros host do mesmo processo, não endereços DS de 32 bits. A operação depende da disciplina de single-run-token do runtime; não é um allocator concorrente para threads arbitrárias.

`Arkeon_ResetHostArenas` é apenas um hook de teste/teardown. Como invalida os ponteiros retornados, exige que o chamador garanta que o jogo, heaps, callbacks e threads não os estejam usando.

## Probe C/Rust

A fixture `crates/ffi-probe/src/os_arena_abi_probe.c` chama os símbolos implementados em Rust. O teste cobre configuração, `OS_InitArena`, leitura dos limites, low/high com alinhamento, `OS_SetArenaLo/Hi`, recuo e reutilização de região, overflow/falta de espaço, ID não implementado e teardown.

A CI 2075 passou em Linux e Windows e fez cross-compile Android arm64:
https://github.com/CarlosCosta07-s/Arkeon/actions/runs/47542295124

O job Android é compilação cruzada e não demonstra execução num aparelho.

## Limites importantes

- Só Main e MainEx (IDs 0 e 2) estão implementadas. Os demais IDs Nitro não retornam regiões neste estágio.
- O backing/capacidade ainda é fornecido pelo bootstrap através de `Arkeon_ConfigureHostArena`; não foi calculado a partir do linker ou da imagem estática de Platinum.
- `OS_InitArena` ainda não foi chamado por uma implementação completa de `OS_Init`.
- Ainda não existe a tabela compartilhada OSiArenaInfo nos endereços guest do DS; essa camada exporta a API C e mantém os limites como estado host.
- O código original `InitSystem` ainda não foi executado com esses serviços. Os quatro `SysTaskManager` podem ser reservados pelo C quando o launcher configurar Main e o fluxo `OS_Init` for ligado.

A próxima etapa é derivar a capacidade de Main do layout específico de Platinum, configurar a região antes de entrar em `NitroMain`, e integrar `OS_InitArena` ao caminho verdadeiro de `OS_Init`. Não se declara ainda um bootstrap completo nem um primeiro boot visual.

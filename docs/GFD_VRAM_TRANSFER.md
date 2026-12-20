# Transferência de VRAM do NNS Gfd e destinos OBJ/OAM (19/12/2026)

## 1. Referência Eidos

- Repositório `Project-Holon/eidos`, branch `main`, SHA `b9e2d43d909d74c1f309ec883ae74d66a7245073` (commit de 19/12/2026), consultado em 19/12/2026.
- O Eidos **não possui** equivalente do gerenciador `NNS_Gfd*VramTransfer*`: uma busca por `GfdVramTransfer`, `VramTransfer` e `NNS_Gfd` nesse SHA só encontra ocorrências incidentais (`tools/armdata.py`, `sdk/particle_ext.c`). O Black é executado a partir do código do jogo; aqui o Platinum precisa que o host forneça o gerenciador, porque `src/vram_transfer.c` chama a API NitroSystem fechada.
- Diferença registrada, sem inventar função de Unova: a política de referência pede comparação contínua do renderer 2D/3D; este incremento só fornece o caminho de dados que a cena 2D do Platinum usa antes disso.

## 2. Comportamento implementado

- `NNS_GfdInitVramTransferManager`, `NNS_GfdRegisterNewVramTransferTask` e `NNS_GfdDoVramTransfer`: fila de tarefas num array do chamador, aplicada em ordem de registro e esvaziada a cada `NNS_GfdDoVramTransfer`. Os buffers de origem não são copiados e precisam viver até a execução, como no contrato original.
- Registro recusa (retorna `FALSE`) com manager não inicializado, fila cheia ou origem nula com tamanho diferente de zero.
- Tipos sem caminho real ainda (`3D_CLRIMG_COLOR`, `3D_CLRIMG_DEPTH`, `OBJ_EXTPLTT_*`, `BG_EXTPLTT_*`) são recusados no registro e contados em `Arkeon_NNS_GfdVramTransferRejectedCount`; não viram transferência silenciosa que não faz nada.
- Destinos BG, paleta BG e texturas usam as primitivas `GX_Load*` já existentes; OBJ, paleta OBJ e OAM usam as novas `Arkeon_GX_CopyOBJData/OBJPalette/OAM` (`crates/engine/src/gx_obj_transfer_ffi.rs`).
- Escritas passam pela sessão ARM9 ativa. Como no hardware, escrever numa janela cujo banco VRAM não está mapeado é descartado pelo mapa de memória e **não** é erro; argumentos inválidos, intervalos fora da janela, desalinhamento e ausência de sessão ARM9 são contados em `gx_obj_transfer_failure_count`.
- Janelas (GBATEK/libnds): OBJ VRAM `0x06400000` (256 KiB) / `0x06600000` (128 KiB), paleta OBJ `0x05000200` / `0x05000600` (512 B), OAM `0x07000000` / `0x07000400` (1 KiB).

## 3. Adaptação Platinum

`src/vram_transfer.c` do pret é compilado sem alterações via `vram_transfer_upstream.c`. As globais `sTransferTaskManager` e as da fila Gfd estão classificadas e zeradas em `machine_reset.rs`.

## 4. Origem

- Gerenciador Gfd, FFI de OBJ/OAM e shims `GX_LoadOBJ*`/`GX_LoadOAM`: código próprio do Arkeon (o NitroSystem é fechado; o comportamento segue o contrato observável em `src/vram_transfer.c`).
- `src/vram_transfer.c` e `include/vram_transfer.h`: pret/pokeplatinum, revisão `79f40c44924565dc1e88a498db9728f633dabe01` (veja `docs/UPSTREAM_ATTRIBUTION.md`).
- Nenhum código do Eidos foi copiado.

## 5. Verificação e limites

- `cargo test --workspace` passa, incluindo 7 testes em `gx_obj_transfer_ffi` e o guard de globais de reset. `gfd_transfer_queue_applies_tasks_in_order_to_session_memory` executa a fila C e confere os bytes na VRAM OBJ, paleta e OAM do guest.
- `platinum_vram_transfer_tests.rs` executa o `src/vram_transfer.c` original de ponta a ponta: heap real do Platinum, `VramTransfer_New/Request/Process/Free`, dois quadros seguidos, escrita conferida na VRAM OBJ (principal e sub), paleta OBJ e OAM do guest, recusa de destino sem suporte e devolução do heap no `VramTransfer_Free`. A capacidade útil do original é `capacity - 1` pedidos por quadro; o estouro não é testado porque `GF_ASSERT(FALSE)` aborta o processo no host.
- **Não verificado:** nenhum consumidor real do jogo (`CharTransfer`, `PlttTransfer`, `SpriteTransfer`) usa esta fila ainda; esses módulos dependem do subsistema NNS G2D (proxies de imagem e paleta, gerenciador de OAM), que não existe no host.
- Auditoria da `game_opening` (`scripts/audit_game_opening_symbols.sh`, 19/12/2026): dos 371 símbolos indefinidos no link parcial C, 212 têm provider em outros arquivos do workspace (Rust ou compat) e **159 não têm nenhum**. O aviso de `build.rs` só enxerga arquivos C e por isso mostra 371. Os 159 se dividem em unidades do próprio Platinum (sprites, Easy3D, partículas, transferências, `Graphics_*`, `SaveData_*`, `TrainerInfo_*`, som) e alguns símbolos de SDK (`G3X_*`, `GX_SetOBJVRamModeChar`, `NNS_G2d*`, `RTC_GetCurrentTime`).
- O limite de bytes por quadro do NitroSystem não está implementado (o Platinum fixado não o configura).

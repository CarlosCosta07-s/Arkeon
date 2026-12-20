# Referências técnicas e limites de utilização

A hierarquia de referências do Arkeon está definida: **Eidos é a referência principal e contínua de comportamento, capacidade funcional e experiência do usuário; pret/pokeplatinum é a fonte autorizada do código descompilado do jogo-alvo; OpenPlatinum é uma referência complementar de sistemas e formatos.** O modelo de port nativo do Eidos também pode orientar decisões em nível conceitual, mas as soluções internas do Arkeon devem ser próprias. Toda integração preserva proveniência e créditos. A fonte pret é obtida e fixada pelo script `scripts/sync_pokeplatinum.sh`; veja `docs/UPSTREAM_ATTRIBUTION.md`.

## Project Holon — Eidos (referência principal)

**Repositório:** https://github.com/Project-Holon/eidos  
**Tipo:** port nativo de Pokémon Black/White baseado na descompilação Aletheia.

A documentação de arquitetura do Eidos descreve um modelo de integração que combina unidades de código descompiladas compiladas para o host, uma camada própria que ocupa o lugar de serviços do SDK do DS, stubs explícitos para funções ainda não integradas e um engine hospedeiro separado em sistemas 2D, 3D, áudio, frame e plataforma.

É essa direção que Arkeon deseja seguir:

- compilar código de jogo compatível para a arquitetura hospedeira, sem executar instruções ARM;
- manter a origem do código de jogo separada das implementações de plataforma;
- criar serviços e shims próprios para as APIs e estruturas de hardware necessárias;
- separar engine, renderer, áudio e integração de plataforma;
- testar partes do runtime sem janela e sem ROM, sempre que possível;
- carregar os dados da cópia do jogo fornecida pelo usuário em diretórios privados.

**Licença e limite:** o repositório Eidos declara MIT. O usuário autorizou expressamente a reutilização dos módulos genéricos de engine do Eidos para acelerar o port nativo do Arkeon. A incorporação está limitada ao código coberto pela licença MIT do próprio Eidos e é governada por [EIDOS_REUSE_POLICY.md](EIDOS_REUSE_POLICY.md): preservar avisos, registrar revisão/arquivos/alterações, auditar dependências e adaptar as fronteiras para Platinum. Essa autorização não cobre o repositório separado `aletheia`, gameplay de Black/White, ROMs, assets, textos ou dados de jogo. O código específico de Pokémon Platinum continua vindo de `pret/pokeplatinum`, conforme `docs/UPSTREAM_ATTRIBUTION.md`. A lista histórica de primitivas MI e rotinas matemáticas já reutilizadas permanece registrada em [SDK_REUSE.md](SDK_REUSE.md).

## Auditoria de cobertura Eidos → Arkeon

A matriz vigente é [docs/EIDOS_FUNCTION_COVERAGE.md](EIDOS_FUNCTION_COVERAGE.md). Ela compara o inventário upstream, os arquivos vendorizados, a seleção efetiva do build, os serviços DS correspondentes e o que ainda impede o primeiro boot de Platinum. Use-a antes de importar novos módulos: `sdk/` contém componentes de host e contratos específicos do Eidos, não uma implementação NitroSDK substituível sem adaptação. A auditoria atual foi feita em 17/12/2026 com Eidos `c2624cf264163c4746adf4f370f443485cc692a9`, Arkeon `7815a1f793ca5421167c215522b62edcea13a53051d331574f63efde1d6f57e6` e pret fixado `79f40c44924565dc1e88a498db9728f633dabe01`. O pin de Platinum não deve ser avançado antes de atualizar também o sparse sync, o manifesto de overlays e a closure de fontes.

## Brilho mestre DS e transições de tela

- A revisão autorizada de pret/pokeplatinum (79f40c44924565dc1e88a498db9728f633dabe01) usa GX_SetMasterBrightness e GXS_SetMasterBrightness em src/screen_fade.c, por meio de SetScreenMasterBrightness.
- [devkitPro/libnds — video.h](https://github.com/devkitPro/libnds/blob/master/include/nds/arm9/video.h) confirma os registradores MASTER_BRIGHT em 0x0400006C e 0x0400106C. [video.c](https://github.com/devkitPro/libnds/blob/master/source/arm9/video.c) foi consultado em 13/12/2026 apenas como conferência técnica: valor negativo seleciona o modo de escurecimento, zero/positivo seleciona clareamento, e a magnitude é limitada a 16. Nenhum código libnds foi incorporado.
- Eidos main HEAD consultado em 13/12/2026: `c2624cf264163c4746adf4f370f443485cc692a9`. `docs/boot.md` e `docs/runtime.md` foram revisados para confirmar o contrato de reset; `docs/engine-2d.md` e `engine/g2d/window.c` foram usados como referência funcional para prioridade e máscaras de janelas. Nenhum código Eidos foi incorporado nesta etapa.
- O Arkeon implementa os providers C ABI `GX_SetMasterBrightness`/`GXS_SetMasterBrightness` em `arkeon_engine::gx_bg_ffi`, escrevendo os registradores da sessão ARM9 com limite seguro de 0..16. `arkeon_renderer::hardware_2d` consome `MASTER_BRIGHT`; os testes verificam clareamento/escurecimento no frame final e preservação do alpha.
- O mesmo módulo fornece `GX_SetVisibleWnd`/`GXS_SetVisibleWnd`, `G2/G2S_SetWnd0/1InsidePlane`, `G2/G2S_SetWndOutsidePlane` e `G2/G2S_SetWnd0/1Position`. Os providers escrevem `DISPCNT`, `WININ/WINOUT` e `WIN0H/WIN0V/WIN1H/WIN1V` na sessão ARM9, preservando bits não relacionados, regiões vizinhas e a tela independente. As máscaras de planos aceitam somente BG0–BG3 e OBJ; o bit EFFECT é controlado pelo argumento separado, e os bits reservados são preservados. Testes sintéticos cobrem os dois engines, o packing, as máscaras e a validação.
`arkeon_engine::platinum_gx_ffi` fornece `GX_HBlankIntr`/`GX_VBlankIntr`, que ligam/desligam os bits HBI/VBI de `DISPSTAT` retornando o valor anterior, e `GX_IsHBlank`/`GX_GetVCount`, que leem HBLK e VCOUNT do MMIO guest pelo binding de sessão do bootstrap. O contrato de bits foi conferido em NitroSDK (`include/nitro/hw/ARM9/ioreg_GX.h`, `include/nitro/gx/gx.h` e `libraries/gx/src/gx.c`); nenhuma implementação externa foi copiada.
- O build host insere `Arkeon_Pokeplatinum_RequireSysTaskManagerBinding` no `InitSystem` original, após a criação dos quatro managers e antes da configuração/habilitação da IRQ VBlank. O engine injeta o callback `Arkeon_BindPlatinumSystemTaskManagers` antes de invocar InitSystem; o crate do jogo apenas despacha para esse callback e não depende diretamente de `arkeon-ds-services`. A validação verifica capacidades, alinhamento e arrays; falha de binding interrompe o boot em vez de continuar com estado inconsistente. O hook não substitui os callsites originais nem executa tarefas por conta própria.
- Limite: `hardware_window.c` segue em arquivo estático separado. As funções `Request*` podem enfileirar em `postVBlankTaskMgr` após o binding, mas `NitroMain` ainda não está ligado ao runtime ativo; por isso a execução das tarefas post-VBlank e de fade ainda não foi comprovada. Os providers MMIO de HBlank/VCount existem, mas ainda faltam o produtor de scanlines, a geração temporal dos pedidos IRQ HBlank/VCount e a integração de `ExecScreenFade` ao loop original. Não ligar a unidade de fade antes dessas dependências estarem implementadas e testadas.

## pret — pokeplatinum (fonte autorizada do código do jogo)

**Repositório:** https://github.com/pret/pokeplatinum  
**Tipo:** descompilação em andamento de Pokémon Platinum.  
**Revisão inicial fixada:** `79f40c44924565dc1e88a498db9728f633dabe01` (branch `main`, 29/11/2026).

O ZIP fornecido nesta conversa contém a árvore de fontes e documentação do projeto. O README a descreve como uma descompilação WIP e informa duas revisões americanas. O sistema de build incluído usa uma toolchain Metrowerks e dependências NitroSDK/NitroSystem/NitroWiFi/NitroDWC para produzir uma ROM DS; não é uma build nativa para PC ou Android.

Essa diferença é central: para seguir o caminho do Eidos, Arkeon precisará de uma configuração hospedeira separada, selecionar unidades que possam ser compiladas para o host e substituir os serviços de hardware/OS necessários por implementações próprias.

**Autorização e atribuição:** o responsável pelo Arkeon informa ter recebido autorização direta do responsável pelo repositório para utilizar a fonte no projeto, sob a condição de manter os créditos de pret. A raiz do upstream não apresenta um arquivo `LICENSE` nem uma licença geral declarada; por isso, o Arkeon não apresentará essa autorização específica como uma licença geral. Os arquivos integrados conservarão seus avisos e a atribuição de origem. A revisão fica fixada pelo script `scripts/sync_pokeplatinum.sh`. Consulte [UPSTREAM_ATTRIBUTION.md](UPSTREAM_ATTRIBUTION.md) para os créditos e a política de sincronização.

O código upstream é baixado para uma pasta local ignorada pelo Git; seu histórico permanece no repositório pret. A ROM do usuário e os dados extraídos também não serão versionados.

## Referência de comportamento do RTC

- Eidos HEAD consultado em 04/12/2026: `0f99c7bb08a60269dc50f7076207021c08abaa59`, arquivo `sdk/arm7/rtc.c`. Consultado apenas para o comportamento observável do relógio civil e dos registradores; Arkeon mantém implementação Rust própria. Ver `docs/RTC_SERVICE.md`.

## Referência de comportamento da persistência de saves

- Eidos HEAD consultado em 04/12/2026: `44ce859d5039dd8f17afd01de1aa5b829b4a0331`. Arquivos observados: `sdk/save.h`, `sdk/plat_save.h`, `sdk/plat_save.c` e `sdk/save.c`.
- Contrato observado: o conteúdo completo é escrito em um temporário irmão e sincronizado antes de uma substituição única; POSIX usa `rename`, Windows usa `MoveFileEx` com substituição e write-through. A seleção de perfil/slot e a organização de arquivos são responsabilidades separadas.
- Arkeon implementa essa propriedade de segurança observável com código Rust próprio em `arkeon_engine::save_file_store`. A referência informa o comportamento desejado, não autoriza copiar a implementação. Veja [SAVE_FILE_PERSISTENCE.md](SAVE_FILE_PERSISTENCE.md).

## NSBMD/NSBCA — formato e amostragem de animação

- [nsbmd_docs — documentação reversa dos formatos Nitro](https://github.com/scurest/nsbmd_docs): referência pública para contêiner BCA0, seção JNT0, NameList, trilhas TRS, curvas amostradas, referências de rotação e tabelas pivot/basis. A própria documentação se declara reversa e possivelmente incompleta.
- [Apicula — parser Nitro](https://github.com/scurest/apicula), em especial `src/nitro/animation.rs` e `src/nitro/rotation.rs`: comparação independente para as matrizes pivot/basis e a estrutura de animações. O repositório declara 0BSD.
- O código em `crates/renderer/src/nsbca.rs` foi escrito para o Arkeon; não incorpora os arquivos nem as dependências do Apicula. O comportamento da interpolação entre amostras é uma política explícita do Arkeon e ainda requer validação em recursos reais de Platinum/NitroSystem.

## OpenPlatinum (referência complementar)

**Repositório:** https://github.com/shinzarou-eng/OpenPlatinum  
**Tipo:** engine nativo de Pokémon Platinum em C++17, SDL3 e OpenGL.

Pontos úteis para pesquisa:

- leitura de FAT/FNT, NitroFS e arquivos NARC;
- estrutura de mapas, colisão, scripts e texto;
- modelos, texturas e recursos do Nintendo DS;
- inventário de sistemas de jogo e formas de verificar cobertura funcional;
- diagnóstico de execução por subsistema.

**Licença e limite:** o repositório declara MIT, mas não há código do OpenPlatinum transplantado para Arkeon. Ele segue como referência complementar de comportamento, formatos e cobertura de sistemas; novas implementações devem ser próprias do Arkeon e não podem transplantar seus módulos ou ferramentas.

## Regras de proveniência

Para cada integração e decisão baseada em pesquisa, registrar:

- URL, revisão ou documento consultado;
- formato, serviço, símbolo ou comportamento observado;
- código original escrito pelo Arkeon para o port hospedeiro;
- origem e licença de qualquer código externo que venha a ser integrado;
- testes sintéticos e limitações conhecidas.

Não confundir semelhança arquitetural com código compartilhado, nem declarar compatibilidade sem testes.


## Formatos Nitro 2D (referência de estrutura)

| Documento | Escopo observado |
| --- | --- |
| [Cabeçalho Nitro e NCGR/NCLR/NSCR — ReverseEngineering.wiki](https://reverseengineering.wiki/index.php/Format%3ANitro_graphics_files_%28NCGR%2C_NCLR%2C_NSCR%29) | Cabeçalho comum de 16 bytes, seções com tags invertidas e visão geral dos formatos de gráficos, paletas e mapas. |
| [CHAR/RAHC — DS Pokémon Hacking](https://ds-pokemon-hacking.github.io/docs/universal/resources/nitro/graphics_2d/section_char/) | Campos da seção de caracteres, dados de índice de cor, dimensões em tiles e flags. |
| [Layout NCGR RAHC — ReverseEngineering.wiki](https://reverseengineering.wiki/index.php/Fact%3ANitro_graphics_files_%28NCGR%2C_NCLR%2C_NSCR%29/struct/NCGR_RAHC_section) | Ordem dos campos, offsets, tamanho da seção, offset/tamanho do buffer de pixels e presença opcional de SOPC. |

Essas páginas são referências de estrutura, não dependências de código. O Arkeon implementa seus leitores em Rust; não incorpora o código-fonte do Tinke nem de outro visualizador.


## NCLR, paletas e PMCP

- [NCLR — Nitro Color Runtime](https://ds-pokemon-hacking.github.io/docs/universal/resources/nitro/graphics_2d/file_nclr/): contêiner RLCN, seção PLTT e seção opcional PMCP.
- [PLTT — Palette](https://ds-pokemon-hacking.github.io/docs/universal/resources/nitro/graphics_2d/section_pltt/): dimensões, comprimentos, offsets e palavras de cor RGB5.
- [PCMP — Palette Compression](https://ds-pokemon-hacking.github.io/docs/universal/resources/nitro/graphics_2d/section_pcmp/): contador de paletas, offset da lista e índices de destino.
- [NCLR — DSHack](https://wiki.dshack.org/wiki/NCLR): observação de arquivos produzidos por versões antigas do g2dcvtr que podem armazenar o complemento do tamanho real quando a paleta é comprimida.

O parser do Arkeon mantém separados o tamanho declarado e o tamanho físico calculado a partir dos limites da seção; não assume que todo valor de lengthDataColor é um comprimento direto.


## SDAT/SSEQ — prioridades de reprodução e alocação de canais

- [NitroStudio2 — Sound Data (.sdat)](https://gota7.github.io/NitroStudio2/specs/soundData.html): offsets do registro INFO SEQ para File ID, BANK, volume, prioridade de canal (CPR), prioridade do player (PPR) e player (PLY).
- [OpenKh — SDAT Info Block](https://openkh.dev/khds/common/file/type/sdat.html): estrutura do registro de sequência com campos CPR/PPR/PLY separados.
- [GBATEK — SDAT INFO entries](https://mgba-emu.github.io/gbatek/#nds-sound-data-sdat): referência complementar dos campos CPR/PPR/PLY nos registros INFO.
- [NitroStudio2 — SSEQ commands](https://github.com/Gota7/NitroStudio2/blob/master/docs/specs/sequence.md): comando Priority (0xC6), que define a prioridade da trilha.
- [TWL SDK — NITRO Composer sound API](https://twlsdk.randommeaninglesscharacters.com/docs/twl/TwlSystem/snd/list_snd.html): distingue prioridade de player e prioridade de canal e documenta o ajuste de prioridade e canais alocáveis por trilha.
- [Eidos — audio architecture](https://github.com/Project-Holon/eidos/blob/main/docs/audio.md): referência principal para separar mixer host, vozes independentes e arbitragem dos 16 canais físicos do driver.

Os bytes CPR, PPR e PLY do INFO SEQ e o valor explícito do SSEQ C6 são preservados pelo Arkeon como metadados distintos. A preservação não presume uma fórmula de combinação entre as prioridades nem substitui o algoritmo de alocação do driver. A arbitragem/roubo de canais só será implementada após validar a comparação dos níveis de prioridade, os canais reservados/permitidos e o tratamento das vozes em Release. Não foi reutilizado código, ferramenta, asset ou dado de jogo dessas referências.


## Biblioteca genérica de leitura ZIP

- [zip 9.9.0 — docs.rs](https://docs.rs/zip/9.9.0/zip/): biblioteca Rust genérica para leitura e escrita ZIP; a versão 9.9.0 declara MSRV 1.89 e licença MIT.
- Uso no Arkeon: somente leitura de pacotes de mods de dados; dependência fixada em 9.9.0, \`default-features = false\`, feature \`deflate\` habilitada. O Arkeon implementa manualmente os controles de caminho, limites, extração para staging e validação de manifesto. Não há código de Eidos/OpenPlatinum incorporado.


## Verificação de assinatura de catálogo

- [ed25519-compact 2.6.1 — docs.rs](https://docs.rs/ed25519-compact/2.6.1/ed25519_compact/): biblioteca Rust para Ed25519, com API incremental e compatibilidade no_std. Licença MIT.
- Uso no Arkeon: verificação Ed25519 de assinatura destacada sobre os bytes JSON originais e um contexto de domínio fixo. Dependência fixada em =2.6.1, com default-features = false; não habilitar random, std, x25519, pem, traits ou blind-keys. O caminho de produção não gera chaves nem assina documentos; somente verifica com chaves públicas fornecidas pelo aplicativo. A chave privada só aparece como fixture determinística em testes unitários, nunca é embutida, persistida ou publicada.
- A validação da chave pública chama PublicKey::validate() antes de registrá-la, para recusar codificações não canônicas e pontos de ordem fraca. O conjunto de confiança é independente do JSON recebido; um catálogo não pode incluir nem substituir sua própria chave de confiança.
- Limites atuais: não há chave de produção configurada, rotação/revogação persistida, cliente de rede, download, nem cálculo SHA-256 sobre bytes ZIP. A assinatura autentica apenas o documento JSON exato; o digest do pacote só será considerado comprovado depois de calculado e comparado após o download.

## NITRO-DWC — tamanho dos registros persistidos de Wi-Fi

- [NitroDWC — include/base/dwc_account.h](https://github.com/ntrtwl/NitroDWC/blob/9136bfa0bf3a5123ce560e6cd47017456e4c130b/include/base/dwc_account.h): consulta de referência para confirmar os contratos de tamanho/alinhamento de DWCUserData (0x40 bytes) e DWCFriendData (0x0C bytes).
- Situação de licença: o repositório consultado não declara uma licença no metadado GitHub e não contém um arquivo LICENSE/COPYING identificado. Por isso, o Arkeon não incorpora código nem definições de campos desse projeto. O shim local declara apenas buffers opacos de palavras u32 com os tamanhos/alinhamentos necessários para compilar e medir WiFiList_SaveSize; seu uso é limitado ao probe de layout, não implementa NITRO-DWC.
## PXI — IPC FIFO, mensagens e interrupções

- [Eidos — sdk/pxi.c](https://github.com/Project-Holon/eidos/blob/5a0ea3f9ba0b20afb08a9e762999dbb31b58fc45/sdk/pxi.c), [sdk/pxi.h](https://github.com/Project-Holon/eidos/blob/5a0ea3f9ba0b20afb08a9e762999dbb31b58fc45/sdk/pxi.h), [sdk/os_irq.c](https://github.com/Project-Holon/eidos/blob/5a0ea3f9ba0b20afb08a9e762999dbb31b58fc45/sdk/os_irq.c) e [docs/runtime.md](https://github.com/Project-Holon/eidos/blob/5a0ea3f9ba0b20afb08a9e762999dbb31b58fc45/docs/runtime.md): referência comportamental para as duas filas de 16 palavras, codificação de mensagens, flags de IPCFIFOCNT, solicitações de IRQ por latch e entrega do handler pelo dispatcher em sua fronteira normal. Consultado na revisão 5a0ea3f9ba0b20afb08a9e762999dbb31b58fc45.
- [NitroSDK — pxi_fifo.c](https://github.com/ntrtwl/NitroSDK/blob/eaae40f199c0a8827947afbc33227b6ba2f9d45c/libraries/pxi/src/pxi_fifo.c) e [fifo.h](https://github.com/ntrtwl/NitroSDK/blob/eaae40f199c0a8827947afbc33227b6ba2f9d45c/include/nitro/pxi/common/fifo.h): contratos de PXI_InitFifo, envio/recebimento, callback por tag e estados de erro.
- [NitroSDK — ioreg_PXI.h ARM9](https://github.com/ntrtwl/NitroSDK/blob/eaae40f199c0a8827947afbc33227b6ba2f9d45c/include/nitro/hw/ARM9/ioreg_PXI.h), [ARM7](https://github.com/ntrtwl/NitroSDK/blob/eaae40f199c0a8827947afbc33227b6ba2f9d45c/include/nitro/hw/ARM7/ioreg_PXI.h), e [OS interrupt.h](https://github.com/ntrtwl/NitroSDK/blob/eaae40f199c0a8827947afbc33227b6ba2f9d45c/include/nitro/os/common/interrupt.h): offsets/flags IPCSYNC e IPCFIFOCNT, larguras de registradores, além das máscaras IRQ17 FIFO send-empty e IRQ18 FIFO receive-not-empty. Consultado na revisão fixada eaae40f199c0a8827947afbc33227b6ba2f9d45c.
- [NitroSDK — systemWork.h](https://github.com/ntrtwl/NitroSDK/blob/eaae40f199c0a8827947afbc33227b6ba2f9d45c/include/nitro/os/common/systemWork.h), [mmap_shared.h](https://github.com/ntrtwl/NitroSDK/blob/eaae40f199c0a8827947afbc33227b6ba2f9d45c/include/nitro/hw/common/mmap_shared.h) e [mmap_global.h ARM9](https://github.com/ntrtwl/NitroSDK/blob/eaae40f199c0a8827947afbc33227b6ba2f9d45c/include/nitro/hw/ARM9/mmap_global.h): layout e endereço físico do OSSystemWork. O SDK fixa HW_MAIN_MEM em 0x02000000, EX_SIZE em 0x00800000, SYSTEM em 0x027FFC00 e pxiHandleChecker nos offsets 0x388/0x38C, portanto os endereços guest usados são 0x027FFF88/0x027FFF8C.
- Endereço de port separado: [Eidos — sdk/pxi.h](https://github.com/Project-Holon/eidos/blob/5a0ea3f9ba0b20afb08a9e762999dbb31b58fc45/sdk/pxi.h) usa 0x02FFFF88 como alias do seu ambiente. O Arkeon preserva o comportamento de callback/prontidão, mas não copia esse endereço: para Platinum usa o endereço físico calculado do mapa NitroSDK, 0x027FFF88/0x027FFF8C.
- Uso no Arkeon: implementação original Rust de PxiTransport/PxiProcessor e MMIO de IPCFIFOCNT, SEND_FIFO e RECV_FIFO por GuestMemorySession. A sessão mantém tabelas independentes de callbacks por endpoint e oferece registro, remoção, prontidão e máscara de tags. PxiReceiveService compartilha transporte/tabelas por Arc e drena até 16 mensagens, sem contar o reconhecimento do erro sticky como palavra consumida. GameRuntime instala esse handle e, quando IRQ18 é entregue por dispatch_pending_platform_irqs, usa o serviço host ARM9 somente se a entrada de IRQ18 ainda estiver no handler vazio padrão; um handler Nitro C registrado tem precedência, evitando despacho duplicado. O fluxo executa após o halt hook, não na escrita MMIO, e invoca callbacks sem manter os locks. Tag zero é ignorada; mensagem sem callback e sem erro recebe resposta com ERR; mensagem já marcada como erro é descartada.
- O checker agora compartilha o backing Arc<OsSystemWork> pertencente à GuestMemorySession: set_pxi_receive_callback atualiza somente o bit da tag correspondente, pxi_is_callback_ready lê o checker compartilhado e as duas palavras guest são interceptadas como MMIO u32, visíveis aos dois processadores. O ABI C PXI_SetFifoRecvCallback/PXI_IsCallbackReady, PXI_InitFifo original, mapeamento genérico de todo o OSSystemWork, redirecionamento dos loads/stores C do jogo, handler Nitro original no caminho de boot, firmware/responders ARM7 e integração completa ao NitroMain permanecem pendentes. Não foi reutilizado código, fixture, estrutura ou asset de Eidos/NitroSDK.


## VRAM, GX e vistas internas dos motores

- Eidos HEAD consultado em 07/12/2026: `e997721357ff9ec634cbc370f48262f01c686c40`. Arquivos de referência comportamental: `sdk/dsmem.c` e `sdk/dsmem.h`. O comportamento observado separa a janela VRAM da CPU das regiões lidas diretamente pelos motores: texturas 3D, paletas de textura, paletas estendidas de BG/OBJ e memória VRAM do ARM7. O Arkeon mantém uma implementação própria em `arkeon-ds-services::vram_memory::DsVramView`; nenhum código do Eidos foi copiado.
- pret/pokeplatinum na revisão autorizada `79f40c44924565dc1e88a498db9728f633dabe01`: `src/gx_layers.c` e `include/gx_layers.h`. `GXLayers_SetBanks` é um callsite real que zera e configura os grupos de bancos BG, OBJ, sub-BG, sub-OBJ, texturas e paletas. O inicializador de menu fornece uma configuração concreta de A/C/E/I para camadas 2D, B para textura e F/G para paleta de textura. Esses callsites orientam a integração futura da ABI GX, sem transplantar implementação do SDK.
- Referência técnica complementar de modos VRAMCNT: `devkitPro/libnds/include/nds/arm9/video.h`, consultada em 07/12/2026. Usada apenas para conferir os destinos associados aos bits MST/OFS e os tamanhos das janelas; não há código libnds incorporado ao Arkeon.
- O incremento correspondente está descrito em [VRAM_ENGINE_VIEWS.md](VRAM_ENGINE_VIEWS.md). Limitações registradas: conflitos de bancos na mesma página ainda usam primeira atribuição, a ABI C GX para bancos BG/OBJ/textura/paletas ainda não está completa e os mapas internos ainda não alimentam o renderer.


## One Screen e Battle Remaster em Platinum

- Eidos HEAD consultado em 07/12/2026: `e997721357ff9ec634cbc370f48262f01c686c40`. Referências comportamentais: `docs/unified-view.md`, `docs/unified-view-inventory.md` e README. O princípio adotado é receita por cena e fallback para duas telas quando não há receita; em batalha, o mundo permanece como camada principal, enquanto informações de combatentes, mensagem e controles são reorganizados em sobreposições.
- pret/pokeplatinum na revisão autorizada `79f40c44924565dc1e88a498db9728f633dabe01`: `src/battle/battle_main.c`, `src/battle/battle_subscreen.c`, `include/battle/battle_subscreen.h`, `include/field_battle_data_transfer.h` e `src/gx_layers.c`. O loop BattleContext e os controladores de combatente continuam responsáveis pela simulação; os menus e o toque pertencem ao subsistema BattleSubscreen. FieldBattleDTO expõe cabeçalho de mapa, terreno e fundo, mas não a posição mundial do jogador nem a câmera.
- Incremento original do Arkeon: `crates/engine/src/unified_view.rs` resolve DualScreen, receitas One Screen para Field/Battle e fallback de cenas desconhecidas. `crates/engine/src/battle_remaster.rs` define layouts Single/Double, comandos, golpes, alvos, mensagens e um catálogo vazio de câmeras calibradas por mapa. O escopo e os limites estão em [ONE_SCREEN_BATTLE_REMASTER.md](ONE_SCREEN_BATTLE_REMASTER.md).
- Limites: planejamento de cena e geometria ainda não estão conectados ao estado real de Platinum, à entrada BattleSubscreen, ao compositor/renderer ou à janela. Nenhum ponto de câmera foi pré-preenchido, porque o DTO consultado não fornece posição do jogador e os locais precisam de calibração. Nenhum código, asset, paleta ou dado de Eidos foi incorporado.


## Compositor por camadas para One Screen

- O Arkeon acrescentou `arkeon-renderer::unified_present::compose_layered_frame`, compositor independente de tela física que recebe fontes RGBA, recortes, destinos, ordem de desenho e opacidade. Ele usa nearest-neighbour e source-over para permitir uma composição lógica de mundo + widgets em One Screen. O módulo é código próprio e não usa estruturas ou pixels do Eidos.
- O compositor ainda não recebe diretamente `SceneRecipe`; o adaptador entre o plano de cena do engine, os buffers reais dos motores DS e as camadas RGBA permanece pendente. Ver [ONE_SCREEN_BATTLE_REMASTER.md](ONE_SCREEN_BATTLE_REMASTER.md).


### Integração host One Screen

- `arkeon-platform-host::Hardware2dHostSession::render_unified` conecta as receitas de `arkeon-engine::unified_view` com os snapshots reais da `GuestMemorySession`, os frames 2D main/sub e `arkeon-renderer::unified_present::compose_layered_frame`. `render_unified_and_submit` entrega o canvas ao mesmo `HostRenderHandle`/WGPU usado pelo caminho de Dual Screen.
- A composição preserva o aspecto 4:3 da tela DS em uma área 480×360 centralizada em um canvas 640×360. O overlay Battle Remaster é rasterizado como RGBA transparente a partir dos widgets; `Hardware2dUnifiedFrame::battle_action_at` converte as coordenadas lógicas em ações semânticas, ainda sem despachar para BattleSubscreen.
- A UI atual não contém dados semânticos de combatentes, nomes de Pokémon, HP, golpes reais ou mensagens do jogo. O renderer 2D ainda omite BG0 3D, e não há integração com a câmera/renderer de batalha 3D. Portanto, trata-se de uma primeira integração visual host, não de um Battle Remaster jogável.


### Toque nativo BattleSubscreen

- `pret/pokeplatinum` revisão `79f40c44924565dc1e88a498db9728f633dabe01`, arquivo `src/battle/battle_subscreen.c`: `sActionMenuTouchRects`, `sActionMenuButtonResults`, `sMoveSelectMenuTouchRects` e `sMoveSelectButtonResults` definem as regiões e resultados do touch. `BattleSubscreen_DrawActionMenu` confirma a identidade/posição visual de Fight, Bag, Pokemon e Run; `BattleSubscreen_ProcessActionInput` consome os resultados 1–4. O Arkeon traduz esses pontos equivalentes sem chamar funções privadas nem alterar a lógica do jogo.
- O Arkeon acrescentou `DsInputDevice::set_touch_point`, `DsInputService::set_touch_point` e `GuestMemorySession::set_touch_point` para modificar apenas o stylus pendente, sem substituir teclas ou tampa. `Hardware2dUnifiedFrame::set_battle_touch_from_window` converte as coordenadas de janela usando a viewport e grava o ponto de toque. A publicação do frame e a amostragem ADC continuam no ciclo normal do runtime/Touch Panel ARM7.
- Alvos, cancelamentos e modais permanecem sem coordenadas mapeadas porque dependem da página, da formação e das tabelas de layout originais. Ver [ONE_SCREEN_BATTLE_REMASTER.md](ONE_SCREEN_BATTLE_REMASTER.md).


- A camada de mapeamento de input também usa `sYesNoMenuTouchRects` e `sTargetSelectMenuTouchRects` apenas no escopo em que o resultado foi confirmado: Prompt Yes/No e Cancel de Moves/Target. `BattleUiAction::platinum_touch_point_for_page` impede reusar a mesma coordenada em páginas incompatíveis. Seleção de alvo permanece sem tradução enquanto a ordem real depender das flags/layout da formação.


### Seleção One Screen pelas preferências persistidas

- `arkeon-platform-host::Hardware2dHostSession::render_configured` lê `ApplicationSettings.screen.presentation` (DualScreen/Remaster), orientação, intervalo e troca de tela. A validação ocorre antes de mutar o layout do host; cenas sem receita mantêm o fallback DualScreen com a disposição definida nas preferências.
- `arkeon-engine::settings_store` já serializa `screen.presentation`, `screen.orientation`, `screen.swap`, `screen.gap` e `screen.integer_scaling` no esquema v1. O teste `round_trips_every_preference_group_and_input_binding` define Remaster e verifica o round-trip. O novo caminho host consome as mesmas preferências, sem adicionar uma opção concorrente.


### BG0 3D no pipeline One Screen

- `arkeon-renderer::hardware_2d::render_display_engine_with_3d` aceita uma saída `G3dFrameBuffer` já rasterizada em 256×192 e a inclui como `RenderedBackground` BG0 com o priority de BG0CNT. Ela passa pelo compositor normal de backgrounds, OBJ, windows, blend e brilho. `Hardware2dRenderer::render_pair_with_main_3d` e `Hardware2dHostSession::render_unified_with_main_3d` expõem a rota ao canvas One Screen.
- Testes sintéticos cobrem BG0 3D visível e BG1 2D em prioridade superior, além da rejeição de dimensões diferentes de 256×192. A etapa não interpreta a FIFO/display list GX nem gera a cena de batalha por si; o framebuffer ainda precisa ser produzido pelo caminho GX/3D do jogo.

## Decodificação do FIFO GX

- [ndsdoc — 3D Geometry Engine](https://ndsdoc.gbadev.net/3d_geometry_engine.html) descreve a FIFO, as command words com até quatro opcodes e a ordenação dos parâmetros.
- [ndsdoc — Matrix Commands](https://ndsdoc.gbadev.net/3d_matrix_commands.html), [Vertex and Polygon Commands](https://ndsdoc.gbadev.net/3d_vertex_polygon_commands.html), [Vital Commands](https://ndsdoc.gbadev.net/3d_vital_commands.html) e [Test Commands](https://ndsdoc.gbadev.net/3d_test_commands.html) fundamentam os comprimentos de parâmetros e a classificação de opcodes.
- [GBATEK](https://archive.ph/Ws1cO) é uma segunda referência técnica para o mapa de comandos. A implementação própria `arkeon-renderer::gx_fifo` valida o enquadramento e preserva os parâmetros, mas ainda não executa a Geometry Engine. O escopo e a matriz de cobertura estão em [GX_FIFO_DECODER.md](GX_FIFO_DECODER.md).

## Execução inicial das matrizes GX

- ndsdoc — [Matrix Commands](https://ndsdoc.gbadev.net/3d_matrix_commands.html) registra os quatro modos, as operações 4×4/4×3/3×3, os campos carregados linha por linha e os casos de posição/direcional.
- ndsdoc — [Geometry Engine](https://ndsdoc.gbadev.net/3d_geometry_engine.html) descreve a FIFO e o envio direto/indireto dos comandos; GBATEK oferece uma referência complementar para a ordem C=M×C e as exceções dos modos 1/2.
- O Arkeon converte a convenção GX para o seu núcleo por vetores-coluna transpondo as matrizes de entrada. O módulo próprio `arkeon-renderer::gx_matrix` ainda não executa comandos de pilha, vértices, iluminação ou texturas. Ver [GX_MATRIX_EXECUTION.md](GX_MATRIX_EXECUTION.md).

## Execução inicial de vértices GX

- [ndsdoc — Vertex and Polygon Commands](https://ndsdoc.gbadev.net/3d_vertex_polygon_commands.html) documenta VTX_16/10, VTX_XY/XZ/YZ, VTX_DIFF, atributos e tipos de primitiva.
- [GBATEK — VTX_DIFF](https://archive.ph/Ws1cO) descreve a codificação signed de 10 bits, a extensão para a coordenada com 12 bits fracionários e o alcance efetivo de aproximadamente ±0,125.
- [melonDS — GPU3D.cpp](https://github.com/melonDS-emu/melonDS/blob/master/src/GPU3D.cpp) é uma implementação pública consultada para comparação de comportamento da Geometry Engine, não uma fonte de código copiado. O Arkeon mantém uma implementação Rust independente. Escopo e limites em [GX_VERTEX_EXECUTION.md](GX_VERTEX_EXECUTION.md).

### Pilhas de matrizes GX e GXSTAT

- [ndsdoc — Matrix Commands](https://ndsdoc.gbadev.net/3d_matrix_commands.html) documenta os tamanhos de pilha por modo, o campo signed de seis bits de POP e os índices de STORE/RESTORE.
- [ndsdoc — 3D Status Registers](https://ndsdoc.gbadev.net/3d_status_registers.html) define GXSTAT em 0x04000600: ponteiro posição/direcional, ponteiro de projeção, busy de pilha, erro sticky, níveis/flags FIFO e campo de IRQ.
- [melonDS — GPU3D.cpp, revisão 3272a349](https://github.com/melonDS-emu/melonDS/blob/3272a3495043a0e763225d6385859962539f326d/src/GPU3D.cpp) foi consultado somente como implementação comparativa para casos de ponteiro/overflow; não houve cópia de código.
- O Arkeon implementa PUSH/POP/STORE/RESTORE e os campos parciais de ponteiro/erro em gx_matrix. A API gx_status_bits() ainda não está conectada ao registrador guest, e os campos busy/FIFO/IRQ permanecem fora do escopo atual. Ver [GX_MATRIX_EXECUTION.md](GX_MATRIX_EXECUTION.md).

### Transporte MMIO da Geometry Engine GX

- [ndsdoc — 3D Geometry Engine](https://ndsdoc.gbadev.net/3d_geometry_engine.html): GXFIFO direto, command words packed, sequência de parâmetros, dummy zero terminal, portas indiretas e fluxo FIFO/PIPE.
- [ndsdoc — 3D Status Registers](https://ndsdoc.gbadev.net/3d_status_registers.html): GXSTAT em 0x04000600, count da FIFO, less-than-half, FIFO-empty, general busy e modo de IRQ.
- [GBATEK — Nintendo DS Technical Info](https://mgba-emu.github.io/gbatek/): complementar para profundidade FIFO/PIPE, portas de comando e comportamento de IRQ. A implementação Arkeon é independente e não incorpora código dessas referências.


## Eidos — run-token, frame e reinicialização (09/12/2026)

- Eidos HEAD consultado: 279f67100a5cc5f2bccd255cd6f02e6a8a8ac4ce.
- Arquivos consultados: docs/boot.md, sdk/os_thread.c e sdk/port_reset.c.
- Contrato observado: exatamente uma OSThread host possui o run-token; a transferência ocorre nos pontos cooperativos de sleep/wakeup/yield e no fim do tratamento de IRQ. A thread idle fornece os frames no halt; o dispatcher entrega IRQ após o callback de frame retornar.
- Contrato de reset observado: parar e recolher as threads do jogo antes de limpar a RAM; preservar o chamador que detém o token; fazer o reinício no ponto seguro do frame. Arkeon conserva seu scheduler Rust e não copia esses módulos C.
- Adaptação em curso: prefixo System de Platinum agora pertence à sessão ARM9 e tem endereço estável. O idle frame pump e NitroMain não devem ser iniciados até que o restante do OS_Init e as condições de parada/teardown estejam ligados.

## NitroSDK — ordem ARM9 de OS_Init (09/12/2026)

- Repositório: https://github.com/ntrtwl/NitroSDK; HEAD consultado: 1302d791946b31809527a343b2c5d84f1c85111d.
- Arquivo: libraries/os/src/os_init.c, função OS_Init sob SDK_ARM9.
- Ordem observada: OS_InitArena, PXI_Init, OS_InitLock, OS_InitArenaEx, OS_InitIrqTable, OS_SetIrqStackChecker, OS_InitException, MI_Init, OS_InitVAlarm, OSi_InitVramExclusive, OS_InitThread, OS_InitReset, CTRDG_Init, CARD_Init, PM_Init e OSi_WaitVCount0.
- O Arkeon usa essa sequência apenas como referência comportamental. Não incorporou o código NitroSDK; o port deve manter serviços host próprios e respeitar as diferenças do perfil Platinum.

## NitroSDK — low-entropy input e MD5 de InitSystem

- NitroSDK HEAD consultado em 09/12/2026: `1302d791946b31809527a343b2c5d84f1c85111d`.
- `libraries/os/src/os_entropy.c::OS_GetLowEntropyData` compõe oito words a partir de VCOUNT, OS tick low, MAC/NVRAM, OSi_TickCounter, vblankCount, GXSTAT, RTC, estado de microfone, touch, WM RSSI e registros de botões.
- `libraries/math/src/dgt.c::MATH_CalcMD5` chama MD5_Init, MD5_Update e MD5_GetHash sobre os 32 bytes recebidos.
- Arkeon implementa o MD5 de forma própria em Rust para o payload fixo de oito words e preserva a serialização little-endian do DS. O teste usa o vetor dos bytes `00..1F` e confere o digest `b4ffcb23737cec315a4a4d1aa2a620ce`, resultando em `preSize=240`.
- Limite: o coletor OS_GetLowEntropyData ainda não está conectado. Não substituir as entradas físicas/NVRAM ausentes por constantes ou por MAC de host; enquanto faltarem as fontes corretas, o diagnóstico usa `preSize=0` declarado como não autêntico.

## DISPSTAT/VCOUNT e temporização de scanlines

- [GBATEK — Nintendo DS Technical Info](https://mgba-emu.github.io/gbatek/) documenta 355 dots por scanline, 256 dots visíveis, 263 linhas por frame, VBlank de status nas linhas 192–261 (não na linha 262), HBlank em todas as linhas, incluindo VBlank, e VCOUNT/LYC com nove bits.
- O mesmo material descreve DISPSTAT[0..2] como flags de status somente leitura, DISPSTAT[3..5] como enables VBlank/HBlank/VCount e o comparador LYC em DISPSTAT[15:8] + [7]. DISPSTAT/VCOUNT são portas do engine principal; não há um conjunto independente equivalente para o engine B.
- Arkeon implementa esses contratos em `DsDisplayMemory::update_scanline_timing`, `GuestMemorySession::update_display_timing` e `GameRuntime::update_platinum_display_timing`. As funções são próprias; nenhuma rotina ou código de GBATEK/libnds foi copiada.

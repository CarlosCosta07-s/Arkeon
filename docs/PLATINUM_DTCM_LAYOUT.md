# Layout DTCM ARM9 de Pokémon Platinum

## Contrato verificado

O layout é derivado das fontes fixadas do build Platinum e NitroSDK, não de endereços host nem de valores típicos de outro port.

- `pret/pokeplatinum` na revisão `79f40c44924565dc1e88a498db9728f633dabe01`, arquivo `platinum.us/main.lsf.in`: `Autoload DTCM` em `0x027E0000` e `StackSize 0 2048`.
- `ntrtwl/NitroSDK` na revisão `eaae40f199c0a8827947afbc33227b6ba2f9d45c`, `include/nitro/hw/ARM9/mmap_global.h`: DTCM de `0x4000` bytes.
- O mesmo NitroSDK, `include/nitro/hw/ARM9/mmap_tcm.h`: área SVC de `0x40` bytes, região reservada de `0x40` bytes e `HW_DTCM_IRQ_STACK_END = HW_DTCM_SVC_STACK`, em `DTCM + 0x3F80`.
- O linker `specfiles/ARM9-TS.lcf.template` define `SDK_IRQ_STACKSIZE = STATIC.IRQSTACKSIZE`; Platinum não define `IrqStackSize` no LSF. O `tools/makelcf/makelcf.h` fixado fornece `DEFAULT_IRQSTACKSIZE = 0x800`, aplicado por `tools/makelcf/container.c`.

## Intervalos calculados

| Região | Intervalo DS | Tamanho |
|---|---:|---:|
| DTCM completo | `0x027E0000..0x027E4000` | 16 KiB |
| System/launcher stack | `0x027E2F80..0x027E3780` | 2 KiB |
| IRQ stack | `0x027E3780..0x027E3F80` | 2 KiB |
| SVC stack + área reservada | `0x027E3F80..0x027E4000` | 128 B |

O layout calculado valida o maior endereço residente das entradas copy/autoload e BSS contra o início da system stack. A lower bound da arena DTCM é um candidato alinhado derivado de metadados; não substitui um símbolo de link final.

## Estado e próximo passo

A preparação do bootstrap materializa o backing DTCM a partir da imagem ARM9 junto com o layout calculado. `PlatinumMainArenaPreparation::install_dtcm` aloca a janela completa de 16 KiB no endereço DS fixo e instala os bytes materializados na `GuestMemorySession`.

O diagnóstico `--prepare-os-init` usa esse backing em uma sessão guest temporária e executa o prefixo host até `OS_InitIrqTable` e o checker da pilha IRQ. Isso comprova o contrato do prefixo nessa sessão de diagnóstico; **não** significa que o runtime do jogo já mantém a sessão DTCM persistente durante os frames nem que o código C original chama os símbolos do checker.


## Diagnóstico do mapeamento DTCM

O comando `--prepare-main-arena` cria agora uma sessão guest de diagnóstico limitada a 16 KiB, instala o backing DTCM preparado em `0x027E0000` e lê as extremidades do intervalo pelo caminho público de acesso guest. A sessão é temporária e pertence somente ao diagnóstico; o runtime ainda precisará instalar a mesma região na sessão persistente do jogo antes de executar OS_Init.


## Pré-condição para OS_Init

`initialize_platinum_os_init_foundation` agora lê a janela DTCM ARM9 completa de 16 KiB antes de tocar na Main Arena ou em PXI. A ausência de qualquer parte do mapeamento retorna `DtcMemoryNotMapped`, preservando a ordem segura: carregar o DTCM com os dados autoload/BSS da imagem antes de iniciar as rotinas OS que usam as stacks.


### Subetapa 1.17 — Checker da pilha IRQ ARM9 no DTCM (07/12/2026)

Contrato conferido em `libraries/os/src/os_interrupt.c` e `include/nitro/os/common/thread.h` do NitroSDK fixado:

- [x] Instalar marcador inferior em `0x027E3F7C` e marcador superior em `0x027E3780`.
- [x] Usar os magic values ARM9 originais `0xFDDB597D` e `0x7BF9DD5B`.
- [x] Reproduzir os status `OS_STACK_NO_ERROR/OVERFLOW/ABOUT_TO_OVERFLOW/UNDERFLOW` e a prioridade de consulta do SDK.
- [x] Implementar `set_platinum_irq_stack_warning_offset` com estado isolado por `GuestMemorySession`, marcador `0x597DFBD9`, offset não zero, alinhado a quatro bytes e menor que `0x800`.
- [x] Inserir a inicialização e a consulta do checker logo após `OS_InitIrqTable` no prefixo host.
- [x] Adicionar regressões para endereços, prioridade de status, validação do offset e isolamento entre sessões.
- [ ] Exportar os símbolos C equivalentes a `OS_SetIrqStackChecker`, `OS_SetIrqStackWarningOffset` e `OS_GetIrqStackStatus` ligados à sessão ativa.
- [ ] Ligar o checker ao runtime persistente do jogo, em vez da sessão temporária do diagnóstico.
- [ ] Ligar `OS_InitException` e `MI_Init` na ordem Nitro antes de avançar para VAlarm/VRAM.

A API de warning offset atual é um serviço Rust por sessão; ela ainda não é o símbolo C original do NitroSDK. O prefixo de diagnóstico também não chama o restante de `OS_Init`.

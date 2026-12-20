# Memória guest e propriedade por sessão

## Objetivo

O Arkeon representa endereços de 32 bits do Nintendo DS sem reinterpretá-los como ponteiros host. O mapa traduz intervalos guest para backing de bytes validado, sem expor endereços nativos e sem permitir leituras/escritas que atravessem limites de região.

## Mapa de regiões

O módulo arkeon_engine::guest_memory contém:

- GuestAddress: endereço guest u32;
- GuestAddressRange: intervalo semiaberto validado, podendo terminar exatamente em 2^32;
- GuestMemoryRegionId: identidade opaca e monotônica;
- GuestMemoryDomain: espaço de endereços ARM9 ou ARM7;
- GuestMemoryMap: mapa ordenado de regiões não sobrepostas, com backings emprestados ou próprios;
- GuestMemorySession: memória pertencente a uma sessão, com mapas independentes ARM9/ARM7, backings próprios, alocação zerada e limites explícitos.

GuestMemorySession mantém um mapa de 32 bits separado para cada processador. Assim, o mesmo valor numérico de endereço pode representar dados diferentes nos espaços ARM9 e ARM7 sem colidir. Os IDs de região são interpretados dentro do domínio correspondente; operações de alocação, leitura, escrita, consulta e liberação exigem que o domínio seja informado.

map_region mantém o contrato de empréstimo anterior. map_owned_region transfere um Vec para o mapa; allocate_owned_region cria um backing zerado. unmap_region devolve somente backings emprestados, enquanto unmap_owned_region devolve somente vetores próprios. Isso evita confundir lifetimes de slices emprestadas com propriedade de memória da sessão.

GuestMemorySession exige limites de bytes totais e por região na construção. allocate_region valida o endereço guest no domínio selecionado, rejeita sobreposições dentro daquele espaço, aplica os limites compartilhados de memória e só atualiza o contador depois que a alocação e o registro terminam. release_region devolve o vetor e atualiza a contabilidade. Ao descartar a sessão, todos os vetores que ainda estiverem mapeados são liberados pelo Rust.

As leituras e escritas de bytes e palavras little-endian são feitas sobre a mesma memória tanto para backings próprios quanto emprestados. Cada acesso precisa caber integralmente em uma região; mesmo regiões adjacentes não são fundidas implicitamente.

## Limites e segurança

A sessão separa os mapas ARM9/ARM7, mas ainda não declara o mapa físico completo do DS. Não define capacidades de Main RAM/MainEx, ITCM/DTCM, WRAM, VRAM, paleta, OAM ou registradores. Esses intervalos só deverão ser declarados quando o perfil de memória de Platinum e os callsites integrados estiverem auditados.

A memória própria é backing de dados, não uma região executável. O mapa não converte GuestAddress em ponteiro host, não executa bytes ARM, não invoca callbacks e não implementa cache de instruções ou DMA. Nenhuma permissão de execução é concedida.

O módulo guest_archive usa o mapa emprestado para acessar o wire FsArchiveWire; o NitroFsGuestContext também compõe a sessão NitroFS e o mapa guest emprestado existente. GuestMemorySession oferece armazenamento de dados próprio para as futuras memórias persistentes e overlays dos dois processadores, mas ainda não substitui o bootstrap NitroSDK nem o wire ABI C.

## Testes sintéticos

Os testes cobrem limites de leitura/escrita, little-endian, regiões adjacentes, overflow de u32, backings emprestados e próprios, inicialização zerada, limites por região/totais, sobreposição, liberação, contabilização e isolamento dos mapas ARM9/ARM7. Nenhuma ROM, firmware ou dado extraído é necessário.

## Backing host alinhado e resolução de ponteiros

Os backings próprios agora são reservados com endereço base estável e alinhamento de 64 bytes. O mapa oferece `resolve_host_pointer(address, access_size, required_alignment)`, que verifica o intervalo completo em uma única região e valida o alinhamento solicitado antes de devolver um `NonNull<u8>`.

O ponteiro permanece estável quando outras regiões são inseridas ou o vetor de descritores do mapa é reordenado, pois o armazenamento de bytes fica numa alocação separada. A remoção, substituição ou destruição da região invalida o ponteiro. Backings emprestados continuam permitidos, mas só são aceitos por esse resolvedor quando o endereço efetivo satisfaz o alinhamento solicitado.

**Limite desta etapa:** este é apenas o primitivo de resolução de um backing comum. Ainda não existe o tradutor C de endereços DS, o binding por thread/domínio, o mapa físico completo do ARM9/ARM7 ou o roteador de MMIO para ponteiros. Registradores, VRAM, palette, OAM e buffers de dispositivos não podem ser tratados como RAM genérica. Antes de ligar chamadas C, o adaptador deverá manter o run-token exclusivo, impedir acessos Rust concorrentes aos bytes e resolver MMIO por serviços específicos.

### Estado de validação deste incremento

Em 07/12/2026, o backing alinhado e o resolvedor de ponteiro foram adicionados ao mapa guest. A primeira execução da CI parou na verificação de formatação antes da compilação; os trechos apontados pelo rustfmt foram ajustados no commit seguinte. A aprovação de testes, Clippy, ABI e compilação Android permanece pendente até a execução da CI sobre a revisão formatada.

## Resolução de ponteiros no nível da sessão

`GuestMemorySession::resolve_host_pointer` aplica um segundo nível de proteção: recusa a janela de I/O `0x04000000..0x05000000`, a janela CPU da VRAM, os espelhos de palette/OAM, o buffer de entrada compartilhado, OSSystemWork e a área de locks/PXI. Só depois dessa classificação delega ao resolvedor do mapa ARM9/ARM7.

Esse método ainda **não é uma exportação C** e não transforma a sessão em um mapa DS completo. Ele apenas impede que uma região especializada seja confundida com RAM comum quando o futuro binding C solicitar um ponteiro. Os testes cobrem RAM alinhada e recusas em registradores, VRAM, palette, OAM, input, system work e locks.

## Ponte C de endereços DS e backings gráficos

A fronteira C/Rust possui agora o símbolo `Arkeon_DsPtr(address, access_size, required_alignment)`, declarado em `crates/pokeplatinum/shims/arkeon/ds_address.h` e incluído pelo shim Nitro. O binding `GuestMemorySession::bind_ds_address_c_api(domain)` seleciona a sessão e o domínio ARM9/ARM7 por thread. O guarda é não transferível entre threads e mantém o borrow exclusivo da sessão; o ponteiro retornado só pode ser usado enquanto o binding que o originou permanecer ativo.

O resolvedor segue esta ordem:

1. Para regiões normais de RAM, exige que o intervalo inteiro esteja em um único backing de dados mapeado e que endereço e ponteiro host satisfaçam o alinhamento informado pelo tipo C.
2. Para palette RAM e OAM do ARM9, resolve para os arrays físicos já mantidos por `DsDisplayMemory`, os mesmos usados ao produzir snapshots para o renderer. Endereços espelhados são aceitos, mas um único acesso que atravesse o fim físico do array é recusado em vez de devolver um ponteiro que não represente bytes contíguos.
3. Para VRAM do ARM9, consulta a tabela CPU de páginas de 16 KiB construída pelos registradores VRAMCNT. Acessos em Main BG/OBJ, Sub BG/OBJ ou LCDC só recebem ponteiro quando todas as páginas do intervalo estão mapeadas e os offsets físicos são consecutivos. Uma janela sem banco, um intervalo fragmentado ou um alinhamento impossível retorna `NULL`.
4. Registradores MMIO, incluindo VRAMCNT, continuam fora do tradutor genérico. Permanecem no dispatcher de serviços, onde permissões e efeitos colaterais podem ser preservados. ARM7 não recebe ponteiros dos dispositivos gráficos exclusivos do ARM9.

A implementação do backing físico VRAM utiliza armazenamento host alinhado a 64 bytes, com endereço estável durante a vida do dispositivo. Os snapshots continuam sendo cópias explícitas; a resolução de ponteiro não converte o renderer em proprietário do backing.

### Verificação e limites restantes

A fixture sintética C em `crates/ffi-probe/src/ds_address_abi_probe.c` chama o símbolo exportado e escreve em RAM, palette, OAM e VRAM pelas janelas Main BG e LCDC, incluindo remapeamento VRAMCNT que preserva o mesmo backing físico. Os testes verificam que os bytes aparecem no backing/snapshot da própria sessão, recusam intervalos sem mapeamento ou não contíguos e recusam o acesso gráfico pelo domínio ARM7.

**Isto ainda não significa que o código original de Platinum use a ponte.** O shim declara a ABI, mas os casts de ponteiro das unidades upstream não foram reescritos de forma sistemática, `src/system.c` e `src/main.c` ainda não são compilados/ligados como unidades nativas completas, e MMIO/GX/MI precisam continuar sendo implementados como serviços reais. Um ponteiro não pode ser armazenado por um callback/serviço assíncrono nem usado depois que seu guarda deixa de estar ativo. A integração de sessão persistente precisa manter esse contrato durante o código C nativo e sincronizar a captura do renderer nos limites seguros de frame.

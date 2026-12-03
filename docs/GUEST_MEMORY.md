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

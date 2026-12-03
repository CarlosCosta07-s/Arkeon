# Memória guest e propriedade por sessão

## Objetivo

O Arkeon representa endereços de 32 bits do Nintendo DS sem reinterpretá-los como ponteiros host. O mapa traduz intervalos guest para backing de bytes validado, sem expor endereços nativos e sem permitir leituras/escritas que atravessem limites de região.

## Mapa de regiões

O módulo arkeon_engine::guest_memory contém:

- GuestAddress: endereço guest u32;
- GuestAddressRange: intervalo semiaberto validado, podendo terminar exatamente em 2^32;
- GuestMemoryRegionId: identidade opaca e monotônica;
- GuestMemoryMap: mapa ordenado de regiões não sobrepostas, com backings emprestados ou próprios;
- GuestMemorySession: memória pertencente a uma sessão, com backings próprios, alocação zerada e limites explícitos.

map_region mantém o contrato de empréstimo anterior. map_owned_region transfere um Vec para o mapa; allocate_owned_region cria um backing zerado. unmap_region devolve somente backings emprestados, enquanto unmap_owned_region devolve somente vetores próprios. Isso evita confundir lifetimes de slices emprestadas com propriedade de memória da sessão.

GuestMemorySession exige limites de bytes totais e por região na construção. allocate_region valida o endereço guest, rejeita regiões sobrepostas, aplica os dois limites e só atualiza o contador depois que a alocação e o registro terminam. release_region devolve o vetor e atualiza a contabilidade. Ao descartar a sessão, todos os vetores que ainda estiverem mapeados são liberados pelo Rust.

As leituras e escritas de bytes e palavras little-endian são feitas sobre a mesma memória tanto para backings próprios quanto emprestados. Cada acesso precisa caber integralmente em uma região; mesmo regiões adjacentes não são fundidas implicitamente.

## Limites e segurança

A sessão não escolhe um mapa físico completo do DS. Ainda não define capacidades de Main RAM/MainEx, ITCM/DTCM, WRAM, VRAM, paleta, OAM ou registradores. Esses intervalos só deverão ser declarados quando o perfil de memória de Platinum e os callsites integrados estiverem auditados.

A memória própria é backing de dados, não uma região executável. O mapa não converte endereços guest em ponteiros host, não executa bytes ARM, não invoca callbacks e não implementa cache de instruções ou DMA. Nenhuma permissão de execução é concedida.

O módulo guest_archive usa o mapa para acessar o wire FsArchiveWire; o NitroFsGuestContext também compõe a sessão NitroFS e o mapa guest emprestado existente. O novo GuestMemorySession oferece o armazenamento com propriedade para a futura memória persistente do jogo e para overlays de dados, mas ainda não substitui o bootstrap NitroSDK nem o wire ABI C.

## Testes sintéticos

Os testes cobrem limites de leitura/escrita, little-endian, regiões adjacentes, overflow de u32, backings emprestados e próprios, inicialização zerada, limites por região/totais, sobreposição, liberação e contabilização. Nenhuma ROM, firmware ou dado extraído é necessário.

# Guest memory map

## Objetivo

O Arkeon executa componentes do jogo em um processo host de 64 bits, mas várias estruturas NitroSDK carregam endereços guest de 32 bits. Esses valores não podem ser reinterpretados como ponteiros nativos. O mapa guest fornece uma tradução delimitada entre um endereço do jogo e um backing host emprestado, sem expor ponteiros.

## Implementação

O módulo `arkeon_engine::guest_memory` contém:

- `GuestAddress`: valor de endereço guest u32;
- `GuestAddressRange`: intervalo semiaberto validado, cujo limite final pode ser exatamente `0x1_0000_0000`;
- `GuestMemoryRegionId`: identidade opaca e monotônica de uma região;
- `GuestMemoryMap`: mapa ordenado de regiões não sobrepostas, cada uma respaldada por uma fatia mutável emprestada.

`map_region` rejeita backing vazio, overflow do espaço de 32 bits e regiões sobrepostas. `read` e `write` validam o intervalo inteiro antes de copiar bytes; uma operação não pode cruzar a fronteira de uma região, ainda que duas regiões estejam adjacentes. `read_u16_le`, `read_u32_le`, `write_u16_le` e `write_u32_le` fornecem acesso little-endian para campos wire sem expor referências ou ponteiros ao backing. O mapa não exige alinhamento artificial para a cópia de bytes; a validação de alinhamento de estruturas pertence ao consumidor ABI. O backing permanece emprestado enquanto o mapa existir.

## Segurança e limites atuais

O mapa não converte `GuestAddress` em ponteiro host, não usa `unsafe`, não cria memória guest e não escolhe por conta própria as regiões de Main RAM, MainEx, ITCM, DTCM ou VRAM. O bootstrap futuro precisa registrar backing real do runtime e manter sua sincronização.

Esta entrega é uma primitiva segura e testável para a futura borda C de `FSArchive`/`FSFile`; não conecta ainda a memória do guest ao `NitroFsArchiveSession`, não constrói o objeto archive `rom` e não exporta símbolos NitroSDK. A estrutura e os offsets de `FSArchive` precisam continuar sendo confirmados a partir do perfil de SDK usado por Pokémon Platinum antes de qualquer acesso de campo.

## Testes sintéticos

Os testes cobrem leitura/escrita em offsets, identidade/intervalo mapeado, rejeição de sobreposição, endereço não mapeado, acesso que cruza o limite entre regiões adjacentes, overflow no topo de u32, acesso de comprimento zero no limite exclusivo de uma região e leitura/escrita de palavras little-endian.

Nenhuma ROM, firmware ou dado extraído do jogo é usado.

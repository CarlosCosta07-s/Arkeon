# Runtime de overlays: preparação, memória guest e vínculo por sessão

## Referência funcional consultada

Em 03/12/2026, o HEAD observado de Project-Holon/eidos/main era 6221f66a49f0d913c3367f2fb8fb079c5deea1c2. Foram consultados somente os contratos públicos descritos em docs/boot.md, docs/runtime.md e docs/files.md.

A documentação descreve o boot real por NitroMain, o espaço de endereços DS, os serviços de sistema host e a gestão de overlays compilados para o host, com carga de imagem/BSS, substituição de regiões residentes e inicializadores. Arkeon adapta os princípios ao layout e aos callsites de Pokémon Platinum com implementação própria; nenhum código, ferramenta, asset ou estrutura interna do Eidos foi reutilizado.

## Implementação do Arkeon

NdsOverlayImagePlan valida a imagem descomprimida, o tamanho RAM, o BSS e os offsets de inicialização estática. map_staged_overlay continua disponível para backings emprestados e registra a imagem + BSS no GuestMemoryMap.

GuestMemorySession mantém domínios ARM9 e ARM7 separados, compartilhando limites de capacidade da sessão. map_staged_overlay_in_session seleciona o mapa a partir do processador do overlay, valida o estágio antes de alocar, cria uma região zerada no endereço guest declarado, copia os bytes preparados e devolve OverlayMemoryBinding. O vínculo guarda o processador e só pode liberar a região no domínio correspondente. A memória permanece em armazenamento de dados e não executa código ARM.

Ambos os caminhos compartilham a mesma validação:
- recusam a flag AUTH enquanto o verificador HMAC exigido pelo perfil não existir;
- conferem o tamanho exato de imagem + BSS;
- validam a faixa BSS e exigem que ela contenha somente zeros;
- validam os offsets estáticos dentro da imagem inicializada e alinhados a quatro bytes;
- validam o endereço guest e rejeitam sobreposição no mapa do processador;
- no caminho de sessão, aplicam limites de memória antes da alocação.

## Limites explícitos

Esta etapa é propriedade e residência de dados por sessão, não um loader executável. Ela ainda não:
- escolhe o mapa físico completo ou as capacidades de Main RAM/MainEx de cada processador;
- compila as unidades C de overlays de Platinum para o host nem associa IDs de tabela aos módulos resultantes;
- executa ARM9/ARM7 ou interpreta instruções;
- verifica HMAC de overlays AUTH;
- chama inicializadores ou destrutores estáticos;
- aplica relocations, permissões de execução, cache de instruções/dados, DMA ou sincronização de código;
- implementa callbacks FS de carga/descarga, NitroMain, scheduler ou produtor de VBlank da plataforma.

A suíte sintética também comprova a residência simultânea de overlays ARM9 e ARM7 no mesmo endereço numérico: ambos podem compartilhar o mesmo ID local de região, conservar bytes distintos e ser liberados independentemente sem afetar o outro processador.

A presença de uma região de dados residente não significa que o overlay possa ser chamado. O próximo marco depende do perfil de memória Platinum auditado, da integração das fontes autorizadas de overlay compiladas para host e do ciclo de vida Nitro completo. O boot só será considerado iniciado depois que o fluxo real de NitroMain avançar por chamadas nativas verificadas e serviços host testados.

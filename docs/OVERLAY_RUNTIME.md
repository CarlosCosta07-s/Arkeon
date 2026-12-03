# Runtime de overlays: preparação e mapeamento guest

## Referência funcional consultada

Em 03/12/2026, o Eidos foi consultado na branch main, HEAD 6221f66a49f0d913c3367f2fb8fb079c5deea1c2, especialmente docs/boot.md e docs/runtime.md.

A referência documenta o boot real conduzido por NitroMain, a espera da thread principal em OS_WaitIrq, a entrega de VBlank pelo OS host e a distinção entre memória guest, serviços OS e código do jogo compilado para host. Os overlays fazem parte do caminho após a primeira etapa do boot. O Arkeon adapta esses princípios para Platinum com código próprio; nenhum código, ferramenta, asset ou formato interno do Eidos foi reutilizado.

## Implementação do Arkeon

arkeon_engine::overlay_runtime::map_staged_overlay liga um NdsOverlayStagedImage, produzido pelo leitor NitroFS, a uma região de backing fornecida pelo runtime e registrada em GuestMemoryMap.

Antes de registrar a região, a operação:

- recusa overlays com a flag AUTH ativa, pois o verificador HMAC exigido por determinados perfis ainda não existe;
- confere que o estágio contém exatamente ram_size + bss_size;
- exige que o backing possua a mesma capacidade;
- confirma que a faixa BSS corresponde ao final declarado da imagem e contém somente zeros;
- valida os offsets dos inicializadores estáticos, quando presentes, dentro da imagem inicializada e com alinhamento de quatro bytes;
- valida o endereço guest e a ausência de sobreposição com outras regiões.

Somente depois que GuestMemoryMap aceita a faixa, os bytes são copiados para o backing. O retorno OverlayMemoryBinding identifica o processador, o ID, o intervalo guest e os offsets estáticos ainda não invocados. Consumir o vínculo com unmap retira a região e devolve o mesmo backing ao proprietário.

GuestMemoryMap::unmap_region é uma operação complementar segura: devolve a fatia originalmente emprestada e não converte endereços guest em ponteiros host.

## Limites explícitos

Esta etapa é uma integração de memória de dados, não um loader executável. Ela não:

- executa ARM9/ARM7 ou interpreta instruções;
- define permissões de execução para páginas;
- verifica HMAC de overlays AUTH;
- chama inicializadores ou destrutores estáticos;
- implementa callbacks de carregamento/descarregamento, cache de instruções/dados ou sincronização de código;
- registra overlays, resolve código externo ou liga os símbolos de pret/pokeplatinum;
- implementa NitroMain, scheduler, thread switching, IPC, DMA ou o produtor de VBlank da plataforma.

A presença do mapeamento não significa que um overlay já possa ser chamado. O próximo marco depende de uma memória guest estável de sessão, ABI C compatível com o código de Platinum, política de autenticação correta e ciclo de vida de overlay auditado. O boot só será considerado iniciado depois que o fluxo real de NitroMain avançar por chamadas C originais e serviços host verificados.
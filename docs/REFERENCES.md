# Referências técnicas e limites de utilização

A hierarquia de referências do Arkeon está definida: **Eidos é a referência principal de arquitetura; pret/pokeplatinum é a fonte técnica candidata do jogo-alvo; OpenPlatinum é uma referência complementar de sistemas e formatos.** O reaproveitamento de código é seletivo: somente componentes com licença explícita e após auditoria técnica e de dependências.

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

**Licença e limite:** o repositório Eidos declara MIT. Arkeon reutiliza apenas um subconjunto genérico das primitivas de memória MI, isolado em crates/ds-sdk-compat e com o aviso MIT preservado. Isso não inclui código de gameplay, assets, renderer ou serviços ARM7 dependentes do modelo de memória de Black. Cada novo arquivo será avaliado individualmente. A revisão exata e os arquivos usados estão em SDK_REUSE.md.

## pret — pokeplatinum (fonte técnica candidata do jogo)

**Repositório:** https://github.com/pret/pokeplatinum  
**Tipo:** descompilação em andamento de Pokémon Platinum.

O ZIP fornecido nesta conversa contém a árvore de fontes e documentação do projeto. O README a descreve como uma descompilação WIP e informa duas revisões americanas. O sistema de build incluído usa uma toolchain Metrowerks e dependências NitroSDK/NitroSystem/NitroWiFi/NitroDWC para produzir uma ROM DS; não é uma build nativa para PC ou Android.

Essa diferença é central: para seguir o caminho do Eidos, Arkeon precisará de uma configuração hospedeira separada, selecionar unidades que possam ser compiladas para o host e substituir os serviços de hardware/OS necessários por implementações próprias.

**Licença:** no momento da inspeção do repositório e do ZIP fornecido, o GitHub não indicava uma licença geral e não havia arquivo LICENSE na raiz do arquivo. Isso não é autorização de uso. Portanto, nenhuma fonte desse projeto será copiada ou incorporada ao Arkeon até que os termos de uso e a permissão para integração estejam esclarecidos.

O ZIP fornecido corresponde à árvore de fontes consultada, mas seu conteúdo não será armazenado no repositório Arkeon. A ROM do usuário também não será versionada.

## OpenPlatinum (referência complementar)

**Repositório:** https://github.com/shinzarou-eng/OpenPlatinum  
**Tipo:** engine nativo de Pokémon Platinum em C++17, SDL3 e OpenGL.

Pontos úteis para pesquisa:

- leitura de FAT/FNT, NitroFS e arquivos NARC;
- estrutura de mapas, colisão, scripts e texto;
- modelos, texturas e recursos do Nintendo DS;
- inventário de sistemas de jogo e formas de verificar cobertura funcional;
- diagnóstico de execução por subsistema.

**Licença e limite:** o repositório declara MIT, mas ainda não há código do OpenPlatinum transplantado para Arkeon. Ele segue como referência complementar; qualquer reutilização futura será pontual, com licença, dependências e proveniência registradas. A arquitetura central continuará sendo o port nativo baseado na descompilação.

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

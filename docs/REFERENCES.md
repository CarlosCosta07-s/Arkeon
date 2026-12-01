# Referências técnicas e limites de utilização

As referências abaixo orientam decisões de arquitetura e pesquisa. Elas não autorizam copiar código, ativos ou dados de jogo para Arkeon. Cada implementação será escrita de forma independente, com documentação de origem para fatos técnicos e testes próprios.

## Project Holon — Eidos

**Repositório:** https://github.com/Project-Holon/eidos  
**Tipo:** port nativo de Pokémon Black/White, construído sobre a decompilação Aletheia.

Pontos úteis para estudar:

- separação entre código de jogo, camada compatível com serviços do DS e hardware gráfico/áudio;
- distinção entre runtime, frame loop, scheduler, renderização e camada de plataforma;
- carregamento da ROM fornecida pelo usuário e armazenamento de saves em diretórios próprios do sistema;
- suporte documentado a Windows, macOS, Linux, Android e iOS;
- testes headless para partes do runtime.

**Limite:** Eidos é de Pokémon Black/White e compila código decompilado correspondente ao jogo original. Arkeon é uma reimplementação independente de Platinum: não copiará seus fontes, shims nem seu mecanismo de compilação de código de jogo.

## OpenPlatinum

**Repositório:** https://github.com/shinzarou-eng/OpenPlatinum  
**Tipo:** reimplementação nativa de Pokémon Platinum em C++17, SDL3 e OpenGL.

Pontos úteis para estudar:

- reconstrução de um motor a partir dos formatos do cartucho;
- organização por subsistemas, como mapas, colisão, scripts, textos, modelos, áudio, batalhas e menus;
- uso de uma VM própria para eventos do jogo;
- tratamento de dados em tempo de execução a partir da ROM do usuário;
- documentação do estado e da cobertura funcional por subsistema.

**Limite:** a implementação publicada é C++17 e sua documentação lista builds para Windows e macOS; isso não comprova suporte Android. Arkeon usará Rust e terá camadas de plataforma próprias. Não copiará seu código ou recursos.

## pret — pokeplatinum

**Repositório:** https://github.com/pret/pokeplatinum  
**Tipo:** projeto de descompilação de Pokémon Platinum para Nintendo DS.

O ZIP fornecido durante esta conversa contém documentação técnica sobre formatos e sistemas, além da árvore da descompilação. A referência será usada para entender comportamento, nomes de subsistemas e formatos. O conteúdo da descompilação não será incorporado ao Arkeon.

O README do projeto informa identificadores SHA-1 das revisões americanas Rev. 0 e Rev. 1. O arquivo fornecido pelo usuário foi verificado localmente como `CPUE`, revisão 1, e seu SHA-1 (`0862ec35b24de5c7e2dcb88c9eea0873110d755c`) corresponde ao identificador publicado para a Rev. 1. Esse hash é usado apenas para identificar a amostra fornecida; o arquivo não é armazenado no projeto.

**Limite:** o repositório de descompilação não é um motor nativo multiplataforma pronto. Suas fontes e dados não serão copiados. Os documentos técnicos serão tratados como referência de comportamento e formato.

## Regra de proveniência

Toda funcionalidade baseada em observação externa deve registrar:

- documento ou especificação consultada;
- formato, sistema ou comportamento observado;
- como a implementação Arkeon foi escrita independentemente;
- testes sintéticos que confirmam a interpretação.

Uma semelhança arquitetural não deve ser descrita como código compartilhado ou compatibilidade comprovada.

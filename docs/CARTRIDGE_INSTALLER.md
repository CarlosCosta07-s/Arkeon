# Instalador local de dados Pokémon Platinum

## Escopo implementado

O serviço `arkeon_engine::cartridge_install::install_platinum_data` transforma as entradas da FAT/NitroFS do cartucho que o usuário selecionou em uma árvore privada de dados, pronta para ser apontada pelo VFS.

A primeira versão extrai:
- arquivos com caminho no FNT, mantendo sua hierarquia NitroFS;
- entradas FAT sem nome no FNT, preservadas em `_fat/<file-id>.bin`;
- arquivos vazios e arquivos grandes, sem carregar o cartucho ou cada arquivo inteiro em RAM.

A leitura é feita por janelas de até 64 KiB, usando `NitroFs::read_file_range_by_id`. A ROM física permanece no caminho escolhido pelo usuário e não é copiada para a cache.

## Fluxo

1. Avalia o cartucho (CRC, código de jogo, tamanho físico, FAT/FNT, overlays e fingerprint).
2. Rejeita imagens danificadas ou códigos não suportados. Uma imagem Platinum estruturalmente válida, mas sem fingerprint catalogado, pode ser extraída e continua explicitamente não verificada.
3. Deriva a identidade da cache a partir de versão do formato, código, revisão e SHA-1 da imagem completa.
4. Adquire um bloqueio do sistema operacional para evitar duas extrações concorrentes da mesma imagem.
5. Cria uma pasta temporária exclusiva no mesmo volume da cache.
6. Copia cada entrada FAT em fluxo, calcula SHA-1 por arquivo e emite eventos de progresso.
7. Grava um manifesto versionado e sincronizado.
8. Publica a pasta final por rename, somente depois de todos os arquivos e o manifesto estarem completos.

O diretório temporário é removido automaticamente em erro ou cancelamento. O bloqueio é mantido por um arquivo aberto; o sistema operacional o libera se o processo terminar inesperadamente. O pequeno arquivo de lock pode permanecer na raiz do cache.

## Cache e recuperação

O nome da instalação contém a versão do formato, código de jogo, revisão e fingerprint da imagem. O manifesto `arkeon-data-cache.tsv` contém identidade da imagem, quantidade e tamanho total dos arquivos e, para cada entrada FAT, File ID, tamanho, SHA-1 e caminho codificado em hexadecimal. A versão 2 também registra `overlay_count` e uma linha para cada overlay ARM9/ARM7: processador, ID, endereço/tamanho RAM, BSS, limites dos inicializadores estáticos, File ID, tamanho comprimido e flags. O File ID liga o registro do overlay à entrada FAT e ao SHA-1 já registrado para o payload extraído; nenhum binário ARM é convertido ou executado como módulo host.

Ao encontrar a mesma cache, o serviço confere:
- tipo do diretório e do manifesto, recusando links simbólicos;
- versão e identidade da imagem no manifesto;
- unicidade de File IDs e caminhos;
- tamanho e SHA-1 de cada arquivo;
- igualdade exata do conjunto de arquivos da pasta `data/` com os caminhos listados;
- ausência de links simbólicos e de entradas inesperadas.

Uma cache ausente, incompleta, adulterada ou com arquivos adicionais não é apagada nem reparada automaticamente: é recusada com erro explícito, preservando os dados existentes para investigação ou recuperação manual.

SHA-1 é usado como identificador compatível com inventários legados e como detecção de divergência acidental. Não é prova criptográfica resistente a colisões, autenticação nem confirmação da origem oficial da ROM. O catálogo oficial de fingerprints permanece vazio até que a procedência de cada entrada seja auditada.

## CLI

A extração pode ser exercitada pelo comando:

```text
arkeon <cartucho.nds> --extract-data <cache-root>
```

A pasta `cache-root` é explícita nesta fase. O chamador/launcher deverá escolher um diretório privado e apropriado à plataforma. O comando informa progresso em percentuais e, ao terminar, mostra:
- código e revisão identificados;
- SHA-1 da imagem;
- quantidade de arquivos e bytes;
- caminho da cache;
- caminho `data/` para configurar como raiz de dados do VFS;
- se a cache foi reutilizada.

O comando apenas prepara os dados. Não inicializa ARM9, não compila overlays, não cria um processo de jogo e não inicia Pokémon Platinum.

## Limites conhecidos e próximas etapas

A avaliação do cabeçalho agora valida as regiões físicas ARM9/ARM7, os endereços de carga e os pontos de entrada antes de aceitar o cartucho para instalação. Esses descritores são metadados de boot; o instalador não copia os executáveis ARM para a cache nem os executa no host. O código do jogo deve ser compilado como módulo nativo a partir da fonte de Pokémon Platinum autorizada, conforme a política de integração.

Ainda não estão integrados ao cache:
- inventário persistente das tabelas e dos payloads de overlays como entradas verificadas da instalação;
- banner, áreas DSi e outras regiões opcionais do cartucho;
- dados derivados BLZ necessários a algum subsistema nativo;
- associação verificável entre IDs de overlays do cartucho e unidades de código host compiladas.

Também permanecem pendentes um assistente gráfico, seleção por descritor/content URI no Android, estimativa de espaço livre, política de retenção/remoção de instalações, movimentação de cache entre volumes, reparo assistido e conexão automática da raiz extraída ao bootstrap.

A conclusão desta etapa significa somente que a camada inicial NitroFS é extraída e verificada localmente. Ela não significa que o instalador completo ou o boot do jogo estejam concluídos.

## Testes automatizados

A CI usa cartuchos sintéticos criados nos testes. Eles exercitam:
- extração de arquivo nomeado e de entrada FAT sem nome;
- arquivo vazio;
- manifesto e publicação da cache;
- segunda execução com reutilização após verificação integral;
- alteração de arquivo cacheado e recusa de reutilização;
- cancelamento com remoção de staging;
- recusa de CRC inválido antes da publicação.

Nenhuma ROM real, asset extraído ou hash de ROM é enviado à CI.


## Catálogo de overlays

A versão 2 do manifesto conserva os metadados das tabelas ARM9 e ARM7. A ordem das linhas segue primeiro a tabela ARM9 e depois a ARM7, preservando a ordem original de cada tabela. O identificador do overlay é tratado como chave junto ao processador, não como índice sequencial. Cada registro liga o seu `file_id` à entrada FAT correspondente, que por sua vez possui caminho e SHA-1 no manifesto normal de arquivos.

Os payloads continuam sendo arquivos de dados extraídos por FAT. O catálogo não os carrega para RAM nem executa instruções ARM. Também não afirma que um overlay já tenha sido ligado a uma unidade host. Essa associação exige uma etapa separada que inventarie os fontes de overlay presentes na revisão autorizada de `pret/pokeplatinum`, fixe a correspondência entre IDs e módulos compilados e verifique os símbolos/relocações necessários no build host.

Caches da versão anterior não são modificadas. A mudança de formato cria uma chave `cache-v2`; versões anteriores permanecem intactas para remoção ou migração explícita em etapa futura.


## Fontes para módulos host

A relação simbólica entre seções de linker e unidades-fonte da revisão Platinum fixada está inventariada em [docs/OVERLAY_SOURCE_INVENTORY.md](OVERLAY_SOURCE_INVENTORY.md) e carregável por `arkeon_pokeplatinum::overlay_catalog::OverlaySourceCatalog`. O catálogo é baseado no LSF ARM9; ele mantém nomes simbólicos e posição LSF, não IDs numéricos presumidos. A associação com os IDs da tabela extraída continua pendente até que os artefatos de link apropriados sejam auditados. Nenhum dos fontes de overlay está sendo compilado para o host nesta etapa.

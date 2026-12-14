# Plano de paridade funcional do Arkeon com o Eidos

> Documento de planejamento. Os itens descritos como alvo ou planejados não são funcionalidades já disponíveis no Arkeon.

## 1. Objetivo

O Arkeon deve oferecer, para Pokémon Platinum, um conjunto de recursos e um nível de acabamento funcional comparáveis aos do Eidos: modos de tela, apresentação widescreen, controles completos, configurações dentro e fora do jogo, renderização acelerada, áudio nativo, gerenciamento de cartuchos e saves, modificação, ferramentas de diagnóstico e recursos online compatíveis com Platinum.

A paridade é de **capacidade e comportamento observável**, não de aparência ou implementação. A interface, os componentes, a arquitetura, o código e as ferramentas do Arkeon serão próprios. As telas e os comportamentos de jogo serão os de Pokémon Platinum.

A consulta ao Eidos é obrigatória e contínua antes de cada incremento relevante. A regra completa, incluindo a adaptação da quinta para a quarta geração e o checklist de referência/implementação/verificação, está em [docs/EIDOS_REFERENCE_POLICY.md](EIDOS_REFERENCE_POLICY.md).

## 2. Referência e escopo

A referência funcional é contínua e deve ser revista antes de cada incremento relevante. Na revisão de 04/12/2026 às 06:05:02 no horário de Belém, o HEAD observado de `Project-Holon/eidos/main` é `0f99c7bb08a60269dc50f7076207021c08abaa59`.

Na revisão de 04/12/2026 às 10:11 no horário de Belém, o HEAD de `Project-Holon/eidos/main` permaneceu em `0f99c7bb08a60269dc50f7076207021c08abaa59`.
A revisão desta etapa verificou a separação da persistência: checksums e cópias SaveData pertencem ao formato do jogo; perfis, slots e organização/backup de arquivos pertencem ao gerenciador do aplicativo. Esse registro é histórico e foi atualizado na revisão de 04/12/2026 às 11:37 abaixo: o Arkeon já implementa SaveCheckFooter, leitura e staging de extras comuns/espelhados, além de um serviço genérico de substituição atômica de arquivo; a integração desse serviço ao ciclo de vida SaveData e o gerenciador visual por perfil/slot continuam pendentes. A releitura do README, status, changelog, launcher, modding, settings e save manager confirmou: modos Classic/Dual Screen e One Screen/Remaster; renderer 3D acelerado; fast-forward e controles remapeáveis; opções Display/Layout/Controls/Sound; Mods com substituição de dados, eventos, hooks, state API e código nativo; multiplayer/WFC experimental; editor de pontos de câmera; launcher com perfis, versões, mods e slots de save. O changelog da branch também já documenta a evolução em andamento para dados customizados e slots ilimitados. Para o Arkeon, isso se converte em metas separadas: serviços SaveData originais de Platinum no runtime e gerenciamento de perfis/slots/backups na camada do aplicativo. Não copiamos estruturas ou código do launcher/save manager do Eidos. Nesta consulta foram revisitados README, runtime, boot, launcher, entrada, configurações, áudio, estado do port e o serviço RTC. O README atual descreve modos dual-screen e single-screen, batalhas Remaster, renderização 3D acelerada, controles reconfiguráveis, configurações no jogo, avanço rápido, mods e recursos online experimentais; o status distingue o que já está integrado do que ainda aguarda o port. Para este incremento, `sdk/arm7/rtc.c` foi usado para observar o contrato funcional do relógio civil: data/hora locais do host, registradores BCD, modo de tempo fixo para testes e separação entre relógio civil e monotônico. Arkeon implementou uma primitiva Rust própria em `arkeon-ds-services::rtc`; ela ainda não é o serviço PXI completo nem está ligada ao bootstrap de Platinum. Nenhum código, asset, texto, estrutura interna ou ferramenta do Eidos foi copiado.

Na revisão anterior de 03/12/2026 às 08:32:28 no horário de Belém, o HEAD observado era `134d32405bdf7a125411a8a7e46dd433836989f3`. Naquela consulta foram conferidos README, `docs/audio.md`, `docs/status.md`, changelog e releases. A documentação de áudio então observada descrevia referência de 32768 Hz, mixer host de 16 canais, mapeamento de andamento e separação entre o engine host e o driver chamado pelo jogo. Essa observação é histórica; o HEAD atual está registrado acima.

Na revisão de 04/12/2026 às 11:37 no horário de Belém, o HEAD observado de `Project-Holon/eidos/main` é `44ce859d5039dd8f17afd01de1aa5b829b4a0331`. Foram consultados `sdk/save.h`, `sdk/plat_save.h`, `sdk/plat_save.c`, `sdk/save.c`, `docs/runtime.md`, `docs/boot.md`, o README e a camada de launcher. O contrato observado para persistência é escrever a imagem completa em um temporário irmão, sincronizar o arquivo e substituí-lo em uma única operação: `MoveFileEx` com substituição/write-through no Windows e `rename` em POSIX. O Eidos mantém esse armazenamento de arquivo separado do formato interno do jogo e do gerenciador de perfis/slots. O commit recente também amplia o seletor de versão/perfil em plataformas móveis e consoles; isso permanece uma meta separada no Arkeon, sem trazer código ou estruturas do Eidos.

O Arkeon implementou em Rust, de forma própria, `arkeon_engine::save_file_store::SaveFileStore`: leitura limitada por tamanho máximo, temporário exclusivo no mesmo diretório, sincronização dos bytes e substituição atômica por POSIX rename (Linux/Android) ou `MoveFileExW` (Windows). Os testes usam somente fixtures sintéticas. A API não interpreta o formato Platinum, não cria slots/backups de perfil, não serializa o acesso entre processos e ainda não foi conectada ao bootstrap ou ao `GameRuntime`; o chamador precisa validar/preparar a imagem por `arkeon_pokeplatinum::save_data_file` antes da gravação. Nenhum código, asset, texto ou estrutura interna do Eidos foi copiado.

Na revisão de 04/12/2026 às 11:57 no horário de Belém, o HEAD observado de `Project-Holon/eidos/main` continuou em `44ce859d5039dd8f17afd01de1aa5b829b4a0331`. Nesta etapa foram revisitados `sdk/save.h`, `sdk/plat_save.h`, `sdk/plat_save.c`, `sdk/save_slots.h`, o README e a camada de launcher. O comportamento do Eidos continua separando o formato de save do jogo, a persistência atômica do arquivo e o gerenciador de perfis/slots. Para Platinum, o Arkeon mantém essa separação em componentes próprios.

O Arkeon agora possui `arkeon_engine::save_data_session::SaveDataFileSession`, que abre um arquivo escolhido pelo host, mede as 38 `sizeFunc` originais para montar o mapa SaveTable, usa o leitor real de `SaveData` para selecionar/reconstruir Normal/Boxes e entrega a página Player reconstruída ao `GameRuntime`. A operação de persistência da sessão redecodifica uma imagem candidata e só aceita o resultado `SaveDataLoadResult::Ok` antes de chamar a substituição atômica. Os novos testes usam apenas arquivos/blocos sintéticos e exercitam Coins na localização PlayerSave medida.

**Limite atual:** o Arkeon ainda não transforma as páginas modificadas do `ReconstructedSaveData` em novos footers/checksums de Normal/Boxes. Portanto, mudanças de gameplay em memória ainda não são serializadas automaticamente para o `.sav`; `persist_validated_image` só aceita uma imagem completa já preparada por um estágio específico do formato Platinum, que ainda falta. A sessão também não está conectada ao bootstrap real/FieldSystem e não comprova uma partida jogável. Perfis, slots, backups de usuário e importação permanecem responsabilidades futuras do gerenciador da aplicação. Nenhum código, estrutura, asset ou ferramenta interna do Eidos foi copiado.

Na revisão de 04/12/2026 às 12:12 no horário de Belém, o HEAD observado de `Project-Holon/eidos/main` permaneceu em `44ce859d5039dd8f17afd01de1aa5b829b4a0331`. Revisitamos a separação de persistência do Eidos em `sdk/save.h`, `sdk/plat_save.h`, `sdk/plat_save.c` e `sdk/save.c`, e comparamos o fluxo original de Platinum em `src/savedata.c` na revisão autorizada `79f40c44924565dc1e88a498db9728f633dabe01`.

O Arkeon agora implementa uma fatia incremental própria de `SaveData_SaveBlock` para um save já existente e íntegro. `stage_save_data_block_image` usa o corpo `ReconstructedSaveData` modificado, preserva o contador global, incrementa apenas o contador do bloco solicitado, recalcula o footer/CRC16, grava somente esse bloco na cópia inativa e relê a imagem candidata pelo leitor de SaveData antes de aceitá-la. `SaveDataFileSession::persist_block` também relê o arquivo no caminho atual e compara byte a byte com o snapshot da abertura antes de fazer staging; se detectar alteração externa já ocorrida, recusa a operação. A substituição física continua sendo feita por `SaveFileStore`, com arquivo temporário sincronizado e troca atômica. CI 1656 confirmou Linux e Windows: formatação, testes do workspace, SaveTable, ABI C/Rust, Clippy e SVG; Android arm64 também passou na configuração do NDK e na compilação cruzada do runtime e dos crates de compatibilidade.

**Limites restantes:** a implementação não cobre o caminho de save inicial `fullSaveRequired` de um jogo novo, nem coordena numa única transação os extras de `gExtraSaveTable` e as chaves de `MiscSaveBlock`. Não há lock interprocesso: a comparação do snapshot detecta alterações externas concluídas antes da checagem, mas o host ainda deve garantir um único escritor por caminho para excluir uma corrida entre a checagem e a troca. A sessão permanece headless, não está conectada ao bootstrap/FieldSystem e não comprova uma partida real. Perfis, slots e organização visual de saves continuam na camada futura do aplicativo. Nenhum código, estrutura, asset ou ferramenta interna do Eidos foi copiado.

Na revisão de 04/12/2026 às 12:27 no horário de Belém, o HEAD observado de Project-Holon/eidos/main permaneceu em 44ce859d5039dd8f17afd01de1aa5b829b4a0331. A separação continua a mesma: semântica de persistência do formato do jogo, armazenamento atômico do arquivo e gerenciamento de perfis/slots são responsabilidades distintas. No lado Platinum, o upstream de referência continua sendo pret/pokeplatinum na revisão 79f40c44924565dc1e88a498db9728f633dabe01.

Além da gravação de um único bloco, o Arkeon agora tem stage_full_save_recovery_image e SaveDataFileSession::persist_full_save_recovery. Para um save existente cujo leitor retornou Ok ou Corrupt e ainda conseguiu reconstruir ambos os blocos, o estágio incrementa o contador global e os contadores Normal/Boxes, escreve ambos nas cópias inativas, recalcula footers/CRC16 e exige que a releitura retorne Ok antes da substituição atômica. Os testes sintéticos simulam um save interrompido após a gravação de Normal e confirmam a reconciliação de ambos os blocos. CI 1675 passou integralmente: testes, SaveTable, ABI C/Rust, Clippy e SVG em Linux e Windows, além da compilação cruzada Android arm64.

**Limite restante:** um jogo novo sem cópias válidas (Empty) continua fora desse estágio. O upstream chama cada uma das 38 initFunc de gSaveTable para inicializar o corpo SaveData antes do primeiro fullSaveRequired; o Arkeon ainda não compila/executa essa tabela de inicialização. Também faltam transação conjunta dos saves extras, lock interprocesso e integração com bootstrap/FieldSystem. Nenhum código, estrutura, asset ou ferramenta interna do Eidos foi copiado.

A diretriz de consulta contínua, com fronteira explícita contra cópia, está em [docs/EIDOS_REFERENCE_POLICY.md](EIDOS_REFERENCE_POLICY.md).

Referências:
- Eidos: https://github.com/Project-Holon/eidos
- Documentação de modos de tela: https://github.com/Project-Holon/eidos/blob/main/docs/unified-view.md
- VFS, archives, Nitro FS e overlays: https://github.com/Project-Holon/eidos/blob/main/docs/files.md
- Runtime, heap, scheduler e boot: https://github.com/Project-Holon/eidos/blob/main/docs/runtime.md e https://github.com/Project-Holon/eidos/blob/main/docs/boot.md
- Temas de interface: https://github.com/Project-Holon/eidos/blob/main/docs/ui-themes.md
- Configurações: https://github.com/Project-Holon/eidos/blob/main/docs/settings-design.md
- Áudio: https://github.com/Project-Holon/eidos/blob/main/docs/audio.md
- Mods: https://github.com/Project-Holon/eidos/blob/main/docs/modding.md
- Multiplayer: https://github.com/Project-Holon/eidos/blob/main/docs/multiplayer.md
- Launcher: https://github.com/Project-Holon/eidos/blob/main/docs/launcher.md
- Releases: https://github.com/Project-Holon/eidos/releases

### VFS, tabelas NitroFS e overlays: observações da revisão atual

A documentação `docs/files.md` da revisão atual do Eidos descreve uma única camada VFS para paths NitroFS, dados extraídos e roots de mods; os mods podem substituir arquivos inteiros e membros individuais de NARC, com ordem determinística e cache de imagens NARC mantido vivo por arquivos abertos. Também documenta o contrato de `FS_LoadArchiveTables`: tamanho `align_up(fat + fnt + 32, 32)`, FAT no primeiro endereço alinhado a 32 bytes e FNT imediatamente depois. A fórmula/tabela Arkeon já corresponde a esse tamanho e a sessão já reserva esse bloco no backing Main Arena do `PlatinumHeapRuntime`.

A mesma documentação esclarece que o Eidos compila o código dos overlays em módulos host e gerencia a carga/descarga das imagens de dados, BSS, relocations e inicializadores. O binário ARM do overlay não é executado como código host. O Arkeon deve seguir o mesmo princípio de port nativo com implementação própria, adaptado ao layout e aos callsites de Platinum: compilar as fontes `src/overlayNNN` para módulos host, associar IDs às unidades compiladas e manter dados/BSS/estado de residência por região. O parser/BLZ do Arkeon continua útil para validar metadados e preparar dados do cartucho, mas não autoriza executar bytes ARM como código nativo.

O commit mais recente de Eidos observado em `main` (HEAD acima) também começou a classificar dumps modificados separadamente de imagens verificadas, danificadas ou incompatíveis. Essa política pertence à etapa de identificação/instalação: Arkeon deverá definir seus próprios critérios para Platinum, sem aceitar automaticamente qualquer imagem modificada nem depender apenas de uma whitelist de hashes.

Essas observações são referências de comportamento e desenho de alto nível. Nenhum arquivo, função, script, estrutura ou implementação do Eidos é copiado para o Arkeon.

### Plataformas dentro do escopo atual

- Windows x64.
- Linux x64.
- Android arm64.

macOS, iOS, Nintendo Switch e PlayStation Vita não são adicionados silenciosamente ao escopo. Uma expansão para essas plataformas exige avaliação técnica e decisão própria.

## 3. Estado verificado do Arkeon

O repositório já contém uma base de formatos e runtime, mas ainda não inicia Pokémon Platinum como jogo nativo jogável. Em 02/12/2026, `NdsHeader::validate_platinum_image_layout` foi ligado ao diagnóstico e `assess_platinum_image` passou a calcular fingerprint em streaming e classificar imagens em `Verified`, `ModifiedOrUnknown`, `Damaged` ou `Unsupported`. **O catálogo oficial de fingerprints permanece vazio**; uma imagem Platinum estruturalmente válida sem fingerprint auditado continua não verificada, não presumidamente adulterada. O SHA-1 serve como identificador legado e verificação de divergência, não como autenticação resistente a colisões. Os descritores principais ARM9/ARM7 também são validados (offset e tamanho físicos, endereço de carga e ponto de entrada, com verificação de sobreposição); os bytes ARM não são executados pelo host. O código de runtime deverá vir de módulos host compilados da fonte autorizada de Pokémon Platinum. A extração inicial de NitroFS agora está conectada ao serviço `arkeon_engine::cartridge_install::install_platinum_data` e ao comando `--extract-data <cache-root>`: percorre FAT nomeada e sem nome, grava staging, emite progresso, cria manifesto versionado, verifica o cache por tamanho e digest e reutiliza apenas conteúdo íntegro. O serviço usa bloqueio de arquivo gerenciado pelo sistema operacional para evitar concorrência e recuperar automaticamente o lock após encerramento do processo. Essa etapa extrai somente a árvore FAT/NitroFS; ainda não inclui banner, áreas DSi, artefatos BLZ derivados, inventário persistente/associação de overlays ou carga do jogo. Os metadados dos programas ARM9/ARM7 são validados, mas os binários ARM não são executados como código host. A instalação completa e o boot continuam pendentes.

| Subsistema | Situação confirmada |
| --- | --- |
| Workspace Rust e integração C/Rust | Existe; a prova ABI e a unidade upstream Coins têm escopo limitado |
| Cartucho NDS e NitroFS | FAT/FNT sob demanda; `NitroFsArchiveSession` compartilha runtime/registry FSArchive, reserva FAT/FNT no backing Main Arena do `PlatinumHeapRuntime` com alinhamento 32 e unload LIFO/leases; registry FSFile com path→File ID, `NitroFsArchiveFileId` vinculado a token guest + sessão + geração, janela ROM de uma entrada FAT e arquivo temporário de buffer próprio; `FsFileWire` Rust com codec de 0x48 bytes e acesso delimitado por `GuestMemoryMap`; `NitroFsFileRuntime` pode emprestar o registry existente da sessão; `NitroFsArchiveSession::with_guest_files` liga a ponte guest ao mesmo registry e mantém lease temporário por chamada + lease persistente enquanto houver FSFile aberto. O novo `NitroFsGuestContext` compõe uma sessão e um mapa guest e centraliza FS_Init, registro/configuração do archive ROM, load/unload das tabelas Main Arena e operações FSFile síncronas, incluindo `FS_OpenFileDirect` pela cadeia `NitroFsFileRuntime`→`GuestNitroFsFileBridge`→`NitroFsGuestContext`, com persistência de `arc`, `arg.openfiledirect` e `prop.file` no wire. Teste sintético cobre path→ID→open FAST→read→seek→close, abertura direta de subfaixa→read→close e recusa de archive estrangeiro, com leitor e backings emprestados. Linux, Windows e Android arm64 passaram na CI `46976751356` para a revisão de código `f79d076c3e4549e22551236a361a4357d22014a6efff30c23f87e668a2ba8e48`. Ainda faltam bootstrap sobre a memória real do jogo, adaptação de ponteiros C nativos e FFI NitroSDK, archives arbitrários, ABI C de `FS_OpenFileDirect`, escrita, cancelamento e I/O assíncrono de overlays. O VFS próprio oferece overrides de arquivos completos e membros NARC, prioridade determinística, substituição por índice, inclusão de membros novos, montagem/desmontagem durante a sessão e invalidação do cache para novas aberturas. Permanecem pendentes UI, instalação/atualização de pacotes, ferramentas e gerenciamento visual de mods. AUTH HMAC, RAM/data de overlays, inicializadores nativos e I/O assíncrono Nitro OS também continuam pendentes. O wire `FSFileID` `{arc, file_id}` de oito bytes é declarado e medido em Rust/C; não carrega geração, ao contrário do ID Rust interno. |
| NARC, LZ10/LZ11, NCGR e NCLR | Leitores e testes iniciais implementados |
| Dados de save | Layout parcial e validação de alguns componentes; reconstrução completa, seleção de cópias e gravação transacional pendentes |
| Relógio e ciclo de vida | Relógios DS, Timer 3 e ciclo de vida inicial implementados; pacer DS e driver headless de frame adicionados, com validação CI pendente; fonte VBlank de plataforma, scheduler/threads do jogo e boot ainda incompletos |
| Layout de tela | Matemática dual vertical/horizontal, inversão das telas, gap configurável, layouts de uma tela/receitas e mapeamento de toque implementados; janela e apresentação ainda pendentes |
| Renderer 2D | Paletas, BG texto, OBJ e compositor por prioridade parciais |
| Renderer 3D | Não implementado como pipeline jogável |
| Áudio | Leitor zero-copy SDAT/FAT; indexadores INFO/SYMB; parser SBNK e seleção por tecla/região; resolução INFO SEQ→BANK→SBNK→WAVEARC→SWAR/SWAV para PCM e descritores PSG separados; parser SSEQ zero-copy e decodificador de comandos individuais (notas, waits, programa, controle de trilha, variáveis, parâmetros e fluxo); parser SWAR/SWAV, PCM8/PCM16/IMA-ADPCM e cursor de loop ADPCM; fixtures sintéticas sem dados de jogo. Variáveis, comparações e prefixos 0xA0–0xA2 executados na linha do tempo; Tie, portamento, modulação, SSAR, STRM, reamostragem, mixer, driver e áudio no jogo ainda pendentes |
| Interface de aplicativo | Ainda não é um launcher gráfico completo; modelo tipado, validação e persistência v1 com migração v0 e backup recuperável; CI aprovada em Linux/Windows e compilação cruzada Android arm64; sem UI ou integração com janela |
| Controles e remapeamento | Ainda não integrados a uma sessão jogável |
| Extração/cache de dados | Cache NitroFS em fluxo com manifesto v2; catálogo de overlays ARM9/ARM7 ligado às entradas FAT e validado na reutilização. A revisão `79f40c44924565dc1e88a498db9728f633dabe01` foi auditada: 122 seções Overlay ARM9, 662 entradas Object (661 C + 1 objeto auxiliar), catalogadas em TSV versionado e API Rust `OverlaySourceCatalog`. A API conserva nome simbólico e ordem LSF, sem inventar ID numérico. Ainda faltam obter a tabela de símbolos/IDs gerada pelo linker, compilar grupos de fontes para host e associar IDs do cartucho a módulos nativos; banner/DSi e integração automática com bootstrap também pendem. Não inicia o jogo. |
| Mods | VFS de arquivos completos e membros NARC, manifesto `arkeon.mod`, precedência determinística, expansão de arquivos NARC, montagem/desmontagem em sessão e invalidação de cache para novas aberturas implementados; UI e gerenciamento de pacotes ainda pendentes |
| Multiplayer | Não implementado |
| Build jogável e APK | Ainda não existem |

Os testes de formatos, ABI e renderer não devem ser apresentados como prova de que o jogo já inicia ou pode ser concluído. O primeiro marco de integração continua sendo um boot visual reproduzível, com diagnósticos quando uma etapa falhar.

### Avaliação estrutural e fingerprint do cartucho

A implementação própria em `arkeon-cartridge::assess_platinum_image` foi adicionada e ligada ao CLI. O cálculo do SHA-1 é feito em fluxo com buffer limitado, sem carregar o cartucho inteiro na RAM; o cursor do leitor é restaurado ao terminar. Os fingerprints conhecidos são dados injetados pelo aplicativo e devem ser catalogados por código de jogo, revisão e digest, com origem verificável.

Estados expostos:
- `Verified`: código, revisão e digest exatos correspondem a uma entrada catalogada.
- `ModifiedOrUnknown`: estrutura Platinum válida, mas sem fingerprint correspondente; não significa que a imagem esteja comprovadamente modificada.
- `Damaged`: cabeçalho/CRC, tamanho ou estrutura NitroFS/overlay inválidos.
- `Unsupported`: código de jogo não suportado pelo perfil atual.

Não foi adicionado nenhum hash de ROM ao repositório. O catálogo continua vazio até que a procedência de cada fingerprint seja auditada; todos os testes usam imagens sintéticas inventadas. A avaliação tem vetores SHA-1 de bloco único e múltiplos blocos, além de casos para revisão incompatível, cartucho truncado, código não suportado e preservação do cursor. O novo instalador de NitroFS também usa apenas cartucho sintético na CI: há testes para extração de arquivo nomeado e FAT órfã, reutilização após verificação do manifesto e de todos os arquivos, recusa de cache alterada, cancelamento que limpa staging e recusa de CRC inválido. O resultado da instalação ainda é somente uma árvore local de dados, não um boot de Platinum.

## 4. Catálogo de funcionalidades desejadas

### 4.1 Modos de tela e apresentação

- **Modo Dual Screen clássico:** preservar as duas telas do Nintendo DS e permitir composição vertical empilhada e horizontal lado a lado, com escala inteira quando possível.
- **Modo Remaster de uma tela:** apresentação widescreen unificada, com receitas próprias por cena, sem simplesmente esticar a imagem 4:3.
- **Fallback seguro por cena:** se uma cena ainda não tiver composição Remaster pronta, exibir o modo Dual Screen em vez de uma tela vazia ou de conteúdo inventado.
- **Batalhas Remaster:** usar o mapa 3D real de Platinum como cenário da batalha, com posicionamento e câmeras ajustados por local.
- **Layout adaptável:** redimensionamento de janela, tela cheia, proporções variadas, áreas seguras e escalas de interface consistentes.
- **Alternância durante a execução:** mudar o layout sem reiniciar a sessão, preservando o estado do jogo e o mapeamento de toque.

O modo Remaster já tem uma especificação própria em `docs/ONE_SCREEN_MODE.md`. Ele deve continuar como referência de projeto para Platinum, não como cópia de receitas ou cenas de Black/White.

### 4.2 Estilos visuais e interface

O Eidos oferece três estilos selecionáveis. O Arkeon deverá oferecer **três temas próprios**, com identidade visual original e o mesmo conjunto de funções:

1. **Clássico:** aproximação visual da apresentação do Nintendo DS, com as duas telas e elementos de interface familiares.
2. **Moderno:** interface limpa, painéis adaptáveis, hierarquia visual clara e controles adequados a monitores e dispositivos móveis.
3. **Remaster:** interface integrada ao canvas widescreen, com painéis redesenhados para uma tela única.

Os nomes finais e a arte serão definidos no próprio projeto. Não serão copiados os nomes, desenhos, cores, fontes, ícones ou implementações dos temas do Eidos.

O kit de interface deve cobrir:
- Tela inicial, continuar, novo jogo, seleção de perfil e opções.
- Menu de campo, diálogos, listas e caixas de confirmação.
- Equipe, resumo de Pokémon, mochila, Pokédex e armazenamento no PC.
- Mapa, Pokétch e aplicativos/telas auxiliares de Platinum.
- Lojas, trocas, evolução, captura, aprendizado de golpes e demais transições.
- Menus e HUD de batalha, seleção de golpes, itens, equipe e resultados.
- Cartão do treinador, salvamento e telas de progresso.
- Teclado virtual com letras maiúsculas/minúsculas, símbolos, cursor, navegação por controle/toque e entrada mascarada para campos sensíveis.
- Ícones e indicações de botões coerentes com teclado, cada controle e tela sensível ao toque.
- Escala consistente em 720p, 1080p, 1440p, 4K e telas móveis, sem esticar pixel art indevidamente.

A navegação precisa funcionar por teclado, mouse, controle e toque. A posição visual dos elementos e a área de clique/toque devem vir da mesma descrição de layout para evitar botões desenhados em um lugar e acionados em outro.

### 4.3 Gráficos e renderização

O objetivo é reconstruir o resultado do hardware DS no host, com aceleração por GPU e testes de referência:

- BG de texto, BG afim e bitmap.
- Sprites OBJ, sprites afins, janelas, tiles, paletas estendidas e mosaico.
- Mistura alfa, brilho, prioridade, transparência e demais modos usados pelo jogo.
- Pipeline 3D com geometria, transformação, projeção, câmeras, mapas, modelos e texturas.
- Névoa, iluminação, efeitos de contorno e antialiasing.
- Resolução interna configurável e escala da interface independente da resolução 3D.
- Backends gráficos adequados às plataformas-alvo, com seleção/fallback documentados.
- Sincronização de GPU, apresentação, captura de tela e recuperação de perda de dispositivo.
- Efeitos de clima e iluminação em campo e batalhas quando a lógica e os dados de Platinum forem confirmados.
- Testes visuais reproduzíveis, comparação de pixels e cenas sintéticas para cada recurso gráfico.

A ordem continua sendo: composição 2D correta, boot visual, 3D de campo, cenas completas e somente depois melhorias de imagem. Recursos não suportados devem produzir erro ou fallback explícito, nunca uma imagem aparentemente correta com dados incorretos.

#### Incremento de renderer 2D/3D em 04/12/2026

A implementação própria do Arkeon agora inclui operações de cor BGR555 (alpha blend com EVA/EVB, brighten e darken com EVY, todos limitados ao intervalo de hardware 0..16) e a aplicação por máscaras de alvo sobre a camada visível e a próxima camada elegível. A base de 3D agora inclui matrizes 4x4 fx32, transformação e projeção inicial, rasterização de triângulos por software, interpolação RGBA e teste de profundidade. Isso não implementa ainda o conjunto GX: BG afim/bitmap, OBJ afim, janelas, mosaico e paletas estendidas, display lists, clipping completo, carregamento NSBMD/NSBTX, texturas, iluminação, fog, edge marking, captura e backend GPU permanecem pendentes.

A consulta contínua ao Eidos main observou o commit 44ce859d5039dd8f17afd01de1aa5b829b4a0331. A documentação de gráficos descreve uma composição 2D por software, uma rota 3D por software e backends host separados (SDL GPU/OpenGL), com fallback CPU para recursos ainda não cobertos pelo caminho GPU. O Arkeon adota a separação entre motor headless, compositor e futura plataforma, mas mantém seus próprios tipos, algoritmos e APIs. Nenhum código, asset, shader, teste-oráculo ou estrutura interna foi copiado.

### 4.4 Áudio

O leitor `arkeon-nds-format::sdat` valida o contêiner SDAT, os blocos SYMB opcional/INFO/FAT/FILE, a FAT e os limites dos recursos. `SdatArchive::parse_info()` indexa as oito listas INFO (SEQ, SEQARC, BANK, WAVEARC, PLAYER, GROUP, PLAYER2 e STRM), preserva slots vazios, valida os registros fixos e a extensão variável GROUP e expõe a associação SEQ→BANK e BANK→WAVEARC. `parse_symbols()` indexa as listas simples de nomes e o par especial SSAR, incluindo os nomes de suas sequências internas. INFO/SYMB exigem cabeçalho de 0x40 bytes e offsets relativos ao início do bloco. O parser `sbnk` interpreta os slots de instrumento, NoteInfo de dez bytes, instrumentos por tecla (tipo 16) e regionais (tipo 17), preservando o prefixo de tipo regional. `SdatArchive::resolve_sequence_note()` liga a entrada INFO SEQ ao BANK, ao instrumento/tecla e, para PCM, segue o slot WAVEARC local até SWAR/SWAV. Os tipos PSG 2/3 são retornados separadamente, sem serem tratados como samples. Os módulos `swar` e `swav` validam arquivos/áreas SWAV, decodificam PCM8/PCM16/IMA-ADPCM e oferecem cursor sem alocação com loop ADPCM restaurado entre blocos. O módulo `sseq` valida o contêiner e decodifica comandos; `sseq_timeline` executa o subconjunto confirmado de controle de fluxo e gera eventos tipados. O runtime mantém estado por trilha, agenda até 16 trilhas por tick, aplica OpenTrack/AllocateTracks, Program, Note, Wait, parâmetros básicos, Jump com salto para trás uma vez e Call/Return. A nova API `SdatArchive::resolve_timeline_notes()` conecta os eventos Note à resolução de recursos SDAT: seleção MIDI ausente ou zero usa o BANK associado ao INFO SEQ, e a cadeia chega a um sample PCM ou descritor PSG, preservando tick e parâmetros; seleção de banco MIDI não zero é recusada até existir mapeamento confirmado para INFO BANK. Os detalhes estão em [docs/SDAT_FORMAT.md](SDAT_FORMAT.md), [docs/SDAT_METADATA.md](SDAT_METADATA.md), [docs/SBNK_FORMAT.md](SBNK_FORMAT.md), [docs/SSEQ_FORMAT.md](SSEQ_FORMAT.md), [docs/SWAR_FORMAT.md](SWAR_FORMAT.md) e [docs/SWAV_FORMAT.md](SWAV_FORMAT.md). **Isso ainda não é reprodução de áudio dentro do jogo:** as notas da linha do tempo já podem ser resolvidas para PCM/PSG, mas ainda não existem vozes nem buffers de saída. Operações/comparações de variáveis, loops, opcodes 0xA0–0xA2, mapeamento de seleções MIDI não zero, SSAR, STRM, reamostragem, envelopes, mixer, arbitragem de canais, driver e integração com dispositivo continuam pendentes. A referência contínua foi reconsultada no Eidos `main`, commit `acb9442b010298088b07dd46198e82e943a1cab2` (03/12/2026 08:50:42 UTC; 05:50:42 Belém), com consulta somente aos documentos públicos de áudio/status/changelog. A documentação separa o engine host SSEQ/mixer do driver ARM7 chamado pelo jogo; a ligação das chamadas de som do jogo permanece pendente no próprio Eidos. O Arkeon implementa seus leitores independentemente e não copia o engine ou oráculo.

O subsistema de áudio deverá reproduzir os formatos e a temporização utilizados por Platinum:

- Leitura dos contêineres e tabelas de áudio: SDAT/FAT, INFO/SYMB, SBNK, SWAR e SWAV/SWAVINFO já têm parsers e fixtures sintéticas; SSEQ agora tem parser estrutural e decodificador de comandos individuais. Ainda falta confirmar o caminho com recursos locais de Platinum e cobrir SSAR/STRM.
- Sequenciador de música e efeitos: existe execução inicial por trilha com relógio em ticks, banco/programa, parâmetros básicos, OpenTrack/AllocateTracks, Jump, Call/Return e limites contra fluxo sem progresso. Notas podem ser ligadas ao resolvedor INFO→SBNK→WAVEARC→SWAR/SWAV ou a descritores PSG quando a seleção MIDI de banco é ausente/zero. Variáveis, comparações, loops e prefixos 0xA0–0xA2 já são executados. Permanecem pendentes Tie, portamento, modulação, mapeamento de banco MIDI não zero, estado completo do player, vozes, envelopes, mixer e temporização de amostras.
- Instrumentos: a resolução INFO SEQ→BANK→SBNK→WAVEARC→SWAR/SWAV foi implementada para PCM e agora é conectada aos eventos SSEQ em seleção MIDI ausente/zero; PSG 2/3 são descritores separados. Ainda faltam verificação com dados reais, suporte ao tipo SBNK 4, mapeamento de banco MIDI não zero e síntese/controle dessas vozes.
- Decodificação PCM8, PCM16 e IMA-ADPCM para PCM16, conversão de loopOffset e cursor SWAV em blocos com repetição real e restauração do estado ADPCM já implementados; ainda faltam reamostragem, pitch e renderização/mistura de vozes.
- Canais PSG e demais comportamentos efetivamente usados pelo jogo.
- Mistura, volume principal, balanço estéreo, envelopes, prioridades e temporização.
- Música, efeitos sonoros, cries e transições.
- Dispositivo de saída selecionável, latência configurável e pausa/resume.
- Testes headless de sequências e buffers, com referência independente e tolerâncias documentadas.

A implementação deve ser original do Arkeon e derivada dos contratos/formats que podem ser verificados. Não se deve importar o engine de áudio do Eidos. Os prefixos SSEQ 0xA0–0xA2 foram confirmados e implementados (ver o registro de 04/12/2026 ao final). O mixer host já existe em sdat_mixer, e a conversão ADSR em SdatAdsrParameters::to_envelope_config usa a curva empírica documentada pelo Eidos; não há ainda prova por áudio de um SDAT real de Platinum.

### 4.5 Desempenho e atalhos

- VSync e cadência nativa do jogo, com frame pacing estável.
- Limite de FPS para apresentação sem alterar indevidamente a temporização de simulação.
- Avanço rápido configurável: 2×, 4× e sem limite, quando tecnicamente seguro.
- Modo de manter pressionado ou alternar, com teclas e botões remapeáveis.
- Texto instantâneo ou velocidade de texto selecionável, respeitando eventos que não podem ser acelerados.
- Tela cheia, janela e restauração da última geometria.
- Captura de tela por atalho.
- Indicadores opcionais de FPS, tempo de frame, uso de GPU, áudio e estado do runtime.
- Opções extras de renderização, como filtros e efeitos de imagem, somente quando não distorcerem a apresentação original.

### 4.6 Entrada e acessibilidade

- Teclado, mouse, controles XInput/SDL compatíveis e toque.
- Remapeamento de todos os comandos, inclusive atalhos do host.
- Perfis de controle por dispositivo e por perfil de jogo.
- Navegação completa por teclado/controle em todos os menus.
- Toque encaminhado para o ponto correto do painel virtual, inclusive em layouts escalados e Remaster.
- Ajuste de tamanho de interface e teclado virtual.
- Alternância de vibração, quando houver suporte confiável na plataforma.
- Indicação clara de dispositivo ativo, conflitos de teclas e comandos não mapeados.

### 4.7 Configurações do jogo e do aplicativo

Haverá duas camadas de configuração:

**Opções originais do jogo:** as opções de Pokémon Platinum que pertencem ao save continuarão sendo lidas e gravadas pelos caminhos corretos do jogo.

**Configurações do Arkeon:** preferências do aplicativo e do renderer, separadas do save, com aplicação imediata quando for seguro.

Seções planejadas:
- Jogo: velocidade do texto e outras opções originais disponíveis no jogo.
- Vídeo: resolução interna, VSync, tela cheia, filtro, antialiasing e backend.
- Layout: Dual Screen, Remaster, orientação, proporção e tema visual.
- Controles: mapa de teclado, controle, toque e atalhos.
- Áudio: volume, saída, latência e efeitos.
- Interface: escala, tamanho de texto, estilo e indicadores.
- Mods: lista, estado, compatibilidade e preferências.
- Rede: estado dos serviços online, sala e privacidade.
- Extras: efeitos gráficos opcionais e ajustes não essenciais.
- Diagnóstico: logs, captura, versão do runtime e informações da plataforma.

As configurações devem ter validação, valores padrão, migração de versão e recuperação de arquivo corrompido. Uma preferência do aplicativo não deve sobrescrever dados do save.

### 4.8 Cartuchos, perfis e versões

O seletor de versão Black/White do Eidos não se aplica literalmente a Platinum. A adaptação será um gerenciador de cartuchos e perfis:

- Selecionar uma ROM `.nds` local.
- Validar cabeçalho, código do jogo, tamanho, integridade e revisão suportada.
- Identificar região/idioma/revisão somente quando a assinatura tiver sido confirmada.
- Explicar erros de cartucho com mensagens específicas.
- Extrair dados necessários para cache privado, versionado e verificável.
- Permitir mais de um perfil/cartucho Platinum suportado sem sobrescrever dados de outro.
- Manter configurações, saves e mods separados por perfil.
- Reabrir o último perfil utilizado e permitir iniciar um perfil por linha de comando.

Não serão prometidas compatibilidades regionais antes de haver auditoria e testes próprios para cada revisão.

### 4.9 Saves e perfis de jogador

- Múltiplos slots de save por perfil, sem limite artificial pequeno.
- Criação, seleção, renomeação, importação e exportação de saves.
- Backup antes de operações destrutivas e recuperação após interrupção.
- Escrita transacional, validação de integridade e preservação de cópia anterior.
- Avisos claros quando o save não puder ser lido ou gravado.
- Separação entre saves do jogo e dados próprios de mods.
- Migração de saves somente quando a compatibilidade for comprovada.
- Nenhum save real ou dado de jogo será colocado no repositório, CI ou releases.

### 4.10 Sistema de mods

O objetivo é oferecer um ecossistema de mods com API estável e compatibilidade declarada:

- Substituição de dados e recursos por arquivos ou membros NARC.
- Modificações de texto e localização.
- Ajustes declarativos de regras, tabelas e parâmetros do jogo.
- Personalização de interface e temas próprios.
- Eventos tipados e pontos de extensão documentados.
- API para ler/alterar estado permitido do jogo, respeitando invariantes de save.
- Configurações próprias de cada mod e abas de configurações personalizadas.
- Notificações e mensagens de estado integradas à interface.
- Manifesto com nome, versão, autor, dependências, versão de API e revisões de Platinum compatíveis.
- Verificação de integridade dos pacotes e rejeição de versões incompatíveis.
- Gerenciador no aplicativo para ativar, desativar, instalar, atualizar e remover mods.
- Índice remoto opcional com download verificado e fonte visível.
- Logs por mod e modo de diagnóstico para falhas.
- Ferramentas para desenvolvedores e documentação dos formatos.

Mods de código só serão habilitados depois de existir uma fronteira de segurança e uma API estável. A prioridade será usar extensões declarativas ou sandbox; bibliotecas nativas arbitrárias não serão carregadas como padrão. Mods não poderão acessar ROMs, saves ou rede sem permissões explícitas do usuário.

As funções de modificação de espécies, formas, tipos, golpes, itens, TMs, efeitos de batalha e tabelas que aparecem no desenvolvimento do Eidos serão avaliadas conforme os limites reais de Pokémon Platinum. Não se deve prometer uma extensão que o código de Platinum não consiga suportar.

### 4.11 Multiplayer e serviços online

Depois de o jogo local e os saves estarem estáveis, avaliar a adaptação dos recursos online de Platinum:

- Salas privadas e presença de jogadores, quando compatíveis com as funções originais do jogo.
- Trocas e batalhas online para modos que Platinum realmente oferece.
- Recursos do Underground ou outras funções locais/online somente depois de mapear seus protocolos e estados.
- Distribuição de presentes/eventos por um serviço independente, com origem e formato documentados.
- Convites, códigos de sala, copiar/colar e mensagens claras de conexão.
- Relay próprio e opt-in, sem depender dos servidores Nintendo WFC encerrados.
- Proteção contra replay, pacotes inválidos, abuso e corrupção do save.
- Opção de jogar offline sem qualquer serviço de rede.

A implementação será experimental inicialmente. Nenhuma função online será marcada como pronta apenas porque a tela de sala aparece.

### 4.12 Launcher, execução independente e atualizações

O Arkeon terá duas formas de execução:

- **Aplicativo independente:** abrir diretamente, selecionar o perfil e iniciar o jogo.
- **Launcher gráfico:** instalar/atualizar o runtime, organizar perfis e cartuchos, gerenciar saves e mods e abrir o jogo.

Recursos do launcher:
- Página inicial com perfis e último jogo utilizado.
- Biblioteca de perfis/cartuchos.
- Página de saves e backups.
- Página de mods e índice.
- Configurações globais e por perfil.
- Atualizador com verificação criptográfica do pacote e recuperação em caso de falha.
- Download retomável, mensagens de erro e opção para desativar atualização automática.
- Atalho para abrir diretamente um perfil.
- Linha de comando com seleção de ROM/perfil, layout, janela/tela cheia, diagnóstico e logs.

O launcher não terá ROM, save, firmware ou asset de Platinum embutido.

### 4.13 Ferramentas de desenvolvimento e diagnóstico

- Editor próprio de pontos/câmeras de batalha por local, com preview e validação.
- Ferramenta de inspeção de recursos e arquivos Nitro para uso local.
- Captura de tela e, quando necessário, gravação curta de sequência para reproduzir falhas.
- Logs estruturados com fase do boot, subsistema, símbolo ausente e motivo de fallback.
- Painel de diagnóstico para renderer, áudio, entrada, memória e sincronização.
- Testes sintéticos e de contrato, separados de dados reais de cartucho.
- Testes visuais e de áudio reproduzíveis.
- Relatório de erro exportável sem incluir ROM, save ou conteúdo extraído.

### 4.14 Integrações opcionais

- Integração com sistemas de conquistas, quando houver suporte legítimo e compatível para Platinum.
- Metadados de jogo e atualizações do próprio Arkeon.
- Atalhos para frontends e launchers externos, sem exigir um launcher específico.
- Presets de controle para dispositivos portáteis e uso em sala de estar.

Essas integrações devem ser opcionais e não podem impedir o funcionamento offline.

## 5. Adaptações necessárias em relação ao Eidos

| Recurso da referência | Adaptação correta no Arkeon |
| --- | --- |
| Pokémon Black / White | Apenas Pokémon Platinum e revisões efetivamente suportadas |
| Seletor Black/White | Seletor de perfil, cartucho, região e revisão suportada |
| Telas e aplicativos de Unova | Telas, menus, Pokétch e recursos reais de Platinum |
| Batalhas no mapa de Unova | Receitas e câmeras próprias para mapas de Platinum |
| Três estilos de UI do Eidos | Três estilos originais do Arkeon, sem copiar a arte ou o código |
| WFC / Union Room | Serviços independentes mapeados para os recursos de Platinum |
| Ferramenta Spot Editor | Editor original de pontos e câmeras de Platinum |
| Mods de Black/White | API e formatos próprios com compatibilidade Platinum explícita |
| Builds para Switch/PS Vita/iOS/macOS | Fora do escopo atual, salvo decisão futura |

## 6. Regras obrigatórias de desenvolvimento

1. Trabalhar exclusivamente na branch `main`. Não criar branches alternativas.
2. Preservar o trabalho existente de cada colaborador. Não reescrever módulos ou commits de outro agente sem pedido explícito.
3. O código de plataforma, runtime, renderer, áudio, interface, ferramentas e serviços do Arkeon deve ser desenvolvido para o projeto, com Rust como linguagem central e C apenas nas fronteiras necessárias à integração autorizada.
4. Eidos é referência funcional e arquitetural. Não copiar seus subsistemas, gameplay, interface, temas, assets, cenas, receitas de câmera ou ferramentas.
5. Reutilização de pequenos componentes externos só pode ocorrer quando houver licença permissiva identificada, compatibilidade técnica comprovada e atribuição integral. O reúso existente está isolado e descrito em `docs/SDK_REUSE.md`; não amplia a permissão para novos componentes.
6. A fonte de jogo continua sendo a revisão autorizada de `pret/pokeplatinum`, obtida no checkout local ignorado pelo Git, com créditos de pret preservados e proveniência por unidade.
7. Não versionar ROMs, firmware, assets, NARC extraídos, saves, patches binários ou dados que reconstruam conteúdo protegido.
8. Não colocar dados de cartucho em CI, artefatos, releases ou issues.
9. Nenhum stub pode fingir que um serviço não implementado teve sucesso.
10. Não declarar o jogo jogável, um modo concluído ou uma plataforma suportada sem execução e testes reproduzíveis correspondentes.
11. Recursos online, downloads de mods e atualizações devem ser opcionais, verificados e desativáveis.
12. Não trocar a prioridade de um boot reproduzível e da progressão local por recursos avançados que dependam de um runtime ainda incompleto.

## 7. Ordem de implementação

A ordem abaixo evita construir menus, mods e serviços de rede sobre um jogo que ainda não inicia.

### Etapa A — Boot nativo confiável
- Completar ABI e serviços necessários ao caminho inicial do jogo.
- Completar cache e leitura dos dados privados do cartucho.
- Completar leitura e gravação segura de save.
- Iniciar o código de Platinum no host sem executar uma CPU ARM.
- Exibir uma primeira cena real ou um erro técnico específico, sem tela preta silenciosa.

**Saída verificável:** boot reproduzível em Windows e Linux; Android entra em seguida com o mesmo contrato de runtime.

### Etapa B — Modo clássico jogável
- Compositor 2D completo para as funções usadas pelo jogo.
- Pipeline 3D de campo.
- Entrada por teclado/controle/toque.
- Áudio do jogo.
- Menu, campo, transições e progressão inicial.

**Saída verificável:** início de jogo, movimentação, áudio, menus e save local funcionando.

### Etapa C — Experiência completa de jogo
- Sistemas de gameplay e batalhas integrados progressivamente a partir da descompilação autorizada.
- Cobertura dos menus e telas de Platinum.
- Saves, backups e recuperação.
- Testes de progressão e regressão por cena.

**Saída verificável:** percurso completo de uma nova partida até os créditos, com matriz de testes e limitações conhecidas.

### Etapa D — Remaster e opções
- Modo de uma tela, fallback por cena e tema.
- Receitas do campo, menus e batalhas.
- Batalhas no mapa real e ferramenta de câmeras.
- Três temas originais.
- Configurações no jogo e atalhos avançados.

**Saída verificável:** alternância Dual/Remaster, menus completos e batalhas Remaster em cenas validadas.

### Etapa E — Launcher e distribuição
- Interface de perfis/cartuchos.
- Gestão de saves, mods e preferências.
- Atualizador verificado e modo independente.
- Pacotes Windows/Linux e APK Android.
- Testes de instalação, atualização, remoção e recuperação.

**Saída verificável:** instalação limpa, seleção de ROM local, criação de perfil e execução sem depender do ambiente de desenvolvimento.

### Etapa F — Mods e ferramentas
- Formatos de mod, manifesto, overrides e compatibilidade.
- Gerenciador no jogo/launcher.
- API declarativa, eventos e sandbox.
- Ferramentas de edição e diagnóstico.
- Integrações opcionais de conquistas.

**Saída verificável:** instalar, verificar, habilitar, desabilitar, atualizar e remover um mod de teste sem corromper o save.

### Etapa G — Recursos online experimentais
- Relay independente.
- Salas, trocas e batalhas compatíveis com Platinum.
- Distribuição de eventos quando tecnicamente e legalmente apropriada.
- Segurança, observabilidade e teste de desconexão.

**Saída verificável:** sessões privadas testadas de ponta a ponta; offline continua funcionando sem rede.

## 8. Critérios de conclusão

Cada recurso terá um estado explícito: **não iniciado**, **em desenvolvimento**, **implementado parcialmente**, **implementado e testado**, **experimental** ou **fora do escopo**.

Um recurso só será considerado implementado e testado quando:
- o código estiver integrado à arquitetura real;
- houver testes apropriados;
- o comportamento tiver sido exercitado numa build da plataforma correspondente;
- limitações e condições de suporte estiverem documentadas;
- não houver dependência de ROM ou dados de jogo nos testes públicos.

Este plano define o alvo funcional do Arkeon. Não altera os critérios técnicos e legais já estabelecidos no README, em `docs/DATA_POLICY.md`, `docs/UPSTREAM_ATTRIBUTION.md`, `docs/SDK_REUSE.md` e `CONTRIBUTING.md`.


---

## 9. Inventário detalhado da superfície do Eidos

Esta seção transforma os recursos observáveis do Eidos em requisitos verificáveis para o Arkeon. Os itens são metas, não afirmações de que já estejam implementados. Quando uma opção depender de um recurso específico de Black/White, ela só será portada se houver equivalente funcional em Platinum.

### 9.1 Modos de apresentação

| Modo / opção | Comportamento de referência | Alvo no Arkeon |
| --- | --- | --- |
| Dual vertical | Duas telas empilhadas | Preservar as duas telas e a relação espacial original |
| Dual horizontal | Duas telas lado a lado | Oferecer layout horizontal, redimensionável |
| Trocar telas | Inverter a posição das telas | Configuração imediata e persistente |
| Espaço entre telas | Ajustar a separação visual | Controle de gap, inclusive zero |
| One Screen / Remaster | Canvas único widescreen | Reorganização sem esticar a imagem DS |
| Fallback por cena | Recuar para duas telas quando uma receita não existe ou falha | Nunca ocultar conteúdo nem deixar tela preta |
| Temas | Três estilos alternáveis no Eidos | Três temas originais Arkeon; não copiar nomes, paletas, fontes ou formas do Eidos |
| Cena de batalha | Cenário original ou mapa real no modo de uma tela | Cenário original e, depois, mapa real de Platinum por local |
| Plataformas de batalha | Mostrar/ocultar os dois níveis de plataforma | Expor somente se a cena Platinum suportar a opção |
| Cores de golpes | Coloração por tipo em textos de batalha | Mapear aos tipos reais de Platinum |
| Haze climático | Aplicar névoa do clima à cena remasterizada | Depende de clima, fog e composição 3D comprovados em Platinum |

O canvas unificado deve organizar, com receitas próprias, título, campo, menu de campo, diálogos, batalha, equipe, mochila, Pokédex, PC, lojas, opções, cartão do treinador, salvamento e demais telas identificadas no inventário de Platinum. Elementos de jogo, botões do aplicativo e áreas de toque devem compartilhar a mesma geometria de layout.

### 9.2 Matriz completa de configurações a oferecer ou avaliar

| Grupo | Opções do Eidos | Requisito de paridade do Arkeon |
| --- | --- | --- |
| Janela | Janela, tela cheia e sem borda; largura/altura lembradas; restauração de janela maximizada | Três modos de apresentação, lembrança segura da geometria e suporte a DPI |
| Escala 2D | Automática ou escala inteira de 1× a 10× | Escala nítida configurável; automático sem distorção |
| Resolução 3D | Automática ou 1× a 6× | Resolução interna separada da escala da interface, limitada pelo hardware |
| Layout | Vertical, horizontal ou uma tela; inverter telas; ajustar espaço | Dual/Remaster, orientação, ordem, gap e fallback |
| Som | Volume principal de 0 a 100% | Volume, balanço estéreo, saída, latência e pausa/retomada |
| Texto | Texto instantâneo; velocidade de texto lenta, média ou rápida | Opção do aplicativo separada da opção nativa de Platinum; preservar esperas/eventos |
| Batalha | Fundo de mapa ou original; plataformas; cor de golpes | Opções equivalentes somente onde Platinum fornecer os dados e estados |
| Controle visual | Ícones de botões do controle atual ou família escolhida | Ícones coerentes com o dispositivo realmente ativo |
| 3D | Contornos desligados ou finos; névoa climática | Expor após testes visuais e com fallback |
| Transições | Original, rápida ou contínua/seamless | Transições originais, rápidas e fluidas, sem perder eventos ou estado |
| Renderização 2D | Composição por CPU ou GPU | Alternância apenas entre caminhos equivalentes e testados |
| Backend gráfico | OpenGL ou backend nativo; no Eidos, D3D12, Metal ou Vulkan conforme a plataforma | Backend apropriado a Windows/Linux/Android; Vulkan/D3D12/OpenGL avaliados por plataforma, sem prometer Metal fora do escopo |
| Sincronização | VSync ligado/desligado e clock DS quando desligado | Separar cadência de simulação da cadência de apresentação |
| Avanço rápido | Segurar ou alternar; 2×, 4× ou velocidade máxima do host | Atalho remapeável no teclado e controle, com indicador e limites seguros |
| Interface | Tema e estilo de ícones | Três temas originais e escala acessível |
| Rede | Sessão, relay, privacidade e estado da conexão | Offline por padrão; conexão opt-in e status explícito |
| Mods | Estado, compatibilidade e preferências | Configuração por perfil e por mod, sem permitir acesso implícito a ROM/save |
| Diagnóstico | Estado de runtime, logs, captura e informações da plataforma | Painel e relatório exportável com dados privados removidos |

### 9.3 Opções originais do jogo e atalhos

O Eidos separa as preferências próprias do port das opções que pertencem ao save. Arkeon deve manter a mesma separação. No Eidos, o conjunto nativo inclui velocidade de texto, cena de batalha, estilo de batalha, som estéreo/mono e uma opção de salvar antes de comunicação por infravermelho. Essa última é específica do fluxo de Black/White e **não deve ser transplantada para Platinum sem equivalente comprovado**.

O contrato de controles que devemos igualar em qualidade inclui:
- Todos os botões DS necessários ao jogo, mais o atalho de avanço rápido, remapeáveis para teclado e controle.
- Até quatro vínculos por botão no modelo do Eidos; o Arkeon pode adotar mais ou menos slots se o desenho próprio ficar melhor, desde que não crie acionamentos duplicados involuntários.
- Regra de conflito explícita: um mesmo controle não deve acionar dois botões acidentalmente.
- Entrada por teclado, mouse, gamepad e toque; conversão correta do ponteiro para a tela virtual nos layouts Dual e Remaster.
- Navegação de menus sem mouse, indicação do controle ativo e repetição de direções com atraso consistente.
- Atalhos reservados do aplicativo e combinações de tela cheia documentados; não roubar teclas silenciosamente.
- Script de entrada e eventos injetados apenas como ferramenta de teste ou serviço de mod com permissão explícita.

### 9.4 Áudio nativo

A referência cobre o fluxo completo de áudio do Nintendo DS: contêiner SDAT; sequências SSEQ; bancos SBNK; arquivos de onda SWAR/SWAV; PCM8, PCM16 e IMA-ADPCM; loop de amostras; sintetização por canais PCM e PSG; sequenciador por trilha; envelopes, pan, prioridade, temporização e mistura multicanal. O Eidos documenta um mixer de 16 canais e testa notas e buffers de áudio contra uma implementação-oráculo.

Para Platinum, a paridade significa primeiro descobrir os formatos realmente usados, mapear as estruturas e reproduzir a temporização de Platinum. Depois serão adicionados controles de volume, dispositivo de saída, latência, pausa/retomada e testes headless. Não basta tocar um arquivo de música: os efeitos, cries, transições, loops e sincronização com o jogo também precisam funcionar.

### 9.5 Launcher, instalador e perfis

A experiência de launcher a atingir inclui:
- Página Play com perfil ativo, versão do runtime e ações separadas para Dual e Remaster quando suportadas.
- Perfis criáveis, renomeáveis, copiáveis e removíveis, com proteção contra exclusão acidental.
- Versões instaladas, versão mais recente e build local; instalação e remoção sem apagar perfis que ainda dependem da versão.
- Download retomável, verificação SHA-256, atualização assinada e recuperação segura se download/instalação falharem.
- Cache de releases com ETag e alternativa de consulta ao feed de releases quando a API principal falhar.
- Página de saves, backups, jogos/sessões e diretórios de dados por perfil.
- Página de mods, índice remoto opcional, badges de procedência, status de compatibilidade e nomes/descrições localizados.
- Configurações globais e individuais por perfil; opção de desativar atualização automática.
- Build local selecionável, integração opcional com frontends externos e linha de comando documentada.
- Navegação total por teclado e controle, sem exigir mouse; foco, rolagem, diálogos, dicas e escala responsiva.
- Links profundos para convites somente quando o protocolo de sessão estiver pronto.

O gerenciador interno também deverá funcionar sem launcher: primeira inicialização, escolha do cartucho, verificação, extração com progresso/cancelamento, gerenciamento básico de mods e acesso às configurações.

### 9.6 Sistema de mods: capacidades completas a avaliar

O Eidos combina camadas de dados, eventos, hooks e serviços. O equivalente do Arkeon deverá ser projetado em camadas independentes:

1. **Pacotes e dados:** manifesto versionado, assets substituíveis, override de arquivo completo e de membro NARC, precedência determinística, integridade, dependências, compatibilidade de revisão, idioma e limite de tamanho.
2. **Regras declarativas:** linguagem restrita para desafios, condições e modificações suportadas, sem carregar código nativo arbitrário.
3. **Eventos estáveis:** eventos tipados de mapa/rota, encontro, captura, recebimento, evolução, movimento, batalha, dano, nocaute, uso de item, cura, compra, troca, aprendizado de golpe, progresso, save e carregamento — somente depois de cada ponto ser localizado e testado em Platinum.
4. **Estado e dados por mod:** armazenamento separado por mod e por slot de save, com versão, migração, checksum e recuperação.
5. **API de leitura/escrita:** party, caixas, Pokédex, dinheiro, itens, flags, mapa e posição, mas apenas com acessores que preservem invariantes e validem limites.
6. **Hooks avançados:** interfaces declaradas para pontos que não cabem em eventos; nenhum endereço ou símbolo de Black/White deve ser reutilizado sem nova auditoria de Platinum.
7. **Serviços do port:** mensagens, perguntas sim/não, configurações, menu próprio, painel de status, relógio, splits, RNG com seed própria, exportação/importação de Pokémon, sessão de pares, avatares, reinício de desafio, handoff de save e entrada externa, conforme as permissões configuradas.
8. **Gerenciador:** ativar/desativar, instalar de arquivo/pasta/índice, atualizar, remover, ordenar, verificar, mostrar origem e compatibilidade, explicar falhas e manter logs por mod.
9. **Segurança:** começar com dados e regras; considerar WebAssembly com limites de memória/tempo e permissões explícitas; não executar bibliotecas nativas de terceiros com privilégios do processo por padrão.

O conteúdo avançado documentado no changelog em desenvolvimento do Eidos também entra na análise: espécies e formas adicionais; cries; tipos e tabela de efetividade; TMs e learnsets; categorias de golpes; handlers parametrizados e combinados; efeitos de golpes e habilidades; animações, scripts e sons de golpes; ajustes de Pokémon de treinadores; inventários de lojas; cura de itens/berries; paletas de ícones; bolas de captura; formas selvagens; limites de partículas; strings e textos localizados; prompts e perguntas de mods; exigência de versão mínima do runtime; testes de saves em cópias isoladas.

A adaptação Platinum deve respeitar os dados e limites reais do jogo. Não se deve prometer espécies, tipos, slots, formas ou recursos posteriores à geração-alvo apenas porque a referência implementa extensões para Black/White. Toda extensão precisa declarar como será armazenada, como se comportará com o mod desativado, como será transferida e como evitará corromper saves vanilla.

### 9.7 Modos de jogo e desafios

A referência de mods enumera os seguintes estilos de desafio. Eles são um catálogo de modos possíveis, não uma afirmação de que todos estejam prontos nem de que todos possam ser reproduzidos em Platinum sem novas APIs:

- **Nuzlocke e variantes:** Nuzlocke, Hardcore Nuzlocke, Wedlocke, Egglocke, Wonderlocke, Randomlocke, Genlocke, Trashlocke, Giftlocke, BallLocke, Monolocke, Apocalocke, Uniquelocke, Snaplocke, Routelocke, Loserlocke, NOHKOlocke, Starlocke, Chesslocke, Zombielocke e Sleeplocke.
- **Cooperativos e competitivos:** Soul Link, Nuzlocke Soul Link, Draftlocke, Taglocke, Race, co-op, Egg/Wonder trade entre jogadores e save handoff.
- **Restrições de equipe:** Monotype, solo com um Pokémon, starter-only, sem evolução, Little Cup, shiny-only, no máximo três Pokémon, limite de BST e espécies permitidas por lista.
- **Restrições de batalha e progresso:** Itemless, sem Centro Pokémon/sem cura, sem PC, pacifista/mínimo de batalhas, low-level, hitless, doubles-only, triples-only, level scaling, inverse battles, sem golpes super efetivos, STAB-only, sem golpes de status, sem TMs, sem lojas, sem grinding, catches limitados, mirror match, chaos battles e permadeath.
- **Modos de informação e controle:** Blind run, Twitch Plays/chat-controlled, Crowd Control, Speedrun com timer/splits, Shiny Hunting, Living Dex, Professor Oak Challenge e Bingo.
- **Ferramentas de execução:** painel de tentativas, contador por rota, mortes, encontros, limites de nível, timer, splits, seed compartilhável, reinício de run, input assistido e exportação de Pokémon.

A ordem para Arkeon é: API de eventos e estado verificável; modo Nuzlocke local de referência; painel e timer; regras compostas; depois modos cooperativos/online. Cada regra deve ter testes de aceitação e mensagens claras. Nunca aplicar uma regra silenciosamente ou depender apenas de um menu que não esteja conectado aos eventos reais.

### 9.8 Multiplayer e serviços de rede

A paridade de rede do Eidos inclui tela Host/Join, nome de jogador, códigos de sala, lobby e roster, confirmação de compatibilidade entre versões/mods, início pelo host, presença em campo por avatares, eventos compartilhados, mensagens de mods, troca de Pokémon/dados, sessões cooperativas, relay próprio com TLS, pausa coordenada e recuperação após desconexões.

No Arkeon, cada função será mapeada para sistemas realmente existentes em Platinum. As experiências online prioritárias a pesquisar são as funções de comunicação originais do jogo, como sala/Union Room, troca e batalha. O relay independente não substituirá a lógica do jogo: ele transportará sessões, com validação de protocolo, autenticação do convite, limites de tamanho, proteção contra replay e telemetria sem dados privados. O modo offline deve continuar completo e não depender da disponibilidade do relay.

### 9.9 Saves, sessão e integridade

O conjunto de qualidades inclui múltiplos saves sem limite artificial baixo, novo jogo sem sobrescrever save existente, slots por perfil, dados separados para partidas multiplayer, manutenção automática de diretórios, recuperação de partidas interrompidas, backups, preservação de saves antigos e dados de mods isolados por slot. O changelog de desenvolvimento do Eidos descreve slots ilimitados e compactação automática; isso será tratado como referência de qualidade, não como implementação estável já publicada.

Para Arkeon, o critério permanece mais rigoroso: validar blocos, checksums, cópia primária/backup e layout antes de escrever; persistir transacionalmente; conservar a versão anterior até a nova estar validada; e nunca mover/compactar saves sem journal ou plano de recuperação.

### 9.10 Desempenho, robustez e ferramentas

- Pacing consistente com o relógio do jogo; VSync e fast-forward não podem alterar acidentalmente o número de frames de simulação.
- Se o render atrasar, permitir pular apenas apresentação quando seguro, não atualizar a lógica em velocidade incorreta.
- Backend GPU com caminho de referência por software e fallback explícito se a inicialização ou a cena falhar.
- Recuperação de perda de dispositivo, limites de memória e falhas de shader; uma cena 3D que falhar deve voltar ao modo seguro em vez de produzir tela preta.
- Captura de tela, gravação curta opcional, logs estruturados e diagnóstico da fase de boot.
- Editor próprio de pontos/câmeras de batalha, inspeção de recursos Nitro e preview local.
- Testes de imagem com cenas sintéticas e comparação de pixels; testes de áudio por eventos e amostras; testes de entrada com scripts; testes de saves em cópias isoladas.
- Build e smoke tests separados para Windows x64, Linux x64 e Android arm64; compatibilidade Android exige teste em dispositivo, não apenas linkagem.
- Acessibilidade operacional: navegação sem mouse, escala de interface, feedback de foco/controle, mensagens claras e opções que não escondam falhas.

## 10. Estado da referência e limites de interpretação

A comparação desta revisão usa:
- Eidos `main` consultada em 02/12/2026: `3a1427397ca6de66e07466d2a6e7d52797e23e65` (HEAD observado nesta revisão).
- Última release publicada consultada: `v0.2.7`, publicada em 26/11/2026.
- A seção `0.2.8` do changelog de `main` é tratada como trabalho em desenvolvimento, não como release estável.
- Arkeon `main` nesta atualização: `dd6bd564c5744802597402fd2befbe746544fe26f428275c4c6281506df510ea` (`style(cartridge): satisfy clippy table alignment checks`).

O catálogo da referência foi baseado no README e nas documentações de configurações, temas, entrada, áudio, gráficos, launcher, mods, modos de desafio, multiplayer e changelog. Mudanças futuras do Eidos exigem nova revisão; não serão incorporadas automaticamente.

## 11. Priorização de desenvolvimento no Arkeon

A paridade total não deve inverter a ordem do projeto. As funcionalidades ficam organizadas em quatro níveis:

1. **P0 — Jogo nativo confiável:** serviços ABI do caminho de boot, cache privado do cartucho, save íntegro, runtime/scheduler, cena de boot, 2D/3D, áudio e controles básicos. Sem isso, launcher, mods ou rede seriam apenas telas sem jogo.
2. **P1 — Experiência de uso:** Dual Screen completo, janela/tela cheia, configurações persistentes, teclado/controle/toque, escalas, áudio, múltiplos perfis/saves e primeira versão de launcher.
3. **P2 — Paridade avançada:** Remaster por cena, três temas originais, batalhas no mapa, opções visuais avançadas, ferramentas de câmeras e sistema de mods verificável.
4. **P3 — Ecossistema:** modos de desafio, índice de mods, integrações externas, relay, co-op, trocas/batalhas online e distribuição de eventos.

Cada item deve ser marcado como não iniciado, em desenvolvimento, parcialmente implementado, implementado e testado, experimental ou fora do escopo. Não se deve marcar uma categoria inteira como pronta quando apenas uma parte funciona.


## 12. Incrementos recentes confirmados na referência

Esta seção separa recursos visíveis na última release publicada dos recursos que aparecem no changelog da branch principal do Eidos. Ela complementa as matrizes anteriores e evita que uma funcionalidade em desenvolvimento seja tratada como estável.

### 12.1 Recursos da release publicada v0.2.7

- [ ] **Teclado virtual completo:** entrada de até 64 caracteres, navegação por cursor, alternância entre letras maiúsculas/minúsculas, layout alfabético e símbolos, confirmação/cancelamento e suporte a controles e toque.
- [ ] **Campos protegidos:** entrada mascarada para senhas e opção explícita de revelar/ocultar o conteúdo.
- [ ] **Clipboard:** colar códigos de convite e endereços no fluxo de entrada de sessão, com validação antes de conectar. No Arkeon, isso só é habilitado quando o serviço de salas existir.
- [ ] **Gerenciador de mods dentro do jogo:** listar, ativar/desativar e administrar mods sem depender do launcher.
- [ ] **Perfil standalone:** permitir usar o jogo sem instalar ou manter o launcher aberto, conservando perfis e preferências compatíveis.
- [ ] **Seleção por linha de comando:** iniciar um perfil/cartucho específico e selecionar opções de janela/layout sem exigir a interface do launcher.
- [ ] **Perfis e dados separados:** dados, saves e configurações de cada perfil/cartucho não podem se misturar. Para Platinum, o seletor de versão Black/White é substituído pela seleção de revisão/região/idioma efetivamente validada.
- [ ] **API de mods versionada:** compatibilidade por versão de API, capacidades declaradas, logs, serviços e campos de retorno de 64 bits testados em Windows/Linux/Android.
- [ ] **Configurações próprias de mods:** abas, toggles, steppers, opções de texto, campos mascarados, botões de ação e mensagens de estado com validação.
- [ ] **Rede e serviços de mods:** requests HTTPS, verificação TLS, relógio, hash do jogo, notificações e leitura de estado apenas por interfaces autorizadas.
- [ ] **Compatibilidade por jogo/perfil:** mod incompatível deve aparecer como indisponível, explicando qual perfil, revisão ou versão do runtime é exigido.
- [ ] **Lobby e sessão:** exibir nome, código, participantes, compatibilidade e estado de prontidão; nunca deixar uma tentativa de conexão bloquear o loop do jogo.

### 12.2 Recursos registrados no changelog de desenvolvimento v0.2.8

Os pontos abaixo constam da seção 0.2.8 do CHANGELOG.md na branch principal consultada, mas não são classificados aqui como parte da release publicada v0.2.7.

- [ ] **Launcher:** metadados para integração opcional com RecompLauncher, badges de procedência de mods, listagens de mods localizadas e escala proporcional da interface.
- [ ] **Catálogo avançado de mods:** extensões de espécies, formas e cries; tipos e tabela de efetividade; TMs e learnsets; parâmetros e combinação de handlers; efeitos adicionais de golpes/habilidades; categorias de golpes; animações, scripts, sons e partículas.
- [ ] **Tabelas de jogo:** configurações para Pokémon de treinadores, lojas, cura de itens/berries, paletas de ícones, Poké Balls e formas de encontros selvagens.
- [ ] **Localização de mods:** textos por idioma, fallback gramatical, strings próprias, mensagens acentuadas, quebra de linha e perguntas Sim/Não.
- [ ] **Compatibilidade e testes:** versão mínima de runtime por mod, catálogo de capacidades e teste de saves numa cópia isolada.
- [ ] **Dados por save:** dados extras por mod e por slot, mantendo o save-base compatível sempre que possível.
- [ ] **Slots de save ampliados:** quantidade de slots sem limite artificial baixo, diretórios separados para sessões e manutenção/compactação recuperável sem sobrescrever arquivos.
- [ ] **Configurações localizadas:** textos do Settings e da interface online disponíveis em vários idiomas.
- [ ] **Desempenho:** pular apresentação de frames atrasados sem pular a lógica do jogo, otimizar o compositor 2D por scanline e reduzir custo do rasterizador 3D sem alterar o resultado visual.

Cada item acima deverá ser adaptado ao código, às estruturas de dados e aos limites de Pokémon Platinum. Extensões de espécie, tipos, formas, golpes e itens exigem um estudo explícito sobre IDs, tamanhos de tabelas, compatibilidade de save, interoperabilidade e comportamento quando o mod for desativado. Não importar estruturas de Gen V como se fossem estruturas de Gen IV.

### 12.3 Critério para manter a matriz atualizada

- Registrar a versão/revisão do Eidos consultada e a data da análise.
- Classificar cada recurso como release publicada, changelog em desenvolvimento, experimental ou descontinuado.
- Só adicionar um recurso ao escopo do Arkeon após identificar seu equivalente em Platinum e a dependência técnica.
- Atualizar o status do Arkeon somente após implementação, integração, teste e evidência por plataforma.
- Não transformar cada item do Eidos em uma opção de menu vazia: a opção só aparece quando existe comportamento real, e estados não suportados explicam a limitação.

### 12.4 Atualização da referência em 02/12/2026 — HEAD 3a142739

A revisão mais recente consultada contém incrementos que devem orientar a qualidade do Arkeon, sem transplante de código:

- **Renderização OpenGL e amostragem de textura:** `3a142739` corrige o vazamento de coordenadas de textura em pixels de borda sob multisampling, mantendo a consulta dentro da faixa que pertence ao polígono. Para Platinum, a meta equivalente é impedir sangramento entre regiões/atlas e validar bordas com amostras sintéticas e imagens-oráculo quando o renderer 3D do Arkeon existir. Não copiar o shader nem a implementação.
- **Dumps modificados:** `c78a975` separa imagens verificadas, modificadas, danificadas e incompatíveis. O Eidos permite jogar um dump modificado quando o jogo/idioma é suportado, o CRC do cabeçalho está correto e a imagem não está truncada; a instalação, a verificação dos dados extraídos e o launcher compartilham essa decisão. No Arkeon, `validate_platinum_image_layout` é apenas uma etapa estrutural adicional. Ainda faltam hashes/revisões conhecidas, classificação explícita verified/modified/damaged/unsupported e integração ao instalador. Nunca tratar CRC válido isoladamente como autenticidade nem declarar a imagem jogável por causa dessa rotina.
- **Fidelidade das interfaces próprias do jogo:** `cdcc396` mantém a animação original de obtenção de insígnias antes de apresentar o cartão no modo de uma tela. `61b0a9` corrige cursor e busca da Pokédex e a tela de esquecer golpes. A adaptação Platinum deve preservar os estados e animações reais de Platinum; telas, dados e fluxos exclusivos de Black/White não devem ser copiados.
- **Recursos exclusivos de Black/White:** `f3c843` implementa Tag Log e ajuda do C-Gear no modo de uma tela. Não há equivalência direta em Platinum; esses recursos não entram no Arkeon com os mesmos nomes ou comportamento. Só se avaliam interfaces próprias para sistemas reais de Platinum, como Pokétch, Underground, Union Room e Contests, depois de auditar seus callsites e dados.
- **Qualidade de falha e fallback:** a referência recente continua privilegiando o comportamento do próprio jogo quando uma cena ou recurso avançado não pode ser produzido. No Arkeon, um Remaster sem receita, mapa, modelo ou memória suficiente deve recuar de forma explícita para a apresentação Dual/original e registrar o motivo, nunca fabricar uma cena ou deixar uma tela preta.

O inventário funcional das seções 4 e 9 continua sendo a meta de paridade: modos Dual/uma tela, três temas originais, renderer 2D/3D, áudio, controles, configurações, saves, launcher/instalador, mods, ferramentas e recursos online que tenham equivalente real em Platinum. O catálogo completo não significa que esses recursos já estejam implementados nem autoriza ativar opções sem integração e testes.


### 12.5 Atualização da referência em 02/12/2026 — HEAD 585494cde

A consulta contínua foi atualizada após o avanço de `Project-Holon/eidos/main` para `585494cde25dad4a663d2e46ea58448e542034a3`, cujo commit foi publicado em 02/12/2026 às 23:12:49 UTC. O commit anterior é `3a1427397ca6de66e07466d2a6e7d52797e23e65`.

- **Batalhas em mapas reais — Pinwheel Forest:** a revisão atual ajusta a relação entre altura caminhável e terreno sob superfícies transparentes, mantém a continuidade visual do fundo de lagoas sob as margens e preserva a ordem determinística de decals na mesma altura. A lição de qualidade para Platinum é tratar elevação, água, margens, transparência e ordenação de superfícies com dados e cenas próprios do jogo-alvo. Não reutilizar mapas, câmeras, modelos, receitas ou código de Unova.
- **Versão publicada versus desenvolvimento:** a release publicada mais recente consultada continua sendo `v0.2.7`, publicada em 26/11/2026. A seção `0.2.8` no changelog da branch `main` continua sendo desenvolvimento não lançado. Recursos listados nela não devem ser anunciados como parte de uma release estável do Eidos nem como já implementados no Arkeon.
- **Paridade de mods em Platinum:** o catálogo de desenvolvimento da `0.2.8` amplia espécies, formas, cries, tipos, TMs, efeitos, tabelas de treinadores/lojas/cura, Poké Balls, formas selvagens, textos localizados e dados por save. Cada capacidade deve ser auditada contra as estruturas Gen IV, os limites reais de Platinum, o formato do save e o comportamento ao desativar um mod. Recursos específicos de Gen V, como dados da Pokédex de Unova ou itens/mecânicas de Pokémon Black/White, não são transferidos automaticamente.
- **Instalação e classificação de cartuchos:** as melhorias recentes do Eidos distinguem dumps verificados, modificados, danificados e incompatíveis e propagam a decisão entre instalação, dados extraídos, perfis e launcher. O Arkeon ainda precisa de um fluxo próprio e unificado para Platinum. CRC e validação estrutural não provam autenticidade nem, isoladamente, autorizam iniciar o jogo.
- **Critério de implementação:** esta atualização altera somente a referência e o plano de paridade. Não muda o estado de implementação dos subsistemas do Arkeon. Uma capacidade só muda de status após código integrado, testes reproduzíveis e evidência da plataforma correspondente.


### 12.6 Atualização de áudio em 03/12/2026 — Eidos HEAD 1800ae6

A revisão pública contínua consultou Project-Holon/eidos/main em 1800ae6d2b64f699367610300d816317a5f67d5c e releu docs/audio.md. A documentação mantém uma fronteira explícita entre o engine de áudio do host (formatos SDAT/SSEQ, resolução, mixer/vozes e testes headless) e o driver ARM7 que o jogo chama por meio dos serviços de som do SDK. Ela também descreve a saída nominal de 32.768 Hz e a arbitragem dos 16 canais como qualidades de referência. Essa documentação é usada apenas para orientar o escopo e os contratos; nenhuma implementação, código ou estrutura interna foi copiada.

**Incremento próprio do Arkeon:** SdatSequenceAudioResolver valida o vínculo INFO SEQ→BANK e interpreta o SBNK uma vez ao criar o contexto da sequência. Os arquivos SWAR são analisados sob demanda e armazenados por slot local WAVEARC, limitados a quatro entradas; PSG não inicializa cache de SWAR. resolve_timeline_notes reaproveita uma única instância ao percorrer as notas e continua preservando ticks, volume, pan, transpose e outros parâmetros. As amostras SWAV continuam zero-copy e emprestadas do SDAT. Teste sintético verifica que duas notas do mesmo banco e slot provocam apenas um parse SWAR.

**Estado e limites:** esta etapa reduz parsing repetido e prepara a vida útil das fontes de voz, mas ainda não reproduz som. Não há cursor PCM por voz, reamostragem/pitch, envelope, duração convertida para frames, gerador PSG, mixer, arbitragem de 16 canais, saída por dispositivo ou integração com o driver de som chamado pelo jogo. A separação do engine host e do driver ARM7 permanece obrigatória para as próximas etapas.



### 12.7 Incremento de voz PCM em 03/12/2026 — Eidos HEAD 9b9a9da

A referência pública foi atualizada para Project-Holon/eidos/main em 9b9a9dab4b3326059058c8a42c0ac4cc0aaa9875. O docs/audio.md dessa revisão continua descrevendo o engine do host como camada própria de áudio, com vozes reamostradas linearmente, estado de amostra e fase preservado entre chamadas em blocos, loop no intervalo declarado e saída nominal de 32768 Hz. O commit HEAD muda a apresentação 3D em uma tela e não altera a documentação de áudio consultada. A referência serve apenas para comportamento esperado; nenhum código, arquivo ou estrutura interna foi copiado.

**Incremento próprio do Arkeon:** SwavPcmVoice usa o cursor SWAV incremental já existente e calcula sampleRate / outputRate * 2^((playedNote - baseNote)/12). O estado atual/próxima amostra e a fase fracionária persistem no objeto de voz. A interpolação linear cruza a fronteira de loop com o próximo valor entregue pelo cursor, incluindo o estado restaurado de IMA-ADPCM. render não aloca memória, produz mono em escala PCM16 representada por f64 e deixa ganho, envelope, pan, clipping e soma de canais para o futuro mixer. A taxa de saída é parâmetro explícito; 32768 Hz é a referência nominal, não uma constante imposta à API.

**Verificação sintética:** testes cobrem meia taxa de fonte, pitch de uma oitava, interpolação no loop, igualdade bit a bit de renders em blocos diferentes, entrada IMA-ADPCM, fim natural one-shot, sample vazio e rejeição de taxa/passo extremos.

**Limites:** não há envelope ADSR, gates de duração SSEQ convertidos em frames, PSG, mixer/arbitragem dos 16 canais, callback/dispositivo de áudio ou integração com o driver ARM7 chamado pelo jogo. O avanço baseado em sampleRate não reinterpreta o campo de timer SWAV. A compatibilidade do cálculo de pitch e temporização ainda precisa ser comparada com o comportamento de Pokémon Platinum usando dados locais do usuário e referências documentais do SDK, sem incorporar samples protegidos no repositório.


### 12.8 Conversão temporal SSEQ em 03/12/2026 — Eidos HEAD 134d324

A consulta contínua foi atualizada para Project-Holon/eidos/main em `134d32405bdf7a125411a8a7e46dd433836989f3`, commit de 03/12/2026 às 11:32:28 UTC. A documentação pública `docs/audio.md` mantém a expectativa de um motor host com mapa de andamento, eventos posicionados numa taxa de saída explícita e estado de voz independente do callback/dispositivo. Ela também diferencia esse engine host do driver ARM7 chamado pelo jogo. Nenhum código, arquivo, estrutura ou implementação interna do Eidos foi consultado ou copiado.

**Incremento próprio do Arkeon:** `SseqFrameTimeline` converte os eventos da linha do tempo, ainda expressos em ticks, para frames absolutos. Usa 48 ticks por semínima, andamento inicial de 120 BPM e mudanças globais `0xE1`, aceitando explicitamente 1..=240 BPM conforme a documentação técnica pública de SSEQ. O acumulador Q32.32 preserva frações de frame entre segmentos de andamento e arredonda cada instante absoluto com empate para o inteiro par. Cada nota expõe o frame de início e o frame de key-off calculado a partir da sua duração; key-off não encerra a leitura da amostra one-shot.

**Verificação sintética:** os testes cobrem o andamento padrão, mudança de tempo numa trilha enquanto outra nota está ativa, mudanças múltiplas no mesmo tick, arredondamento absoluto sem deriva por tick, rejeição de andamento inválido e taxa de saída zero. A fórmula representa a grade musical contínua do host mixer; não pretende imitar a cadência aproximada de interrupção do timer ARM7 (~5,2 ms).

**Limites:** não há ainda envelope ADSR aplicado à voz, PSG, mixer/arbitragem de 16 canais, callback/dispositivo ou integração com o driver ARM7. A conversão do byte SBNK e dos overrides SSEQ para taxas/curvas do envelope continua pendente de validação específica do SDK e dos recursos Platinum selecionados pelo usuário.


### 12.9 Núcleo ADSR PCM em 03/12/2026 — Eidos HEAD 134d324

A consulta contínua voltou a conferir Project-Holon/eidos/main, HEAD `134d32405bdf7a125411a8a7e46dd433836989f3` (03/12/2026 às 11:32:28 UTC). O HEAD atual é `134d32405bdf7a125411a8a7e46dd433836989f3` (03/12/2026 às 11:42:04 UTC; 08:42:04 em Belém); o commit mais recente ajusta a tela do Pokédex e altera apenas `engine/ui/assets_icons.c`, `engine/ui/kit.h` e `engine/ui/recipe_dex.c`, sem mudar `docs/audio.md`. A documentação pública do áudio descreve a forma de envelope linear usada no mixer host e, separadamente, o driver ARM7 que recebe as chamadas do jogo. A referência é funcional e documental; nenhum código interno do Eidos foi consultado ou reutilizado.

**Pesquisa técnica:** as descrições Nitro consultadas documentam os campos SBNK Attack, Decay, Sustain e Release no intervalo 0..127, com os três primeiros sendo taxas/nível conforme o campo e valores maiores acelerando Attack/Decay/Release. SSEQ também possui overrides por trilha nos comandos 0xD0 a 0xD3. As fontes abertas confirmam os sentidos gerais, mas a página comunitária de articulação referencia uma tabela de transformação cujo link está indisponível. Não foi encontrada evidência primária suficiente para mapear diretamente esses bytes a milissegundos/frames. A conversão bruta permanece deliberadamente não implementada.

**Incremento próprio do Arkeon:** PcmAdsrConfig descreve tempos de Attack/Decay/Release já expressos em frames e sustain como fração linear. PcmAdsrEnvelope mantém a máquina de estados entre blocos, suporta tempos zero, key-off durante o ataque, release a partir do nível atual e key-off idempotente. SwavPcmVoice::render_with_envelope multiplica somente as amostras efetivamente escritas pela fonte; o chamador separa os blocos no frame de key-off calculado por SseqFrameTimeline. O módulo não aloca memória no caminho por frame.

**Verificação sintética:** os testes cobrem as quatro fases, nível intermediário de release, fases instantâneas, key-off durante Attack, chamadas repetidas de key-off, continuidade entre blocos, rejeição de sustain inválido e aplicação do envelope sobre uma voz PCM one-shot.

**Limites:** esta é a máquina de envelope do host com tempos explícitos, não a conversão final do protocolo NitroSDK. O Arkeon ainda não liga automaticamente os valores SBNK nem os overrides SSEQ ao envelope; PSG, mixer/arbitragem de 16 canais, saída de dispositivo e integração com chamadas de som ARM9/SND/ARM7 também permanecem pendentes.


### 12.10 Overrides ADSR por trilha e release desabilitado em 03/12/2026 — Eidos HEAD 726b752

A referência contínua foi atualizada para Eidos `726b7523dc2fef80977cf24cb0950349df897b0c` (03/12/2026 às 12:24:15 UTC; 09:24:15 em Belém). O último commit público altera o fluxo de criação do nome do jogador e testes de UI, sem modificar `docs/audio.md`; o escopo de áudio host/driver continua o mesmo.

**Confirmação técnica:** a documentação pública `SNDInstData` do TWL SDK estabelece os campos Attack/Decay/Sustain/Release e reserva o valor 255 de Release para `SND_BANK_DISABLE_RELEASE`. O comportamento documentado é não iniciar release mesmo após key-off. As descrições públicas de SSEQ confirmam D0 Attack, D1 Decay, D2 Sustain e D3 Release. A documentação comunitária de articulação expõe o sentido de rates/nível e o algoritmo do acumulador do player, mas sua tabela de transformação para cada byte está indisponível; nenhuma equivalência de rate para milissegundos/frames foi inventada.

**Incremento do Arkeon:** `SseqAdsrOverrides` guarda os quatro overrides por trilha e inclui um snapshot em cada evento Note. `SdatAdsrParameters` combina os valores presentes com os bytes do NoteInfo selecionado e preserva o valor bruto 255. `PcmAdsrConfig::without_release` e a máquina `PcmAdsrEnvelope` agora mantêm a fase Sustain após key-off quando o release está desabilitado. Os parâmetros ainda não são traduzidos automaticamente em tempos/ganhos.

**Verificação sintética:** testes asseguram que os overrides são carregados para a nota, o default SBNK sobrevive quando não há override, os overrides não configurados permanecem ausentes, o sentinela 255 passa pela resolução e a envelope permanece em sustain mesmo após key-off.

**Limites:** a tabela numérica de transformação para Attack/Decay/Release e a representação de ganho da escala interna Nitro ainda não estão suficientemente confirmadas para produzir frames equivalentes ao driver. O mixer e a integração ARM7 permanecem etapas separadas.


### 12.11 Geradores PSG square e noise em 03/12/2026 — Eidos HEAD 9fcbf49

A revisão funcional contínua consultou Project-Holon/eidos/main em `9fcbf493db60036eca5cf2b565e33ed0f887b15a` (03/12/2026 às 12:36:49 UTC). O commit mais recente altera somente a interface do Pokédex; `docs/audio.md` permanece sem mudanças desde a revisão anterior de áudio. O documento público descreve a diferença entre onda quadrada e ruído, a persistência de fase/estado entre blocos e o papel do timer de canal. Para o contrato do hardware, foram consultados GBATEK e DSTek: os canais PSG retangulares e de ruído usam clocks de canal, o duty percorre oito posições e o ruído é um sinal digital retido entre clocks. Nenhum código, arquivo, asset ou estrutura interna do Eidos foi copiado.

**Incremento próprio do Arkeon:** o novo módulo `psg_voice` implementa `PsgSquareVoice` e `PsgNoiseVoice`. A voz quadrada começa na fase baixa e avança uma das oito posições de duty a cada clock do canal. A voz de ruído mantém um registrador Galois de 15 bits, inicializado em `0x7FFF`, com feedback `0x6000`; o nível digital é retido entre clocks do timer, sem interpolação. Ambas acumulam a fração de clocks entre frames, preservam estado entre blocos, produzem mono bipolar em escala PCM16 por `f64` e não alocam durante `render`. A taxa máxima e o orçamento de clocks por frame são validados antes da criação da voz.

**Verificação sintética:** os testes cobrem os oito seletores de duty, começo no período baixo, sequência inicial de estados LFSR, sample-and-hold, presença dos níveis alto e baixo, render idêntico em blocos diferentes e rejeição de configurações inválidas.

**Limites:** a seleção do gerador já está registrada em `SdatResolvedNote`, mas ainda não há criação automática de vozes a partir de `SdatTimelineNote`, conversão de tecla/transposição/base note em timer, aplicação integrada de ADSR, volume e pan, clipping, soma de canais, arbitragem dos 16 canais, callback/dispositivo ou ligação com o driver ARM7 chamado pelo jogo. O duty selector 7 diverge em referências secundárias: GBATEK o lista como saída de 0%, enquanto uma cópia do DSTek o classifica como reservado/proibido; o Arkeon o representa como nível sempre baixo, pendente de confirmação com bancos Platinum selecionados localmente.


### 12.12 Timer PSG e criação de vozes a partir de notas SDAT em 03/12/2026 — Eidos HEAD 9fcbf49

A referência funcional consultada foi Project-Holon/eidos/main, HEAD `9fcbf493db60036eca5cf2b565e33ed0f887b15a` (03/12/2026 às 12:36:49 UTC; 09:36:49 em Belém). O último commit altera a apresentação do Pokédex, sem mudanças na documentação pública de áudio. Foram lidos os contratos de alto nível em `docs/audio.md` e verificados os detalhes públicos do timer de som no TWL SDK `SND_SetChannelTimer`, na definição `SNDInstData` e em GBATEK. A amostra pública do SDK calcula o timer da nota a partir de A4=440 Hz e de um fator de oito para os canais PSG. Nenhum código, estrutura interna, script ou asset do Eidos foi copiado.

**Incremento próprio do Arkeon:** `PsgChannelTimer::for_midi_note` converte a nota SSEQ/MIDI em taxa-alvo, quantiza o período para ticks inteiros usando o clock DS de 16.756.991 Hz e expõe o período positivo e o valor de recarga de 16 bits. A conversão recusa notas fora do domínio MIDI e períodos fora de `0x10..=0xFFFF`. `SdatTimelineNote::create_voice` cria uma `SwavPcmVoice` com a raiz SBNK e tecla efetiva `key + transpose`, ou cria PSG Square/Noise usando o timer calculado. O duty Square é limitado ao campo de três bits. `SdatAudioVoice` fornece render mono por um método comum e mantém as fontes/estados incrementais separados.

**Verificação sintética:** testes cobrem A4→timer 4761 ticks, recarga `0xED67`, erro para nota e período fora de faixa, criação de voz PCM com transpose, criação de PSG Square e Noise e rejeição de tecla efetiva fora do intervalo 0..=127. Os testes de renderização por blocos dos osciladores continuam aplicáveis.

**Limites:** o `PsgChannelTimer` modela a quantização ideal por ticks inteiros com referência de nota de temperamento igual; sua igualdade numérica exata com a tabela interna de `SND_CalcTimer` ainda não foi comparada com o driver usando recursos Platinum locais. As vozes retornam mono bruto e ainda não aplicam ADSR convertido, velocidade, volume, pan, clipping, soma estéreo ou gates no frame. Mixer/arbitragem de 16 canais, saída por dispositivo e integração de chamadas ARM9/SND/ARM7 permanecem pendentes. Notas que demandam timer fora da faixa do hardware falham explicitamente, sem wrap.

Referências de contrato:
- https://twlsdk.randommeaninglesscharacters.com/docs/twl/TwlSDK/snd/SND_SetChannelTimer.html
- https://twlsdk.randommeaninglesscharacters.com/docs/twl/TwlSDK/snd/SNDInstData.html
- https://mgba-emu.github.io/gbatek/#nds-sound-control-registers
- https://git.randommeaninglesscharacters.com/rvtr/twl_wrapsdk/commit/e342d61547499c3720ca42166e37fc8bb9569671


### 12.13 Mixer estéreo host de 16 vozes em 03/12/2026 — Eidos HEAD 9fcbf49

A revisão contínua consultou Project-Holon/eidos/main no HEAD `9fcbf493db60036eca5cf2b565e33ed0f887b15a` (03/12/2026 às 12:36:49 UTC). Foi relida a documentação pública `docs/audio.md`, que descreve um mixer host estéreo de 16 canais, com renderização incremental, pan, ADSR, clipping e geradores PCM/PSG. O documento também deixa claro que o mixer host e o driver ARM7 chamado pelo jogo são camadas distintas. Nenhum código, arquivo, estrutura ou ferramenta interna do Eidos foi copiado.

**Incremento original do Arkeon:** `SdatStereoMixer` recebe vozes PCM/PSG já criadas e inicialmente reserva espaço para 16 entradas, mas não limita a polifonia host a esse número. Soma as vozes em ordem de inserção, aplica ganho linear e pan host explícitos, aceita uma envelope ADSR em frames para qualquer tipo de voz, gera saída estéreo intercalada e limita a amplitude ao intervalo PCM16. A reserva de memória ocorre na inserção; o render não aloca. Vozes PCM one-shot são removidas depois de seu último frame. `note_off_all` encaminha key-off às envelopes ativas.

**Verificação sintética:** testes cobrem pan totalmente esquerdo/direito, envelope aplicada a PSG, continuidade de estado entre blocos, rejeição de buffer ímpar e parâmetros inválidos, crescimento para mais de 16 vozes e clipping da soma.

**Limites importantes:** os controles do mixer são normalizados do host e não convertem automaticamente os campos Nitro de volume, pan, velocidade ou ADSR. A tabela numérica de conversão ADSR continua pendente de confirmação; o sequenciador ainda precisa dividir os blocos nos frames de key-off e encaminhar os handles. A arbitragem/roubo por prioridade dos 16 canais físicos do driver DS continua separada e não implementada. Não existe callback/dispositivo de áudio nem integração com as chamadas de som do jogo. Portanto, esta etapa fornece um mixer host testável, não reprodução de áudio em Pokémon Platinum.



### 12.14 Polifonia host expansível e key-off por voz em 03/12/2026 — Eidos HEAD a5ca8ba

A revisão contínua consultou Project-Holon/eidos/main no HEAD `a5ca8ba56baa9ea02b2311879887f8717c3259f8` (03/12/2026 às 13:13:39 UTC; 10:13:39 em Belém) e releu `docs/audio.md` (blob `24c78646666c0f2a8e8316e0c18e6c7b1bba6f8c`). A documentação pública separa o mixer host — que cria uma voz independente por nota e pode ter 19 vozes simultâneas — dos 16 canais físicos do hardware DS, compartilhados pelo driver por prioridade, com notas em release como primeira opção de substituição. Ela também descreve saída nominal de 32768 Hz, render incremental, ADSR, pan e clipping. A documentação foi usada somente para comportamento e desenho conceitual; nenhum código, estrutura interna, script, dado de jogo ou asset do Eidos foi copiado.

**Correção arquitetural:** a capacidade de 16 canais do hardware não pode ser aplicada como limite rígido de vozes do mixer host. O mixer e o alocador do driver precisam ser subsistemas separados: o primeiro mantém as vozes das notas e mistura suas amostras; o segundo reproduz a arbitragem de canais físicos e as prioridades do driver ARM7. Uma sequência com mais de 16 notas simultâneas não deve ser truncada pelo mixer host antes que a arbitragem correta seja aplicada.

**Incremento original do Arkeon:** `SdatStereoMixer` agora reserva inicialmente 16 posições, mas cresce sob demanda usando `Vec::try_reserve`, reportando falha de reserva em vez de impor um teto artificial. `SdatVoiceHandle` fornece identidade estável e monotônica durante a vida do mixer. `push_voice_with_handle` e `push_voice_with_envelope_and_handle` devolvem handles; `note_off(handle)` encaminha key-off somente à envelope da voz correspondente. Uma voz é removida quando sua fonte termina ou quando sua envelope completa o release — inclusive PSG, cuja fonte é contínua. A limpeza acontece ao redor do bloco, não a cada frame. Ganho zero e envelope em silêncio deixam de entrar na soma, mas a fonte e a envelope continuam avançando para preservar a linha temporal.

**Verificação sintética:** teste adiciona 19 vozes simultâneas ao mixer host; testes adicionais validam handles distintos, key-off direcionado a uma única nota, rejeição de handles expirados e liberação de uma voz PSG após o fim da envelope. O teste de continuidade confirma que uma envelope concluída deixa de ocupar uma entrada ativa. Linux e Windows continuam sendo as plataformas de teste nativo; Android arm64 é validado por compilação cruzada no pipeline CI.

**Limites:** a arbitragem dos 16 canais físicos, o algoritmo completo de prioridade/roubo, a reserva de canais PSG específicos, os grupos de jogadores, o mapeamento de mutes e flags do driver ainda não foram implementados. A conversão dos parâmetros Nitro de volume/pan/velocidade/ADSR permanece pendente de validação quantitativa. Ainda não há callback/dispositivo nem integração com o driver ARM7 e as chamadas de som do jogo; o incremento não comprova reprodução de áudio no Pokémon Platinum.


### 12.15 Prioridade de sequência e de trilha preservadas em 03/12/2026 — Eidos HEAD a5ca8ba

A referência principal foi revista em Project-Holon/eidos/main no HEAD `a5ca8ba56baa9ea02b2311879887f8717c3259f8` (03/12/2026 às 13:13:39 UTC; 10:13:39 em Belém). A documentação pública de áudio do Eidos mantém a separação entre as vozes do mixer host e a arbitragem do conjunto de 16 canais físicos no driver. Para os parâmetros de prioridade do formato, foram consultadas as especificações públicas NitroStudio2 Sound Data/SSEQ, OpenKh SDAT e GBATEK, além da lista de APIs NITRO Composer do TWL SDK. Essas referências identificam, no registro INFO SEQ, os campos Channel Priority (CPR), Player Priority (PPR) e Player ID (PLY); o comando SSEQ `0xC6` altera a prioridade da trilha. Nenhuma implementação interna ou recurso do Eidos foi copiado.

**Incremento original do Arkeon:** `SdatInfoEntry` agora expõe `sequence_channel_priority()`, `sequence_player_priority()` e `sequence_player_id()` para entradas SEQ. `TrackState` preserva a prioridade explícita definida por `SSEQ Priority (0xC6)`; cada `SseqTimelineEvent::Note` captura esse valor. `SdatArchive::resolve_timeline_notes` transfere CPR, PPR, PLY e a prioridade da trilha separadamente para `SdatTimelineNote`. Quando a trilha ainda não executou C6, `track_priority` permanece `None`, sem atribuir um default não confirmado. A prioridade da sequência não é combinada automaticamente com a prioridade da trilha.

**Verificação sintética:** o parser INFO verifica CPR/PPR/PLY em offsets distintos; o sequenciador verifica C6 aplicado antes de uma nota e preserva None sem C6; a resolução completa SSEQ→INFO→SBNK→SWAR→SWAV verifica que os quatro metadados chegam à nota PCM sem alterar a seleção de banco ou os parâmetros de pitch/volume.

**Limites:** esta etapa só preserva os metadados necessários à arbitragem futura. O algoritmo de comparação e roubo de canais, ordem em caso de empate, relação exata entre prioridade CPR e C6, prioridade de player, limites de polifonia por player/trilha, máscaras de canais alocáveis, reservas de hardware, prioridade especial de vozes em Release e política de descarte ainda não foram implementados nem inferidos. O próximo alocador deverá tratar separadamente a prioridade do player, a prioridade da sequência/trilha e os estados das vozes; os 16 canais são uma restrição do driver/hardware, não do mixer host. O incremento não adiciona saída por dispositivo nem prova reprodução real de áudio em Pokémon Platinum.

Referências consultadas:
- https://gota7.github.io/NitroStudio2/specs/soundData.html
- https://openkh.dev/khds/common/file/type/sdat.html
- https://mgba-emu.github.io/gbatek/#nds-sound-data-sdat
- https://github.com/Gota7/NitroStudio2/blob/master/docs/specs/sequence.md
- https://twlsdk.randommeaninglesscharacters.com/docs/twl/TwlSystem/snd/list_snd.html
- https://github.com/Project-Holon/eidos/blob/main/docs/audio.md


### 12.16 Interface Remaster, entrada e modo independente em 03/12/2026 — Eidos HEAD 1263a35

A consulta contínua verificou Project-Holon/eidos/main no HEAD `1263a35b4541e4342e60b5a81a1e67b05e07ec47` (03/12/2026 às 13:19:53 UTC). O histórico recente inclui a atualização da Pokédex para ler marcas e formatos a partir dos registros do jogo, manter listas completas e ajustar a página a janelas pequenas (`12cbd9f`), a apresentação da Dowsing Machine a partir dos dados do jogo (`a5ca8ba`) e a correção de texto de busca da Pokédex (`1263a35`). Foram consultadas apenas documentação pública e descrições de comportamento, incluindo `docs/unified-view.md`, `docs/one-screen-ui-inventory.md`, `docs/input.md`, `docs/mods.md` e `docs/launcher.md`. Nenhum código, asset, estrutura interna ou dado de Black/White foi copiado.

**Adaptação obrigatória para Platinum:**

- **Escala da interface redesenhada:** separar a escala dos painéis de interface desenhados pelo Arkeon da grade de pixels da arte original do DS. O canvas lógico de host definido nesta etapa é 640×360, resultando em 2× para 1280×720, 3× para 1920×1080 e 4× para 2560×1440. Aspect ratios diferentes mantêm a proporção com viewport centralizada; janelas menores podem reduzir proporcionalmente. Isso não substitui o canvas de gameplay de 256×192 nem redimensiona diretamente os sprites originais.
- **Teclado virtual:** a meta de entrada de até 64 caracteres, navegação/cursor, layouts QWERTY e símbolos, maiúsculas/minúsculas, confirmação/cancelamento e campos de senha mascarados com ação explícita SHOW deve servir a nomes, códigos, configurações e salas quando esses fluxos existirem. Deve aceitar teclado físico, controle e toque, aplicar a mesma transformação de ponteiro do canvas e preservar o cursor/seleção. Ainda não implementado.
- **Gerenciador de mods no jogo:** reproduzir o fluxo de listar, verificar compatibilidade, ativar/desativar, instalar, atualizar e remover com confirmação e recuperação de falha. O índice remoto deve ser opcional, cada pacote precisa de hash/verificação de integridade e a compatibilidade deve ser declarada contra Platinum, revisão do cartucho e versão da API. Não habilitar carregamento de código nativo arbitrário por padrão. Ainda não há UI ou índice instalado no Arkeon.
- **Seletor de perfil/cartucho no lugar de Black/White:** Platinum não tem duas versões equivalentes a Black e White para alternar. O menu deve selecionar entre perfis e imagens/revisões/regiões/idiomas de Platinum efetivamente reconhecidos; cada perfil mantém raiz de dados, slots de save e lista de mods separados. A configuração global pode ser compartilhada conforme o modelo de preferências. Uma nova imagem nunca pode sobrescrever a extração de outro perfil. Ainda não implementado.
- **Pokédex ao registrar espécie pela primeira vez:** observar o evento de registro real de Platinum; mostrar dados, tipo(s), categoria, altura, peso e descrição da própria Pokédex de Platinum, com animação sincronizada e contador OWN derivado do save/estado do jogo. Registros já existentes não devem repetir a revelação. A ordem real entre registro, confirmação de captura e apelido deve seguir o fluxo original de Platinum. Não usar dados de Unova nem manter um contador paralelo sem fonte no save. Ainda não implementado.
- **Pokémon Musical / preparação de palco:** Pokémon Musical é exclusivo de Black/White e não deve ser renomeado para parecer recurso de Platinum. Avaliar uma interface de preparação equivalente somente onde os callsites reais de Super Contest, acessórios e participação em Contests demonstrarem o mesmo propósito e os mesmos estados. Não adicionar uma tela de musical ao Arkeon.
- **Dowsing Machine:** a adaptação deve observar o aplicativo Dowsing Machine real do Pokétch de Platinum. Qualquer cartão/HUD de conveniência do Remaster deve recolher durante diálogos e cutscenes apenas se o overlay for do Arkeon, reaparecer sem cobrir controles e respeitar o estado da aplicação do Pokétch. Não importar o cartão nem os dados da Dowsing Machine de Unova.
- **Bordas laterais e transições:** áreas fora do viewport do jogo devem ser limpas com preto puro em cada apresentação, inclusive após soft reset e mudança de aspect ratio. Isso requer integração com o alvo de apresentação; a matemática de viewport, isoladamente, não confirma a cor final.
- **Fundo do título:** utilizar a composição e os recursos de título que pertencem a Platinum. Não introduzir a alternância Black/White; não substituir a tela original por um fundo genérico sem uma receita Remaster própria.
- **Standalone e launcher:** iniciar o executável diretamente deve disponibilizar os mesmos perfis, preferências, saves e mods que o launcher, sem exigir que ele permaneça aberto. Argumentos de perfil/cartucho, layout, janela/tela cheia e diagnóstico devem ser independentes entre si; argumentos de exibição não podem ser ignorados só porque o usuário omitiu uma opção redundante de janela. Ainda não implementado como fluxo completo no aplicativo.

**Incremento original concluído nesta revisão:** `crates/engine/src/display_layout.rs` agora declara uma grade lógica de UI Remaster 640×360 e `remaster_ui_viewport()`, que calcula o maior múltiplo inteiro que cabe, centraliza a viewport e permite converter coordenadas de janela para coordenadas lógicas com o mesmo transformador. Testes cobrem 1280×720, 1920×1080, 2560×1440, letterboxing em 1920×1200 e redução proporcional em 320×180. O helper ainda não está integrado ao compositor ou a uma tela de UI, portanto não representa teclado, gerenciador de mods ou overlay visual já disponíveis.

**Próximas dependências:** kit de UI e renderer com canvases independentes; camada de entrada centralizada; serviço de perfis/cartuchos com roots privadas e migração segura; carregamento de dados de Pokédex/Super Contest/Pokétch a partir do código e dados reais de Platinum; runtime de mods com manifesto/API e verificação de integridade; inicialização CLI compartilhada pelo launcher e standalone.


### 12.17 Modelo de entrada do teclado virtual em 03/12/2026

**Incremento original do Arkeon:** `arkeon_engine::virtual_keyboard::VirtualKeyboard` fornece um modelo de edição sem dependência de janela ou renderizador. Cada campo aceita um limite configurável de 1 a 64 caracteres Unicode; mantém cursor por posição de caractere; permite posicionar o cursor diretamente para eventos de ponteiro, mover por teclado/controle, inserir e remover texto; alterna QWERTY/símbolos e maiúsculas/minúsculas; e entrega um texto mascarado para campos Password com alternância explícita de visibilidade. Texto digitado fisicamente preserva a caixa recebida. Confirm e Cancel encerram a sessão e impedem novas alterações.

**Verificação sintética adicionada:** layouts QWERTY/símbolos, troca de caixa, inserção no cursor, Backspace/Delete, cursor posicionado por índice, senha mascarada/revelada, limite de 64 caracteres Unicode, entrada física, confirmação/cancelamento e rejeição de limites ou caracteres inválidos.

**Limites:** este commit implementa somente a máquina de estados. Ainda não existe janela visual do teclado, desenho temático, foco entre controles, mapeamento de eventos SDL/gamepad/toque, tratamento de teclas pressionadas/seguradas, nem associação do modelo aos campos de Configurações, nome do treinador, mods ou multiplayer. A UI deve encaminhar todas as origens de entrada ao mesmo modelo e usar a viewport do Remaster para mapear toque e cursor. Não apresentar o recurso como teclado visual concluído até a integração e os testes de interação nos três alvos.


### 12.18 Catálogo local de mods por perfil em 03/12/2026 — Eidos HEAD 1263a35

A consulta funcional contínua verificou Project-Holon/eidos/main no HEAD `1263a35b4541e4342e60b5a81a1e67b05e07ec47` (03/12/2026 às 13:19:53 UTC). Foram revisitados `docs/mods.md` (blob `aae24188e65ed982db555702996a9b1dc73f9a58`) e `docs/launcher.md` (blob `57471d7ae826d48d3631b34212d841a4af595fd0`). A referência documenta camadas de mods no VFS, alternância por perfil, importação a partir de pasta ou arquivo e índice remoto opcional. Nenhum código, asset, formato interno, ferramenta ou dado de jogo do Eidos foi copiado.

**Incremento original do Arkeon:** o novo módulo `arkeon_engine::mod_manager` introduz um armazenamento por perfil com diretórios `enabled`, `disabled` e `.staging`. `scan()` valida manifestos usando o parser existente do DataVfs; `install_from_folder()` copia uma pasta para staging, compara recursivamente nomes/tipos/bytes com a origem, valida o pacote e só então o move atomicamente para o estado disabled; `set_enabled()` alterna os diretórios e sincroniza a montagem/desmontagem do DataVfs, tentando rollback quando a operação falha. IDs são limitados a 64 caracteres portáveis. Links simbólicos e arquivos especiais são recusados, e nenhum código nativo é carregado.

**Verificação sintética adicionada:** importação local íntegra; leitura de nome e prioridade do manifesto; ativação com aplicação de override ao DataVfs; desativação com remoção do override; idempotência; duplicidade de IDs; manifesto inválido sem pacote parcial; IDs que tentam sair da pasta; origem sobreposta ao armazenamento; recusa de links simbólicos.

**Incremento complementar:** `mount_enabled()` reabre o catálogo de um perfil e remonta no DataVfs todas as pastas que permanecem em `enabled/`. O método valida o catálogo completo antes da primeira montagem e, se uma raiz falhar, remove apenas as raízes adicionadas pela chamada atual, em ordem inversa. Testes cobrem reabertura do perfil e rollback sem remover uma raiz que já estava presente no VFS.

**Limites:** ainda não existe interface in-game, desinstalação, atualização/substituição atômica, importação de pacote compactado, busca em índice remoto, download, autenticação SHA-256/assinatura, compatibilidade por revisão/API, permissões de mods ou ordenação manual persistida. A comparação de bytes valida a cópia de uma pasta local, mas não autentica sua procedência. Este incremento não habilita mods de código nem declara concluído o ecossistema de mods. Os recursos de Black/White que usam dados ou APIs de quinta geração continuam fora do escopo; a compatibilidade futura deve declarar Platinum, revisão/região/idioma e contratos Gen IV explicitamente.


### 12.19 Remoção segura de mods por perfil em 03/12/2026 — Eidos HEAD 1263a35

A consulta contínua verificou novamente Project-Holon/eidos/main no HEAD `1263a35b4541e4342e60b5a81a1e67b05e07ec47` (03/12/2026 às 13:19:53 UTC). Foram consultados os contratos públicos de `docs/mods.md`, `docs/launcher.md` e `docs/mod-state.md`. O launcher do Eidos lista mods por perfil e oferece remoção; a documentação de estado deixa os dados persistentes associados ao mod no disco após a remoção, em vez de apagá-los como efeito colateral. Nenhum código, asset, formato interno ou ferramenta foi copiado.

**Implementação original:** `arkeon_engine::mod_manager::uninstall(id, vfs)` localiza o pacote validado no catálogo. Se estiver habilitado, desmonta sua raiz do DataVfs; então move o diretório para uma quarentena `uninstall-*` em `.staging/` por renomeação no mesmo armazenamento e tenta apagar a quarentena. Se a renomeação falhar depois da desmontagem, tenta remontar a raiz original. Se a restauração também falhar, retorna `RollbackFailed` com as duas falhas.

Se o apagamento físico da quarentena falhar depois que o pacote foi isolado, o método retorna `ModRemovalResult::CleanupPending` com o caminho e a razão. O pacote já não pertence a `enabled/` ou `disabled/` e não aparece em `scan()`. `cleanup_pending_removals()` repete a limpeza somente para entradas de primeiro nível com o prefixo reservado `uninstall-`; não remove estágios `install-*` de importações interrompidas. A quarentena fica no mesmo armazenamento do perfil para evitar mover dados entre volumes.

**Adaptação Platinum:** a etapa gerencia somente pacotes de substituição de dados aceitos pelo manifesto `arkeon.mod` e pela camada DataVfs. Não carrega bibliotecas nem executa código arbitrário. O Arkeon ainda não possui namespace/armazenamento de estado por mod; portanto a operação remove a pasta do pacote e não apaga saves ou qualquer estado externo. Quando esse estado for implementado, a retenção após desinstalação deverá ser explícita e separada, seguindo o princípio documentado pelo Eidos sem importar seu formato.

**Testes sintéticos adicionados:** remoção de mod habilitado com desmontagem e desaparecimento do override do VFS; remoção de mod desabilitado sem alteração do VFS; limpeza de quarentena sintética sem tocar em uma pasta `install-*`. Não foi simulada uma falha real de permissão/disco durante `remove_dir_all`; o caminho de retorno `CleanupPending` permanece condicionado a esse erro de sistema de arquivos.

**Limites restantes:** ainda faltam interface de gerenciamento, atualização remota por índice, importação de arquivo compactado, download com hash/assinatura verificada, compatibilidade declarada com revisão/região/idioma de Platinum, ordenação manual persistida, permissões e logs por mod. A substituição local transacional é documentada na seção 12.20; o catálogo ainda não equivale ao gerenciador completo do Eidos.


### 12.20 Atualização local transacional de mods e recuperação em 03/12/2026 — Eidos HEAD 1263a35

A referência contínua verificou Project-Holon/eidos/main em `1263a35b4541e4342e60b5a81a1e67b05e07ec47` (03/12/2026 às 13:19:53 UTC). Foram consultados `docs/mods.md` (blob `aae24188e65ed982db555702996a9b1dc73f9a58`), `docs/launcher.md` (blob `57471d7ae826d48d3631b34212d841a4af595fd0`), `docs/mod-state.md` (blob `4e85470378ac37bc6621c7db99a6d8d969fcb1e2`) e `CHANGELOG.md` (blob `2d6afa739446aaacde480295e1179786f6c3651e`). O changelog registra Install/Update de mods do índice `katalogos` e a verificação dos downloads antes de descompactar. Nenhum código, asset, formato interno ou ferramenta foi copiado.

**Implementação original:** `update_from_folder(source, id, vfs)` atualiza uma instalação existente a partir de uma pasta local. A cópia nova é enviada a `.staging/update-stage-*`, comparada byte a byte à origem e validada pelo DataVfs antes de qualquer troca. A implementação conserva o bucket `enabled/disabled` e o estado real de montagem, renomeia a pasta antiga para `update-backup-*`, move a nova para o caminho canônico e, quando necessário, monta o novo root no VFS. Se a montagem nova falhar, tenta mover a pasta nova de volta para staging, restaurar o backup e remontar a versão anterior. Falhas duplas são relatadas com `RollbackFailed`.

**Recuperação:** o nome do backup registra ID, PID, sequência e estado enabled/disabled. Na abertura do perfil, se o destino está ausente, o Arkeon restaura o backup; se o destino existe e passa pela validação, considera a atualização concluída e mantém o backup isolado para limpeza; se o destino existe, mas é inválido, isola a versão inválida e tenta restaurar a anterior. `cleanup_pending_updates()` revalida o destino antes de apagar o backup e retorna `UpdateRecoveryRequired` se o destino estiver ausente, impedindo a exclusão da única versão recuperável.

**Adaptação Platinum:** esta etapa só troca conteúdo de dados no layout que o DataVfs aceita e no perfil atual. Não supõe sistema de versões Black/White; a futura compatibilidade do pacote deverá mencionar Pokémon Platinum, revisão/região/idioma reais e contratos de dados suportados. A operação local não faz download e não autentica a origem.

**Testes sintéticos:** troca de mod habilitado mantendo o novo override e prioridade no VFS; troca de mod desabilitado sem ativá-lo; manifesto inválido preservando bytes e montagem anteriores; restauração do backup após interrupção antes da colocação da nova pasta; preservação de versão nova após colocação concluída; limpeza do backup apenas com destino válido; retenção de backup sem destino até reabrir e recuperar o perfil.

**Limites restantes:** interface gráfica, índice remoto, download com verificação SHA-256/assinatura, extração de arquivo compactado, política de compatibilidade Platinum/revisão/API, ordenação manual persistida, permissões e logs por mod. A validação byte a byte protege a cópia local contra incompletude, mas não autentica a procedência. Mods de código continuam sem suporte.


### 12.21 Importação ZIP segura de mods em 03/12/2026 — Eidos HEAD 3ecaebb

A revisão atual de Project-Holon/eidos/main foi consultada em \`3ecaebbcffd05b0c4014fdaeb488019a2ed9d99a\` (03/12/2026). A documentação pública do launcher registra gerenciamento por perfil, importação local de pasta ou pacote \`.bw\` e índice remoto configurável; a documentação de regras define \`.bw\` como contêiner próprio do Eidos, descompactado para cache. O Arkeon não implementa nem reutiliza o formato \`.bw\`, seu código ou suas ferramentas. A referência de comportamento foi adaptada ao catálogo Rust já existente e aos mods de dados aceitos por Pokémon Platinum.

**Implementação própria:** \`ModManager::install_from_archive(source, id)\` importa um ZIP padrão para uma área \`.staging/install-*\`, valida a árvore pelo DataVfs e só então move o pacote para \`disabled/<id>\`. O pacote precisa guardar a raiz do mod diretamente no nível superior. O importador em \`mod_archive.rs\` faz leitura manual por entrada; aceita Stored e Deflate e recusa criptografia, links simbólicos, tipos POSIX especiais, caminhos absolutos/relativos, caminhos Windows perigosos, duplicatas e colisões portáveis. Limites: 128 MiB para o ZIP, 8192 entradas, 64 MiB por arquivo, 256 MiB descompactados no total, 1000:1 de razão, 1024 bytes/32 níveis por caminho e 255 bytes por componente. A leitura até EOF permite ao leitor validar CRC-32.

**Dependência genérica registrada:** \`zip\` 9.9.0, licença MIT, com \`default-features = false\` e somente a feature \`deflate\`. Ela fornece leitura de contêiner ZIP; a política de caminhos, limites, extração manual, staging e validação são implementação original do Arkeon. A referência de API e licença está em docs.rs.

**Testes sintéticos:** extração Deflate em subdiretório; recusa de traversal \`../\`, caminho de unidade Windows, barra invertida, dispositivo reservado e colisão sem distinção de caixa; recusa de link simbólico em Unix; falha ao alterar bytes protegidos pelo CRC; instalação desativada via ZIP e ativação posterior no DataVfs; manifesto inválido sem entrada parcial no catálogo.

**Limites:** CRC-32 não autentica a procedência e não é assinatura criptográfica. Ainda faltam índice remoto, download com hash obtido de canal confiável e assinatura validada por chave pública, atualização transacional a partir de ZIP, compatibilidade explícita com revisões/regiões/idiomas Platinum, prioridade manual persistida, estado por mod, permissões, logs e UI. O importador suporta apenas substituições de dados: não carrega biblioteca ou código nativo.


### 12.22 Atualização transacional por ZIP em 03/12/2026 — Eidos HEAD 3ecaebb

A revisão atual de Project-Holon/eidos/main foi conferida em `3ecaebbcffd05b0c4014fdaeb488019a2ed9d99a` (03/12/2026). Foram revisitados `docs/mods.md` (blob `aae24188e65ed982db555702996a9b1dc73f9a58`), `docs/launcher.md` (blob `57471d7ae826d48d3631b34212d841a4af595fd0`) e `docs/mod-state.md` (blob `4e85470378ac37bc6621c7db99a6d8d969fcb1e2`), além do changelog `0.2.8` (blob `2d6afa739446aaacde480295e1179786f6c3651e`). O Eidos documenta mods por perfil, importação de pacote/pasta, índice opcional e fluxo de instalação/atualização pelo catálogo. O formato `.bw` e a implementação do Eidos permanecem fora do Arkeon.

**Implementação original do Arkeon:** `ModManager::update_from_archive(source, id, vfs)` aceita ZIP padrão local. O arquivo é validado e extraído manualmente para um diretório temporário exclusivo do sistema, usando os mesmos limites e recusas de `mod_archive`. A árvore resultante é encaminhada à atualização local por pasta, que compara bytes e estrutura no staging do perfil, valida o manifesto, isola a versão anterior, coloca a nova no bucket original e atualiza o DataVfs quando ela estava montada. O diretório temporário de entrada é removido no fim da operação. O processo não abre uma conexão remota nem autentica a procedência do pacote.

**Adaptação Platinum:** a operação somente troca conteúdo de dados aceito pelo DataVfs/manifesto `arkeon.mod`. Mantém o estado habilitado/desabilitado do perfil, sem inventar variantes de Black/White, sem afetar save e sem carregar código nativo.

**Verificação sintética:** atualização ZIP de mod habilitado mantendo o novo override e a prioridade; atualização ZIP de mod desabilitado sem ativar a raiz; ZIP válido estruturalmente com manifesto inválido preservando o pacote e a montagem anteriores. Os testes usam arquivos inventados e não incorporam ROM, NARC ou recursos de Platinum.

**Limites restantes:** índice remoto e interface de catálogo, downloads com verificação de hash por canal confiável e assinatura autenticada por chave pública, declaração de compatibilidade com revisões/regiões/idiomas Platinum, ordenação manual, permissões, logs e estado persistente isolado por mod. O CRC do ZIP detecta corrupção, mas não autentica editor ou origem; a nova API não carrega bibliotecas nem executa regras/código de mods.


### 12.23 Modelo de catálogo remoto de mods e filtro por build Platinum — 03/12/2026

A consulta funcional contínua verificou Project-Holon/eidos/main no HEAD 3cb8b4339161581fd9a77020f46323e7b6f904ec (03/12/2026 às 15:18:39 UTC). Foram revisitados docs/launcher.md (blob 57471d7ae826d48d3631b34212d841a4af595fd0), docs/mods.md (blob aae24188e65ed982db555702996a9b1dc73f9a58) e docs/mod-state.md (blob 4e85470378ac37bc6621c7db99a6d8d969fcb1e2). A referência atual documenta gerenciamento por perfil e índice opcional configurado no launcher, sem exigir um índice para consultar os mods já instalados. A arquitetura e o formato do Eidos não foram reutilizados.

**Implementação original do Arkeon:** o módulo arkeon_engine::mod_catalog define um contrato de domínio em memória, com versão explícita, ID de catálogo, entradas com IDs estáveis, nome, SemVer, descrição, referência ZIP (URL HTTPS, tamanho e SHA-256) e compatibilidade explícita com pares de região/revisão Platinum. A API valida o catálogo inteiro e devolve uma visão somente leitura; a consulta de compatibilidade só retorna entradas que correspondam ao par exato da identidade do cartucho. O limite de 128 MiB vem do mesmo valor usado pelo importador ZIP local. A regra de ID agora é compartilhada com mod_manager, evitando que um identificador aceito pelo catálogo seja recusado pelo armazenamento do perfil.

**Adaptação Platinum:** a compatibilidade usa PlatinumIdentity/PlatinumRegion do identificador real já existente, sem aceitar marcadores de Black/White ou combinações inventadas. Neste momento o detector implementado reconhece somente CPUE (Estados Unidos) e CPUF (França); regiões adicionais não podem ser anunciadas como suportadas antes de serem implementadas e testadas. Os pares de revisão são exatos e independentes, sem pressupor que a revisão 0/1 ou outra região funcione por extensão.

**Testes sintéticos:** catálogo válido com filtro por build; pares região/revisão sem produto cartesiano; versão de contrato desconhecida; IDs inválidos e duplicados; pares duplicados e compatibilidade vazia; SemVer malformado e texto com caracteres de controle; URLs HTTP, host local, credenciais, caminho vazio, porta inválida, fragmento e espaços; tamanho ZIP zero/acima do limite; SHA-256 não canônico; e limite de 2.048 entradas. Somente estruturas e metadados inventados são usados.

**Limites:** este é um modelo em memória, não um formato serializado nem um catálogo remoto funcional. Ainda não há parser JSON/TOML, HTTP, download, cálculo/verificação SHA-256 dos bytes, assinatura, chave pública confiável, cache ETag, UI ou instalação/atualização integrada. A validação estrutural não autentica o editor nem transforma um URL ou hash fornecido por um catálogo não assinado em conteúdo confiável. Não há execução de código nativo de mod.


### 12.24 Leitor JSON estrito para catálogo de mods — 03/12/2026

A revisão contínua do Eidos foi conferida em HEAD `6221f66a49f0d913c3367f2fb8fb079c5deea1c2` (03/12/2026). Foram revisitados `docs/launcher.md` (blob `57471d7ae826d48d3631b34212d841a4af595fd0`), `docs/mods.md` (blob `aae24188e65ed982db555702996a9b1dc73f9a58`) e `docs/modding.md` (blob `12956850f16636648ba3c51089a6bba0584326f9`). O fluxo documentado mantém o índice opcional configurado nas preferências do launcher e separa a gestão de mods de cada perfil. O Eidos também documenta superfícies de mods de código; isso não é transportado para o Arkeon, cujo suporte continua somente em substituições de dados. Nenhum código, contêiner `.bw`, formato interno ou asset foi reutilizado.

**Implementação original:** `ModCatalog::from_json(&[u8])` faz parsing do contrato canônico v1 com parser Rust próprio, sem nova dependência. A leitura aceita somente as chaves definidas, verifica duplicatas, exige tipos e campos obrigatórios, decodifica escapes Unicode e pares surrogate, recusa UTF-8 e JSON malformados e limita bytes, profundidade e quantidade de nós. Após o parsing, a validação de domínio verifica IDs, versão, HTTPS, tamanho, SHA-256 e combinações reais de região/revisão Platinum. O formato e um documento sintético estão em `docs/MOD_RUNTIME.md`.

**Adaptação Platinum:** as regiões reconhecidas continuam estritamente limitadas ao que o detector atual implementa: Estados Unidos e França. A lista de builds enumera pares concretos; não há inferência de compatibilidade para revisões vizinhas nem campos de Black/White. O pacote continua sendo apenas árvore de dados montada no DataVfs, nunca uma biblioteca ou regra nativa.

**Testes sintéticos:** leitura de catálogo e filtro Platinum; escapes Unicode BMP/surrogate e descrição nullable; chave duplicada/desconhecida; campo ausente e tipos incorretos; região não reconhecida; fração em campo inteiro; JSON malformado, UTF-8 inválido, surrogate isolado e conteúdo posterior à raiz; limite de 1 MiB e profundidade de 32.

**Limites:** não há cliente HTTP, download, ETag, parser de assinatura, chave pública, verificação de digest dos bytes, instalação/atualização remota ou UI. A forma e o comprimento do SHA-256 declarados são validados, mas a integridade não é calculada e um catálogo não assinado pode mentir sobre todos os campos. O próximo estágio de confiança deverá estabelecer assinatura e trust root antes de qualquer download instalável.


### 12.25 Verificação Ed25519 de catálogo com conjunto confiável — 03/12/2026

A revisão atual do Eidos foi consultada em HEAD 6221f66a49f0d913c3367f2fb8fb079c5deea1c2. Foram conferidos docs/launcher.md (blob 57471d7ae826d48d3631b34212d841a4af595fd0) e docs/distribution.md (blob 4aa109a2d3635b59b24c2047f34436bd3c32c9f1). A documentação do launcher registra a verificação de atualizações assinadas com uma chave pública publicada na configuração do aplicativo. O plano de distribuição descreve índice público de mods com validação de JSON, tamanho e SHA-256 e transporte HTTPS. O Arkeon adapta a separação entre material confiável do aplicativo e conteúdo remoto, mantendo um protocolo original; não reutiliza código, formatos, chaves, ferramentas, .bw ou assets do Eidos.

**Implementação original:** arkeon_engine::mod_catalog_trust adiciona TrustedCatalogKey, CatalogTrustStore, CatalogSignature, VerifiedModCatalog e verify_catalog_json. A função verifica uma assinatura Ed25519 destacada sobre bytes JSON exatos precedidos pelo contexto de domínio ARKEON\0MOD-CATALOG\0V1\0. O signatário precisa existir no conjunto imutável de chaves confiáveis fornecido pelo aplicativo. Chaves públicas são validadas quanto à codificação canônica e a pontos de ordem fraca antes do armazenamento. O parser JSON estrito e a validação Platinum só são executados depois da assinatura correta.

**Dependência genérica aprovada e registrada:** ed25519-compact 2.6.1, MIT, default-features = false. O uso é somente verificação de assinatura. Não ativar RNG, X25519, PEM, std, traits ou blind-keys; não há geração de chaves ou assinatura no caminho de produção. A fixture de teste cria uma chave determinística efêmera e sintética.

**Testes sintéticos:** documento válido assinado; alteração de um byte e de whitespace; assinatura com contexto incorreto; signatário desconhecido; assinatura truncada; conjunto vazio e IDs duplicados; chave pública inválida/fraca; documento JSON malformado mas corretamente assinado; chave pública errada. Nenhuma chave privada real, ROM, save ou recurso de jogo foi incluído.

**Limites:** nenhuma chave pública de produção está provisionada neste repositório; não há configuração oficial do catálogo, rotação/revogação, HTTP, download, cálculo SHA-256 do ZIP ou instalação remota. A assinatura prova a origem dos bytes JSON somente em relação a uma chave pública já confiável; não prova que o ZIP corresponde ao digest. Antes da instalação remota, o Arkeon deve receber o pacote com tamanho limitado, calcular o digest dos bytes baixados, comparar com o valor assinado e somente então encaminhar o ZIP à instalação/atualização transacional local. Modificações continuam restritas à camada de dados, sem executar código nativo.

### 12.26 Persistência de saves e integridade de arquivo — 04/12/2026

A referência contínua foi conferida no HEAD atual do Eidos `0f99c7bb08a60269dc50f7076207021c08abaa59` (04/12/2026). Foram revisitados `docs/status.md`, `sdk/save.h`, `sdk/save.c`, `sdk/plat_save.c`, `launcher/src-tauri/src/saves.rs` e `launcher/src-tauri/src/oldsaves.rs`.

**Comportamento observado no Eidos:** o caminho de persistência separa a escolha do diretório (configuração explícita, variável de ambiente e fallback da plataforma), leitura de arquivos e gravação transacional de arquivo inteiro. A escrita usa um arquivo temporário irmão, sincroniza os dados (`fsync` em POSIX ou `_commit` no Windows) e substitui o destino por uma operação da plataforma. O launcher lê os slots que contêm saves válidos, distingue arquivos de jogo/multiplayer dos saves pessoais e mantém a escolha do slot atual em `slot.txt`. A documentação de status não trata esse módulo de arquivos como substituto da lógica de save do jogo: a estrutura do cartucho continua pertencendo à geração correspondente.

**Adaptação Platinum:** Arkeon deve preservar a robustez de diretório, fallback e escrita atômica, mas não deve importar nomes de arquivo, convenções de slot, parser de Save Black/White ou `nds::save` do Eidos. O formato alvo é o `SaveData` da revisão fixada de `pret/pokeplatinum`: `gSaveTable`, páginas, blocos Normal/Boxes, footers, setores de 0x1000 bytes e cópias primária/backup. Primeiro é obrigatório reconstruir e validar exatamente esse layout. Depois, a camada de arquivo do Arkeon deverá persistir o corpo já serializado de Platinum com temporário, flush/sync, substituição atômica e recuperação verificável.

**Incremento Arkeon concluído nesta etapa:** o gerador de build lê a tabela e seus enums da revisão `79f40c44924565dc1e88a498db9728f633dabe01`, valida a ordem das 38 entradas e compila cada `sizeFunc` original em uma unidade C isolada. O relatório dedicado executa as funções e imprime tamanhos brutos, páginas alinhadas, offsets e subtotais por bloco. Linux x64 e Windows x64 produziram os mesmos 38 valores e o mesmo mapa; a CI #1548 passou em formatação, testes, relatório SaveTable, fronteira C/Rust, Clippy e geração do ícone nas duas plataformas.

**Resultado medido:** corpo lógico de 127.472 bytes dentro da capacidade de 131.072 bytes. O bloco Normal mede 53.252 bytes e o Boxes mede 74.220 bytes. O arredondamento por bloco calcula 14 + 19 = 33 setores, mas `SaveData_SaveOffset` endereça as cópias primária/backup por `blockInfo.offset` em bytes lógicos; `sectorStartPos` e `sectorsInUse` são apenas preenchidos/validados na inicialização. A condição `GF_ASSERT(totalSectors <= SAVE_PAGE_MAX)` só executa quando `PM_KEEP_ASSERTS` está definido; o Arkeon expõe esse caso em `debug_sector_assertion_exceeded` sem rejeitar o corpo que cabe no buffer. A configuração debug upstream continua sendo uma inconsistência a investigar.

**Verificação ainda exigida:** comparar diretamente os arrays de `SavePageInfo_Init` e `SaveBlockInfo_Init` executados num harness C com o mapa Rust, validar layouts sob ABI ARM32 compatível com o Nintendo DS e concluir a cross-compilação Android arm64 (que não executa o teste em dispositivo). Depois disso, implementar parser de setores/cópias primária e backup, validação de contadores/checksums, leitura/escrita transacional e recuperação. Nenhum save real, ROM ou dado extraído deve entrar no repositório ou CI.

**Limites:** o Arkeon ainda não abre um arquivo `.sav` real, não escolhe entre os setores primário/backup, não reconstrói páginas de partida, não cria sessão jogável e não grava progresso. O código de mapa existente e o probe de tamanhos, mesmo depois de aprovados, não autorizam afirmar que o save completo está integrado.

### 12.27 Atualização da referência em 04/12/2026 — Eidos HEAD 44ce859d

A referência foi reconferida no HEAD `44ce859d5039dd8f17afd01de1aa5b829b4a0331`, commit de 04/12/2026 às 13:43:37 UTC. O incremento publicado é descrito como **VERSION em telefones e consoles**, com perfis separados para Black e White e migração única do antigo perfil único.

**Comportamento observado:** no Android, iOS, Nintendo Switch e PS Vita, a tela de título passa a oferecer a troca de versão quando a outra versão do jogo está disponível. O diretório que antes continha um único perfil é tratado como origem de uma migração: saves, mods e configurações são copiados para o perfil correspondente ao jogo; o diretório antigo permanece no lugar. A mudança está documentada em `CHANGELOG.md` e `docs/distribution.md`, e implementada no caminho de inicialização de `host/main.c`. A documentação do launcher continua descrevendo perfis com versão, diretório de dados, idioma e jogo, além das operações criar, renomear, duplicar e excluir.

**Adaptação para o Arkeon:** Pokémon Platinum não possui a seleção Black/White; portanto, não se deve criar um seletor fictício ou importar a estrutura de perfis do Eidos. O princípio aplicável é separar estado de aplicativo e saves do jogo, identificar explicitamente região/revisão quando elas forem suportadas, manter saves independentes por perfil e migrar dados antigos de forma idempotente, verificável e sem apagar a origem. Uma migração incompleta não pode substituir o único save recuperável.

**Limite:** esta atualização do Eidos é uma referência de comportamento de inicialização, perfis e migração. Não altera o contrato de SaveData do Platinum e não substitui a leitura dos setores, cópias, footers e entradas extras que o Arkeon está implementando com base em `pret/pokeplatinum`. Nenhum código, asset, estrutura interna ou formato do Eidos foi copiado.



### 12.28 Player host SSEQ e arbitragem de canais — 04/12/2026

A referência foi reconferida em Project-Holon/eidos/main no HEAD `44ce859d5039dd8f17afd01de1aa5b829b4a0331`. Foram revistos os contratos públicos em `docs/audio.md`, `engine/audio/player.c`, `engine/audio/mixer.c` e `engine/audio/audio.h`. A documentação e o código público descrevem a separação entre vozes do mixer host e os 16 slots físicos do driver, primeiro canal livre, descarte por falta de canal, gate mínimo PSG e sustentação da amostra one-shot durante gate/release. Essas observações foram usadas apenas como requisitos funcionais, sem copiar implementação ou assets.

**Incremento original Arkeon:** `SdatSequencePlayer` liga `SseqTimeline`, `SseqFrameTimeline`, resolver SDAT, `SdatAudioVoice` e `SdatStereoMixer`. O player prepara fontes e envelopes antes do render; note-on e key-off dividem os blocos por frame. O ganho usa sequência × volume da trilha × expression × velocity, com pan próprio. PSG recebe gate mínimo de 50 ms. PCM one-shot estende o gate até o final natural do sample e mantém o último valor até terminar release; loops continuam sendo encerrados pelo envelope. O alocador mantém 16 slots físicos separados do mixer, escolhe o primeiro livre, retém o slot durante release, conta notes descartadas quando todos estão ocupados e libera/reutiliza o menor índice após o fim da voz.

**Verificação:** CI 1741 passou integralmente em Linux e Windows (formatação, testes, relatório SaveTable, ABI C/Rust, Clippy e SVG) e no alvo Android arm64 por cross-compilação/link das crates Runtime/C-Rust. Os novos testes são sintéticos: cobrem note-on/key-off, 50 ms PSG, tail PCM one-shot, 17 notas simultâneas com overflow e reuso do canal 0. Isso não é execução em aparelho, não usa SDAT real de Platinum e não comprova áudio durante uma partida.

**Limites e próximas etapas:** ainda faltam variáveis/loops/condicionais SSEQ, mapeamento MIDI de bancos não zero, controle completo de sequência/trilha/player e algoritmo de prioridade/roubo do driver, SSAR/STRM, callback e dispositivo host, além da integração com chamadas ARM9/SND/ARM7. A conversão ADSR é um perfil empírico do host, não a implementação literal do temporizador do driver. Nenhum código, asset ou estrutura interna do Eidos foi copiado.



### 12.29 BG affine tiled e bitmap — 04/12/2026

A referência foi revisada em Eidos HEAD `44ce859d5039dd8f17afd01de1aa5b829b4a0331`, especialmente `docs/engine-2d.md`, `engine/g2d/bg_affine.c`, `engine/g2d/hwcompose.c` e `tests/test_bg_affine.c`. O contrato de comportamento para BG affine regular é uma entrada de mapa de um byte, tiles de 8bpp, mapa linear row-major, quatro tamanhos quadrados (128, 256, 512 e 1024), PA/PB/PC/PD 8.8, BGxX/BGxY assinados 20.8 guardados em 28 bits, floor em coordenadas negativas e wrap de potência de dois. Nenhum código/asset do Eidos foi reutilizado.

**Implementação original Arkeon:** `arkeon-renderer::affine_bg` fornece `AffineBg`, `AffineBgSize` e `AffineBgTransform`. Valida o tamanho do mapa, lê tiles 8bpp, calcula a amostra por pixel, faz wrap ou transparência fora da área, expõe saída indexada compatível com o caminho de camadas e oferece conversão RGBA8. Referências 28-bit são sign-extended mesmo quando o chamador preenche os campos públicos diretamente.

`arkeon-renderer::bitmap_bg` fornece `AffineBitmapBg` para bitmap affine indexado 8bpp e direct-color 16bpp. Os tamanhos padrão são 128x128, 256x256, 512x256 e 512x512; 8bpp usa índice zero transparente e paleta de 256 cores, enquanto direct-color usa BGR555 e bit 15 como alpha. Também foram adicionados os modos large bitmap 512x1024 e 1024x512 apenas para engine A e 8bpp. Essa última capacidade é uma extensão de hardware deliberada: Eidos HEAD consultado identifica o modo 6 large como não implementado em seu compositor, portanto não deve ser descrita como paridade já existente no Eidos. O escopo das dimensões, motor e formato está baseado em GBATEK e nos contratos públicos de `libnds`.

**Verificação sintética:** testes cobrem identidade, escala/rotação pela matriz, referência negativa e sign-extension, wrap/recorte, mapa/tile fora do limite, paleta 8bpp, direct-color com bit 15, dimensões dos bitmaps e recusa dos large bitmap para engine B ou 16bpp. Nenhum teste usa ROM, NARC, NCGR/NCLR ou dado de jogo real.

**Limites:** estas APIs são leitores/rasterizadores host headless sobre buffers lineares fornecidos. Ainda não leem BGxCNT/DISPCNT, não constroem views das janelas VRAM nem consultam o mapeamento de bancos VRAM; a camada bitmap RGBA ainda não está integrada ao compositor de prioridades/efeitos como raster genérico. Permanecem pendentes: extended affine com mapa de 16 bits e paletas estendidas, janelas WIN0/WIN1/OBJ, mosaico, integração de layers RGBA ao compositor, estado de hardware/VRAM, sprites afins e backend de apresentação. O incremento não declara renderer 2D completo nem primeiro boot visual.


### 12.30 OBJ affine por OAM — 04/12/2026

A referência contínua foi revisada em Eidos HEAD `44ce859d5039dd8f17afd01de1aa5b829b4a0331`, principalmente `engine/g2d/affine.c`, `engine/g2d/g2d.h` e `tests/test_affine.c`. A documentação pública GBATEK sobre OAM/OBJ foi usada para conferir o bloco de parâmetros compartilhados: attr0 bit 8 ativa affine, bit 9 vira double-size nesse caso; attr1[13:9] seleciona um dos 32 índices; cada matriz utiliza attr3 das quatro entradas do grupo OAM como PA/PB/PC/PD. Nenhum código ou asset do Eidos foi copiado.

**Implementação original Arkeon:** `ObjAttributes` agora preserva `affine`, `double_size` e `affine_index`. `ObjLayer::affine_matrix` lê os quatro signed 8.8 dos campos attr3 do grupo `4*index .. 4*index+3`. `ObjLayer::render` faz inverse-map em torno do centro do sprite, descarta a fração por floor para valores negativos e mantém o tamanho original da fonte. Quando double-size está ativo, dobra a caixa de destino e expande sua posição superior/esquerda pela metade da imagem original, mantendo o centro. O caminho OBJ normal continua usando H/V flip e a mesma seleção de tiles/prioridade; os bits H/V são ignorados em modo affine porque passam a selecionar a matriz.

**Verificação sintética:** teste decodifica o índice e double-size, lê PA/PB/PC/PD em quatro slots OAM, verifica a amostra central e os dois eixos numa rotação de quarto de volta e testa o canvas double-size. Os testes anteriores de sprites normais permanecem no mesmo módulo.

**CI:** run 1763 passou integralmente em Linux e Windows (formatação, workspace tests, relatório SaveTable, ABI C/Rust, Clippy e SVG) e em Android arm64 (cross-compilação/link do runtime e crates ABI). Android arm64 não foi executado em dispositivo. Nenhum teste usa ROM, NCGR/NCLR, NARC ou dados extraídos de Pokémon Platinum.

**Limites:** OBJ semitransparente, OBJ window, bitmap OBJ e mosaic continuam rejeitados; os BG windows, extended affine, composição integrada de todas as camadas e leitura de OAM/param buffers diretamente da VRAM/registradores também pendem. Esta etapa não representa o renderer 2D completo.


### 12.31 Janelas e mosaico 2D — 04/12/2026

A referência foi conferida no Eidos HEAD `44ce859d5039dd8f17afd01de1aa5b829b4a0331`, especialmente `engine/g2d/window.c`, `engine/g2d/hwcompose.c`, `docs/engine-2d.md` e `tests/test_hwcompose.c`. Nenhum código foi copiado.

**Janelas:** Arkeon implementa `WindowSystem` com retângulos semiabertos, tratamento de borda X2/Y2, prioridade WIN0 → WIN1 → OBJ mask → outside, bits BG0..3/OBJ/EFFECT e máscara OBJ fornecida por buffer. O compositor `compose_rgba_with_windows` filtra candidatos antes de selecionar o pixel superior; `compose_rgba_with_windows_and_effects` só executa BLDCNT se o bit EFFECT da região estiver ativo. Alpha blend usa a camada diretamente abaixo após a filtragem de janela. Testes cobrem regiões, bordas, prioridade, BG oculto e gate de efeito.

**Mosaico:** Arkeon decodifica MOSAIC em tamanhos H/V BG e OBJ de 1..16. `MosaicSize` oferece o pós-processamento screen-grid para BG indexado e RGBA. `ObjAttributes` guarda attr0 bit 12 e `render_with_mosaic` amostra a grade global dentro do canvas de cada OBJ; a amostra é limitada à origem do sprite quando o primeiro pixel da célula está fora da caixa. O inverse-map affine usa o ponto de canvas mosaificado, sem mudar a matriz/double-size. Os casos foram inspirados no comportamento observado em Eidos `apply_mosaic` e `paint_obj`, mas a implementação é original.

**CI:** CI 1785 validou as janelas completas em Linux/Windows (fmt, workspace tests, SaveTable, ABI, Clippy e SVG) e cross-compile/link Android arm64. O mosaico foi adicionado em commits posteriores e está sendo validado pela CI 1794; não declarar ainda toda a etapa verde. As APIs seguem host-side: registradores e VRAM ainda não são conectados ao compositor de frame. OBJ mode 2 não gera automaticamente a máscara OBJ window; o chamador ainda a fornece.


**Atualização OBJ mode 2 — 04/12/2026:** `ObjMode` agora distingue Normal, SemiTransparent, Window e Bitmap. `decode` aceita Window e continua rejeitando modo semitransparente/bitmap ativo; `ObjRenderResult` traz `pixels` e `obj_window_mask` em buffers separados. `render_frame_with_mosaic` une os pixels não transparentes de todos os OBJ Window, com affine/double-size/mosaic pelo mesmo caminho de amostragem. O consumidor conecta esse buffer ao `ObjWindowMask` do `WindowSystem`. Teste sintético verifica pixel transparente versus opaco e confirma que o OBJ window não pinta a imagem de cor. CI 1800 está executando após esse incremento; não registrar como verde antes do término.


### 12.32 Extended affine e BG extended palettes — 04/12/2026

Referência revista em Eidos HEAD `44ce859d5039dd8f17afd01de1aa5b829b4a0331`, particularmente `engine/g2d/hwcompose.c`, `engine/g2d/g2d.h`, `engine/g2d/bg.c` e `tests/test_hwcompose.c`. Nenhum código ou asset foi copiado.

**Extended affine:** Arkeon adiciona `ExtendedAffineBg` em Rust. O mapa é de entradas 16-bit row-major; tile bits 0..9, Hflip bit10, Vflip bit11, palette row bits12..15. Tiles são 8bpp, 8x8, 64 bytes. Tamanhos 128/256/512/1024, matriz 8.8, referência 20.8 sign-extended de 28 bits, wrap e transparência de índice zero. A paleta estendida opcional tem 16 linhas x 256 cores BGR555; sem ela, usa-se a paleta base de 256 entradas e o campo row é ignorado.

**BG texto 8bpp estendido:** `TextBg::render_rgba_with_extended_palette` usa a linha 0..15 da entrada de mapa e indexa 256 cores por linha. O helper `text_extended_palette_slot` reproduz a seleção de slot: BG0/1 ficam nos slots 0/1 por padrão e mudam para 2/3 com o seletor alternativo; BG2/3 permanecem em 2/3. DISPCNT bit30 e o mapeamento físico dos bancos extended palette ainda são responsabilidade do chamador, não lidos pelo módulo host.

**CI:** run 1814 passou integralmente em Linux/Windows e Android arm64 cross-compile/link para os módulos extended affine/text ext palette. O helper de seleção de slot entrou depois; CI 1816 está validando esse commit. A etapa permanece parcial até a integração com registradores, VRAM e o compositor de hardware.

## Incremento de áudio: variáveis e prefixos SSEQ (04/12/2026, noite)

**Referência Eidos:** `main` em `31a542acc007757dd01994fec61a02289ed066fe`, consultado em 04/12/2026 por volta das 21:30 (Belém): `docs/audio.md`, `sdk/arm7/snd_seq.c` e a descrição dos testes. O driver do Eidos executa variáveis, comparações e prefixos em tempo real.

**Adaptação e implementação Arkeon:** o formato SSEQ é o do SDK do DS, também usado por Platinum. `SseqVariables`, a decodificação dos prefixos e a execução na linha do tempo são código próprio em Rust. O opcode de sweep foi corrigido para `0xE3`.

**Verificação:** somente fixtures sintéticas. Falta conferir com sequências reais de Platinum. Tie, portamento, modulação, execução em tempo real ligada às chamadas de som do jogo e saída de áudio continuam pendentes.


## Incremento de persistência concorrente — 07/12/2026

**Referência Eidos:** branch `main`, HEAD `0c81629e7cc720aa484e047ae3275cbe0351fdd0`, consultado em 07/12/2026. Foram lidos `sdk/plat_save.h` e `sdk/plat_save.c`: o Eidos sincroniza um arquivo temporário irmão antes da troca atômica, e expõe um bloqueio de pasta liberado pelo sistema quando o processo termina para operações de organização dos saves.

**Adaptação Arkeon:** o formato de Platinum exige que uma sessão não sobrescreva uma imagem atualizada por outra sessão. O Arkeon agora mantém um lock de sistema operacional por caminho de save durante a comparação do snapshot e a troca atômica. A operação `write_atomic_if_unchanged` recusa a segunda gravação quando duas sessões partem do mesmo snapshot. O arquivo lateral de lock permanece no diretório para que processos concorrentes continuem bloqueando o mesmo objeto; não deve ser removido enquanto a aplicação estiver ativa.

**Verificação adicionada:** testes sintéticos cobrem snapshot obsoleto e dois escritores concorrentes; exatamente um pode confirmar a imagem. A integração da sessão `SaveDataFileSession` usa essa operação no commit final da imagem validada. A CI desta alteração ainda precisa confirmar Linux, Windows e cross-compile Android arm64.

**Limite:** outros programas que alterem o save sem adquirir o lock do Arkeon não participam da coordenação; a pasta privada da aplicação continua sendo a fronteira esperada.

## Inventário das funções de inicialização de save — 07/12/2026

**Referências:** Eidos `main` HEAD `0c81629e7cc720aa484e047ae3275cbe0351fdd0`, especialmente `docs/boot.md` (execução do código de inicialização original no host) e `sdk/plat_save.h`/`sdk/plat_save.c` (disciplina do arquivo de save); Platinum `pret/pokeplatinum` revisão fixada `79f40c44924565dc1e88a498db9728f633dabe01`, `src/savedata.c` e `src/savedata/save_table.c`.

**Comportamento original de Platinum:** `SaveData_Clear` chama `SaveTable_Clear`, que limpa o corpo e chama as 38 `initFunc` de `gSaveTable` na ordem da tabela. `SaveDataExtra_Init` é separado, respeita o flag de `MiscSaveBlock`, ignora a entrada Hall of Fame e inicializa as outras cinco entradas extras.

**Implementação Arkeon:** o build agora extrai a quarta coluna (ponteiro `initFunc`) de cada entrada de `gSaveTable` e `gExtraSaveTable`, confere ordem e nomes contra manifestos esperados e inclui esses nomes em `UpstreamSaveTableEntry`/`UpstreamExtraSaveTableEntry`. O código de inicialização continua pertencendo ao upstream autorizado; nenhuma lógica ou default foi reescrito em Rust.

**Verificação:** testes exigem que as 38 entradas tenham função de inicialização, conferem as entradas iniciais, intermediária de Journal e final de PCBoxes, e validam as seis associações extras. A CI deve validar o parser/build em Linux e Windows e a compilação cruzada Android arm64.

**Limite:** nenhum `initFunc` é executado por esta etapa. O próximo passo é auditar e compilar a cadeia de dependências real dos inicializadores, incluindo OS/RTC/estado global e chamadas de outros sistemas, antes de usar esse caminho para criar um save novo.

## Execução inicial parcial de SaveTable — 07/12/2026

**Referência Eidos:** `main` HEAD `0c81629e7cc720aa484e047ae3275cbe0351fdd0`, consultado em 07/12/2026. `docs/boot.md` descreve a execução do código original no host; nenhum código ou estrutura interna do Eidos foi reutilizado.

**Contrato Platinum:** revisão `79f40c44924565dc1e88a498db9728f633dabe01`. O `SaveTable_Clear` executa cada `initFunc` da tabela. A auditoria da cadeia direta identificou sete inicializadores com dependências já satisfeitas: `VarsFlags_Init`, `PalPad_Init`, `RegulationBattles_Init`, `Journal_Init10`, `ChatotCry_Init`, `Ribbons_Init` e `GlobalTrade_Init`. `PalPad_Init` grava `CHAR_EOS` no primeiro elemento de `trainerName` para cada uma das 16 entradas. `ChatotCry_Init` e `GlobalTrade_Init` usam `MI_CpuClear32` e `MI_CpuClearFast`; o Arkeon conecta essas funções originais ao crate `arkeon-ds-sdk-compat` em vez de duplicar implementações.

**Implementação Arkeon:** o build extrai os sete corpos C originais dessas unidades upstream e gera um dispatcher por ID de SaveTable. A API Rust `initialize_supported_upstream_save_table_entry` confere o ID e o tamanho retornado pela `sizeFunc` original antes de chamar a rotina. IDs ainda não ligados retornam `UnsupportedInitializer`; não há stub de sucesso.

**Verificação:** os testes chamam as sete funções C originais em buffers alinhados, conferem `CHAR_EOS` nas 16 entradas Pal Pad, confirmam múltiplos de quatro nas estruturas Chatot/GlobalTrade, preservam bytes de guarda e recusam página desalinhada antes da chamada C. Também testam ID desconhecido, rotina ainda não suportada e buffer curto.

**Limite:** sete de 38 initFuncs estão ligadas; não existe ainda execução completa de `SaveTable_Clear`, inicialização dos saves extras nem criação válida de save novo. As demais funções exigem serviços/estado como RTC, RNG, VBlank, Pokémon/Party, Easy Chat, checksums e contexto global de SaveData.

No incremento atual, o runtime ganhou fluxos separados de LCRNG e SPL RNG e um serviço de publicação/espera de VBlank. O RTC existente também passou a responder automaticamente à tag PXI 5 no dispatcher ARM7 host, com resposta pela FIFO inversa e IRQ18. Isso ainda não representa a execução de todo o peer ARM7/firmware Nitro nem a ligação dos globais RNG diretamente às unidades C originais.

## 13. Atualização da referência Eidos e compromisso de paridade integral — 07/12/2026

**Referência atual:** Project-Holon/eidos, branch main, HEAD e997721357ff9ec634cbc370f48262f01c686c40, consultado em 07/12/2026. A última release estável publicada é v0.2.9 (06/12/2026). O changelog da branch principal já contém a linha 0.3.0, que deve ser tratada como desenvolvimento até ser publicada em release. Foram reconsultados README, CHANGELOG, docs/status.md, boot/runtime, áudio, input, settings, gráficos, unified view, launcher, modding, multiplayer e consoles.

### 13.1 Escopo de paridade

O objetivo não é implementar apenas o renderer ou o modo widescreen. A paridade funcional do produto inclui todos estes grupos de capacidades documentados no Eidos, adaptados ao código e aos sistemas de Pokémon Platinum:

1. **Port nativo e runtime:** boot real, ciclo de frames/VBlank, scheduler, threads, memória DS, registradores, overlays, NitroFS, recursos, logs, testes headless e recuperação de falhas.
2. **Apresentação:** Dual Screen vertical/horizontal, inversão das telas, espaçamento configurável, janela/tela cheia/sem borda, resize/DPI, canvas único widescreen, receitas por cena e fallback seguro para Dual Screen.
3. **Estilos e UI:** três temas originais do Arkeon; interface do jogo e do aplicativo; menus de título e opções; diálogos, listas, equipe, mochila, Pokédex, PC, lojas, mapa, Pokétch, batalhas, salvamento e teclado virtual; navegação por teclado, controle e toque.
4. **Gráficos:** 2D completo do DS, pipeline 3D, texturas, modelos, câmeras, clima/fog, iluminação, contornos, antialiasing, resolução interna, escala independente da UI, backends GPU adequados, captura e fallback por cena.
5. **Áudio:** sequências, bancos, samples PCM/ADPCM, PSG, cries, efeitos, prioridades, 16 canais físicos, mixer, saída host, volume, latência, pausa/retomada e recuperação de dispositivo.
6. **Entrada e acessibilidade:** teclado, mouse, gamepads com hot-plug, touch/stylus, controle virtual multitoque, deadzone/repetição, remapeamento, ícones contextuais, foco visível, navegação sem mouse e opções de escala.
7. **Velocidade e opções:** texto instantâneo, velocidade de texto, VSync, pacing DS, fast-forward hold/toggle em 2x/4x/máximo, atalhos remapeáveis, indicador, screenshots, transições e opções do jogo separadas das opções do port.
8. **Cartuchos e dados:** escolha da imagem do usuário, identificação de jogo/revisão/região/idioma, validação, extração com progresso/cancelamento, cache versionado, verificação de integridade, modo standalone e parâmetros de linha de comando.
9. **Saves e perfis:** vários perfis isolados, slots sem limite artificial baixo, importar/exportar saves compatíveis, backups, recuperação, migração, manutenção transacional, prevenção de sobrescrita e dados de mods isolados por slot.
10. **Mods:** substituição de arquivos e membros NARC, regras declarativas, eventos tipados, API de estado, hooks explicitamente declarados, dados próprios por mod/save, configurações, mensagens, catálogo, instalação/atualização/remoção transacionais, assinatura/autenticidade, compatibilidade e logs.
11. **Modos de jogo e desafios:** Nuzlocke e variantes, restrições de equipe/itens/progresso, timer/splits, seed e painel de run, somente quando eventos reais de Platinum permitirem aplicação consistente e testável.
12. **Rede:** serviços de comunicação de Platinum, salas/Union Room, trocas/batalhas e, se viável, sessões cooperativas por relay autenticado, com timeout, reconexão e modo offline independente.
13. **Launcher e distribuição:** instalação/atualização do aplicativo, gestão de versões/builds locais, perfis, saves, mods, download com hash/assinatura, rollback, standalone e pacotes para cada plataforma autorizada.
14. **Ferramentas:** editor próprio de pontos e câmeras de batalha, editor de trajetórias de cenas widescreen, revisão visual de UI em múltiplas dimensões, inspetor Nitro, captura, benchmark, métricas de frame/áudio e relatórios de diagnóstico.
15. **Qualidade operacional:** testes de contrato, regressão de gameplay, imagens de referência, áudio comparado, logs úteis, limites de memória, recuperação de GPU, read-ahead/cache onde seguro, frame skipping só na apresentação e testes reais de instalação/execução.

A lista é alvo de cobertura, não declaração de que tudo já existe no Arkeon. Recursos em desenvolvimento no Eidos devem ser rotulados como tal, e recursos experimentais não podem ser apresentados como estáveis.

### 13.2 Adaptações obrigatórias para Platinum

- O seletor Black/White vira seleção de perfis/cartuchos/revisões/regiões/idiomas de Platinum efetivamente identificados; não haverá conteúdo de quinta geração só para imitar o menu.
- C-Gear, Tag Log, Entralink, Join Avenue, Musical e mecânicas exclusivas de Unova não serão transplantadas. Avaliar Pokétch, Underground, Union Room, Super Contests, Battle Frontier e demais sistemas reais de Platinum sem inventar equivalências.
- Batalhas remasterizadas devem usar mapas, modelos, colisões e câmeras próprios de Platinum. O posicionamento automático de batalhas do Eidos é uma referência algorítmica, não dados a copiar.
- Mods para espécies, formas, tipos, golpes, itens, bolas, learnsets, treinadores, lojas, efeitos e textos precisam respeitar IDs, tabelas, capacidade de memória, formatos e invariantes do save de quarta geração. O comportamento com o mod desativado, troca e exportação de Pokémon deve ser definido antes de ampliar limites.
- Multiplayer deve começar com os protocolos e fluxos locais/rede que Platinum realmente implementa. O relay pode transportar mensagens, mas não substituir a lógica original nem exigir conexão para jogar offline.
- Recursos externos opcionais (por exemplo, conquistas) só entram depois de boot, identificação estável do jogo e save validado, com privacidade configurável.

### 13.3 Plataformas

O escopo atual permanece **Windows x64, Linux x64 e Android arm64**. O fato de Eidos também oferecer macOS/iOS ou builds experimentais para Switch/PS Vita não adiciona essas plataformas automaticamente ao Arkeon. Qualquer ampliação exige decisão técnica documentada e validação própria.

### 13.4 Referência, status e honestidade

O README do Eidos resume a história principal como jogável, mas docs/status.md ainda descreve o caminho integrado como boot ao menu de título e lista a integração do campo/batalhas como trabalho de integração pendente; o milestone de jogo totalmente concluído também aparece aberto. Essa divergência será preservada como ressalva: não usar uma frase geral do README como prova suficiente. Para decisões de engenharia, comparar código, status detalhado, commits, testes e release publicada.

A linha 0.3.0 atualmente registrada no changelog inclui posicionamento automático de batalhas selvagens, pontos de câmera para 36 treinadores, suporte a iniciais de espécies adicionadas por mods e correções de ABI/idiomas/temporização. Esses itens foram adicionados à avaliação de paridade, mas permanecem classificados como desenvolvimento até release.

### 13.5 Ordem continua obrigatória

A paridade integral **não** muda a prioridade:

- **P0:** completar o boot nativo de Platinum, memória/endereço DS, ABI Nitro, InitSystem, NitroMain, scheduler/IRQ/VBlank, integração 2D/3D e áudio real.
- **P1:** alcançar o fluxo clássico jogável; fechar saves, controles, áudio host, janela, Dual Screen, configurações persistentes, pacing e distribuição mínima.
- **P2:** completar a experiência de produto: Remaster por cena, três temas originais, teclado virtual, acessibilidade, screenshots, perfis/slots e launcher.
- **P3:** sistema de mods completo e seguro, desafios, ferramentas especializadas, catálogo autenticado, conquistas opcionais e multiplayer/relay.

Não adianta construir o launcher, o catálogo de mods ou as telas de multiplayer antes de existir um jogo real sobre o qual essas funções operem. Cada recurso terá status próprio: não iniciado, em desenvolvimento, parcial, integrado, testado, experimental ou fora do escopo.

### 13.6 Regras não negociáveis

Continuam valendo integralmente docs/EIDOS_REFERENCE_POLICY.md, docs/EIDOS_REUSE_POLICY.md, docs/UPSTREAM_ATTRIBUTION.md, docs/SDK_REUSE.md e docs/DATA_POLICY.md: consultar o Eidos antes de cada incremento relevante; reutilizar somente componentes genéricos cobertos pela MIT após auditoria de cada arquivo e dependência; preservar licenças, copyright e proveniência em third_party; excluir gameplay, fontes de aletheia, assets e dados de Black/White; usar pret/pokeplatinum somente sob a autorização específica e os créditos registrados; não colocar ROM, firmware, saves ou dados extraídos no Git/CI/releases; trabalhar somente em main; e só marcar algo como pronto após integração, testes e validação nas plataformas aplicáveis.


### 13.7 Primeira fundação One Screen e Battle Remaster de Platinum (07/12/2026)

A revisão funcional consultou o Eidos HEAD `e997721357ff9ec634cbc370f48262f01c686c40`, incluindo `docs/unified-view.md`, `docs/unified-view-inventory.md` e o README. A regra importante é receita por cena, e não ocultação fixa da tela superior/inferior. As duas telas clássicas permanecem como opção e uma cena sem receita mantém o fallback Dual Screen.

A adaptação foi iniciada em código próprio:

- `arkeon_engine::unified_view` define `PresentationMode::DualScreen` e `OneScreenRemaster`, resolve Field e Battle por tipo de cena, e retorna DualScreenFallback para cena desconhecida. As receitas identificam o motor lógico principal sem assumir que ele está sempre no painel físico superior.
- `arkeon_engine::battle_remaster` descreve os layouts de batalha Single e Double: palco em canvas completo, status dos combatentes, mensagens, quatro comandos originais, quatro slots de golpe, seleção de alvo e regiões modais de Bag/Party. A ação de toque é semântica e deve ser encaminhada ao sistema original de entrada/menus de Platinum.
- `BattleCameraCatalog` aceita somente posições de câmera explícitas, medidas por map header, formação, âncora do jogador e raio de validade. O catálogo permanece vazio até existirem posições reais e revisadas.

**Limite obrigatório:** a entrega é um planejador de cena, geometria e hit testing, não uma apresentação já conectada. Não identifica ainda o estado de cena real de Platinum, não lê BattleContext/BattleSubscreen, não desenha os widgets e não alimenta o renderer/target de janela. O `FieldBattleDTO` consultado contém map header, terrain e background, mas não a posição mundial do jogador nem uma pose de câmera; não preencher o catálogo com câmeras arbitrárias. A lógica do combate continua no BattleContext/controladores originais. A Bolsa e a equipe são somente regiões modais nesta etapa, sem dados ou ações de seleção.

Detalhes e testes: [docs/ONE_SCREEN_BATTLE_REMASTER.md](ONE_SCREEN_BATTLE_REMASTER.md). Próximos passos: detecção real de processo/página, adaptador de comandos para BattleSubscreen, captura de posição mundial pré-batalha, calibração visual por mapa e formação, e integração do plano com os buffers renderizados. Nenhum código, asset ou dado de Black/White foi copiado do Eidos.


### 13.8 Composição RGBA por camadas para One Screen (07/12/2026)

O crate `arkeon-renderer` agora expõe `unified_present::compose_layered_frame`. A API recebe fontes RGBA independentes, recortes e destinos, compõe na ordem declarada e suporta nearest-neighbour, opacidade e alpha source-over. Isso elimina a premissa de que todo canvas de saída precisa ser apenas uma tela física ou duas telas DS empilhadas/lado a lado.

Cinco testes sintéticos cobrem HUD transparente sobre o motor principal, recorte de fonte, escala, ordem de camadas, transparência, opacidade zero e rejeição de índices/retângulos inválidos.

**Limite:** `SceneRecipe` ainda não é transformado automaticamente em `LayerBlit`; os buffers do main/sub engine, BG/OBJ/3D e a camada de UI ainda não vêm de uma sessão real do jogo. O compositor é a primitiva de desenho por camadas, não uma build One Screen jogável. Ver `docs/ONE_SCREEN_BATTLE_REMASTER.md`.


### 13.9 Preferências persistidas no caminho One Screen (07/12/2026)

`Hardware2dHostSession::render_configured` e `render_configured_and_submit` consomem `ApplicationSettings`. O valor persistido `screen.presentation` escolhe DualScreen ou Remaster; `dual_orientation`, `swap_screens` e `gap` constroem o fallback Dual. A validação das preferências precede qualquer alteração do layout. O `SettingsStore` já codifica/decodifica esses campos no esquema v1 e possui round-trip para Remaster; o host agora usa esse mesmo modelo.

Limite: ainda é um caminho de API do host, não há prova de que uma tela de opções interativa ou o loop de janela atual chame `render_configured`. Isso será parte da integração com o runtime/aplicativo. Ver [ONE_SCREEN_BATTLE_REMASTER.md](ONE_SCREEN_BATTLE_REMASTER.md).


### 13.10 Entrada do BG0 3D pré-rasterizado no One Screen (07/12/2026)

O renderer 2D aceita agora uma fonte opcional `G3dFrameBuffer` 256×192 para BG0 quando DISPCNT indica o motor principal com 3D habilitado. O buffer é inserido como `RenderedBackground` com a prioridade de BG0CNT e segue o compositor real dos demais BGs/OBJ, windows e efeitos. A rota chega até `Hardware2dHostSession::render_unified_with_main_3d` e `render_configured_with_main_3d`.

Testes verificam BG0 3D visível e a composição de BG1 por cima quando BG1 tem prioridade superior, além da rejeição de dimensões inválidas.

**Limite:** o Arkeon ainda não alimenta automaticamente essa API a partir da FIFO/display list GX original. As transformações e rasterização de comandos da batalha precisam produzir o framebuffer antes desta etapa. Isso conecta o destino BG0 do renderer, mas não comprova renderer 3D GX completo nem batalha Remaster jogável.

### 13.11 Decodificação estrutural do FIFO GX (07/12/2026)

O crate `arkeon-renderer::gx_fifo` agora reconhece os opcodes documentados da Geometry Engine e lê command words de até quatro slots, consumindo os parâmetros de cada comando na ordem correta. A implementação preserva o byte de opcode original, representa instruções desconhecidas como NOP sem parâmetros e rejeita slots vazios internos ou fluxos truncados. O teste sintético usa uma command word `BEGIN_VTXS + VTX_16 × 3` e valida também todos os comprimentos da tabela, incluindo matrizes 4×4, shininess e Box/Position/Vector tests.

A estrutura foi conferida contra ndsdoc (FIFO, matrix, vertex/polygon, vital e test commands) e GBATEK. Ver [GX_FIFO_DECODER.md](GX_FIFO_DECODER.md) e [REFERENCES.md](REFERENCES.md).

**Limite:** o código ainda não implementa FIFO/PIPE com capacidade e timing de hardware, execução dos comandos, pilhas de matrizes, transformação de vértices, geração de triângulos, materiais, iluminação, textura ou apresentação. O fluxo decodificado ainda não é produzido automaticamente a partir dos registradores/display lists de Platinum nem gera `G3dFrameBuffer`. É a camada de leitura e validação do protocolo, não um renderer 3D funcional.

### 13.12 Execução matricial inicial do GX (07/12/2026)

O módulo próprio arkeon-renderer::gx_matrix foi acrescentado sobre o decodificador da etapa anterior. Ele mantém matrizes de projeção, posição, direcional e textura; interpreta os modos 0–3; executa IDENTITY, LOAD/MULT 4×4/4×3/3×3, SCALE e TRANS; e valida o número de parâmetros. Os dados do DS são fornecidos por linhas na convenção de vetores-linha, enquanto o núcleo G3D do Arkeon usa vetores-coluna. A entrada é transposta, e a ordem de produto é adaptada para equivalência matemática. Os casos de modo 2 e a exceção de SCALE foram incluídos nos testes.

A revisão técnica usou ndsdoc 3d_matrix_commands e 3d_geometry_engine e a referência complementar GBATEK. Ver [GX_MATRIX_EXECUTION.md](GX_MATRIX_EXECUTION.md) e [G3D_PIPELINE.md](G3D_PIPELINE.md).

**Limite da entrega base:** nessa primeira etapa, as operações de pilha ainda não estavam disponíveis. A extensão posterior está registrada na seção 13.14. O executor não interpreta materiais, luzes ou texturas e não recebe MMIO/display lists de Platinum; portanto, não deve ser considerado uma Geometry Engine completa.

### 13.13 Execução de vértices, primitivas e rasterização GX inicial (07/12/2026)

O módulo próprio `arkeon-renderer::gx_vertex` consome comandos do decodificador e integra as matrizes do estágio 13.12. A etapa executa `VTX_16`, `VTX_10`, `VTX_XY`, `VTX_XZ`, `VTX_YZ` e `VTX_DIFF`; mantém os atributos `COLOR`, `NORMAL` e `TEXCOORD`; e monta as quatro topologias iniciadas por `BEGIN_VTXS` (triangles, quads, triangle strips e quad strips). `END_VTXS` permanece no-op, conforme o comportamento documentado do DS. `VTX_DIFF` é sign-extended diretamente para a coordenada FX12 e tem alcance efetivo aproximado de ±0,125.

A API `rasterize_into` conecta esses triângulos ao núcleo 3D do Arkeon: clipping homogêneo nos seis planos, projeção e rasterização de cor/profundidade em `G3dFrameBuffer`. Testes sintéticos cobrem os formatos de posição, sinais, escala de VTX_DIFF, atualização parcial, atributos persistentes, winding das primitivas, clipping e pixels resultantes. Ver [GX_VERTEX_EXECUTION.md](GX_VERTEX_EXECUTION.md) e [G3D_PIPELINE.md](G3D_PIPELINE.md).

**Limite:** a sequência ainda é fornecida por chamador e não é lida da FIFO/MMIO/display lists de Platinum. O rasterizer atual não usa normais/UV, iluminação, texturas, culling ou polygon RAM; `SWAP_BUFFERS` ainda não aciona o pipeline físico de buffers. O módulo é uma primeira execução de software GX, não a Geometry Engine completa nem o remaster jogável. O commit de execução passou no CI Linux/Windows e no job de runtime/ABI Android arm64.

### 13.14 Pilhas matriciais GX e sinalização parcial de GXSTAT (07/12/2026)

O executor matricial agora implementa as pilhas específicas dos quatro modos: projeção e textura com profundidade de um slot; posição/direcional com 32 slots e estado sincronizado. PUSH e POP atualizam os ponteiros; POP interpreta seu parâmetro como signed de seis bits. STORE e RESTORE usam o índice de cinco bits sem mover o ponteiro. Os comandos de pilha de posição/direcional operam sobre as duas matrizes também em MTX_MODE=1, embora as operações matriciais comuns desse modo modifiquem somente posição.

Overflow e underflow definem uma flag sticky. A operação ainda usa o endereço mascarado e executa o acesso mesmo quando a flag é ativada, conforme o comportamento comparativo verificado. A API gx_status_bits() expõe os campos já modelados de GXSTAT: bits 8–12, bit 13 e bit 15. Testes cobrem os limites, wrap dos ponteiros, POP negativo, slot 31, pilhas de uma posição e limpeza da flag.

**Limite:** GXSTAT ainda não é lido/escrito pelo endereço guest 0x04000600. Busy, FIFO, níveis, thresholds e IRQ do FIFO não estão implementados, e o estado matricial não está sincronizado a comandos que chegam pela FIFO real ou pelas portas indiretas. As rotas permanecem APIs isoladas do executor; a aprovação CI inclui Linux, Windows e o job Android arm64. Ver [GX_MATRIX_EXECUTION.md](GX_MATRIX_EXECUTION.md).

### 13.15 Transporte MMIO da Command FIFO GX (07/12/2026)

O serviço ds-services agora modela o mapa de comandos da Geometry Engine: GXFIFO direto e aliases em 0x04000400–0x0400043F; portas indiretas em 0x04000440–0x040005FF; GXSTAT em 0x04000600; RAM_COUNT em 0x04000604. O endereço de cada porta é 0x04000440 + (opcode - 0x10) * 4: MTX_MODE (0x10) fica em 0x04000440; BOX_TEST (0x70), POS_TEST (0x71) e VEC_TEST (0x72) ficam em 0x040005C0, 0x040005C4 e 0x040005C8.

A entrada direta divide a command word em até quatro opcodes e recebe depois os parâmetros na ordem; o dummy zero terminal exigido por comando direto sem parâmetros é consumido sem virar entrada. As portas indiretas mantêm buffer de parâmetros por opcode e só publicam o comando quando todos os parâmetros chegaram. Os parâmetros concluídos são preservados em entradas opcode+palavra, sem agrupar comandos incompletos de portas distintas.

A estrutura fixa mantém 256 entradas na FIFO e quatro no PIPE. Retirar do PIPE pode repor até duas entradas quando o PIPE cai abaixo de três. GXSTAT reflete count da FIFO (16–24), less-than-half (25), FIFO-empty (26), general busy (27), campos matriciais publicados pelo adaptador (8–15) e IRQ mode (30–31). FIFO-empty é independente do PIPE: o FIFO pode estar vazio enquanto há comandos no PIPE. A condição de IRQ configurada é consultável, mas a entrega à IRQ21 ainda não está conectada.

GuestMemorySession despacha acessos ARM9 alinhados de 32 bits para GXFIFO/portas e leitura/escrita de GXSTAT. RAM_COUNT é lido como zero enquanto Polygon/Vertex RAM não existe; escrita é rejeitada. A tentativa de escrever com FIFO/PIPE cheios devolve erro ao adaptador, ainda sem bloquear o processador guest como no hardware.

**Limite:** esta etapa fecha o transporte MMIO, não a execução geométrica. Nenhum consumidor host drena automaticamente a fila para `GxVertexEngine`; os campos de pilha matricial ainda precisam ser publicados pelo adaptador; o reset W1C ainda precisa ser consumido pelas matrizes; DMA/NDMA, backpressure/timing, IRQ21, registradores de teste e display lists permanecem pendentes. Ver [GX_COMMAND_FIFO.md](GX_COMMAND_FIFO.md).

### 13.16 Consumidor GX host e composição do quadro Platinum (08/12/2026)

GxGeometryHostSession agora consome entradas do PIPE em orçamento limitado, preserva comandos incompletos entre chamadas, agrupa parâmetros e executa o subconjunto suportado por GxVertexEngine. Comandos não suportados são contabilizados sem interromper o fluxo. SWAP_BUFFERS finaliza a lista, rasteriza no framebuffer de fundo e troca os buffers de software.

PlatinumFrameHostSession combina esse consumidor com Hardware2dHostSession. O framebuffer frontal é passado para o compositor 2D como BG0; o modo Dual/One Screen e a possibilidade de submeter o canvas ao presenter continuam a cargo do adaptador de apresentação.

PlatinumFrameCallbacks integra o host ao FrameDriver existente. A ordem observada e testada é: callback externo de lógica guest, callback de commit durante VBlank e composição/renderização. O adaptador pode operar headless ou submeter o quadro à janela e mantém o resultado do último render para captura/telemetria. Os testes cobrem sucesso, SWAP_BUFFERS e falha do step sem avançar para apresentação.

**Limite:** o callback de lógica guest ainda é fornecido pelo host. Não existe CPU ARM9 nem execução real de NitroMain no Arkeon; portanto, o adaptador não inicia o cartucho nem cria display lists a partir do programa original. IRQ21, DMA/NDMA, timing/backpressure, Polygon/Vertex RAM, test result registers, materiais, iluminação e texturas continuam pendentes. O SWAP_BUFFERS executa troca de framebuffers de software, não a totalidade da geometria física do DS. Ver [GX_FRAME_HOST.md](GX_FRAME_HOST.md) e [G3D_PIPELINE.md](G3D_PIPELINE.md).
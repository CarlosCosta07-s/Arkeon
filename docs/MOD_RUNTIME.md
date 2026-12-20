# Ciclo de vida de mods em runtime — Arkeon

## Referência funcional

A referência consultada é Project-Holon/eidos/main, HEAD `1263a35b4541e4342e60b5a81a1e67b05e07ec47` (03/12/2026). `docs/files.md` e `docs/mods.md` descrevem a resolução em camadas e a invalidação de cache; `docs/launcher.md` documenta o ciclo local de instalar, ativar/desativar e remover por perfil; `docs/mod-state.md` define que remover um mod não apaga automaticamente o estado persistente pertencente a ele. O Eidos é usado somente como referência observável e documental.

O Arkeon implementa o mesmo resultado observável em Rust, sem reproduzir a API nem o formato interno do Eidos.

## API própria

O manifesto de cada mod continua sendo arkeon.mod, com name e priority opcionais. A prioridade maior vence; no empate, a raiz montada por último vence.

A API DataVfs fornece:
- add_mod_root(path): canonicaliza e valida a raiz, lê o manifesto e monta a camada; montar duas vezes a mesma raiz retorna DuplicateModRoot.
- remove_mod_root(path): desmonta a raiz canônica e informa se ela estava montada.
- clear_mod_roots(): remove todas as raízes de mod e retorna a quantidade removida.
- set_data_root(path): troca ou limpa a raiz de dados extraídos, validando o novo diretório antes de alterar o estado.
- mod_count() e mods_in_load_order(): consultam o estado atual das camadas.

Essas operações são expostas também por HostFileSystem, SessionHostFileSystem, NitroFileApi e NitroFsFileRegistry. No runtime, o acesso recomendado continua sendo pela closure protegida NitroFsArchiveSession::with_files, sem expor o registry ou os handles internos fora da sessão.

## Cache e arquivos já abertos

Qualquer adição/remoção/limpeza de mods ou troca da raiz de dados invalida o mapa de cache de NARC para novas aberturas. O cache guarda referências fracas; cada handle de NARC aberto mantém a referência forte da imagem que recebeu. Assim:

1. Um NARC aberto antes da mudança continua lendo os bytes da versão antiga até ser fechado.
2. Uma nova abertura depois da mudança resolve as camadas atuais e constrói ou reutiliza uma imagem correspondente à configuração atual.
3. Quando não restam handles para uma imagem antiga, ela pode ser liberada.
4. Entradas fracas sem handles são removidas durante a próxima abertura de NARC.

Arquivos de dados completos também são abertos como streams. Um handle que já existe mantém o stream aberto; uma abertura nova resolve o caminho de novo.

As raízes precisam continuar acessíveis até serem removidas. A remoção recebe o caminho canônico da pasta existente. Para atualizar o conteúdo de uma raiz, remova-a e monte-a novamente; o remount invalida o cache e recebe uma nova posição de precedência.

## Sincronização e segurança

A lista de roots e o cache são protegidos pelo mutex da sessão hospedeira. A API de arquivo serializa as mudanças com as operações de abertura. O NitroFsFileRegistry também mantém sua própria trava enquanto encaminha uma alteração de roots, preservando a ordem de acesso usada pelos chamadores Nitro FS.

Cada raiz é canonicalizada; arquivos e manifestos que resolvam por link simbólico para fora da raiz são recusados. Caminhos NitroFS são normalizados e segmentos de subida não podem escapar da raiz. Arquivos extraídos, ROMs e saves não são modificados pela montagem de mods.

## Verificação sintética

Os testes cobrem:
- rejeição de montagem duplicada;
- remoção de uma raiz específica e limpeza de todas;
- substituição da raiz de dados;
- precedência de duas raízes com o mesmo caminho;
- abertura de um NARC com o primeiro mod, montagem de um segundo mod e confirmação de que o handle antigo mantém seus bytes;
- confirmação de que novas aberturas usam o segundo mod;
- remoção do segundo mod e retorno à primeira versão;
- limpeza dos mods e retorno ao NARC físico do cartucho.

Esses testes usam diretórios temporários, buffers sintéticos e NARC sintético. A CI valida formatação, testes, ABI C/Rust e Clippy em Linux/Windows, além da compilação de runtime e ABI para Android arm64; cada mudança deve ser revalidada no run correspondente ao SHA publicado.

## Limites restantes

Esta etapa fornece a API de runtime para as raízes, não uma interface gráfica. Ainda faltam UI para instalar/ativar/desativar/remover mods, gerenciador de pacotes, atualização de mods por índice, dependências e compatibilidade declarada, permissões por mod, logs por mod, formatos legíveis/conversores, hooks de código, API de eventos e ABI C Nitro FS completa.

## Catálogo por perfil e importação local

O método `mount_enabled(&mut DataVfs)` restaura as camadas persistidas como habilitadas quando um perfil é reaberto. A operação valida o catálogo inteiro antes de montar a primeira raiz; se uma montagem falhar, remove apenas as raízes adicionadas por essa chamada, em ordem inversa, e mantém intocadas as raízes que já existiam no VFS. A ordem inicial do catálogo é determinística por ID; a ordenação por prioridade do manifesto continua sob responsabilidade do DataVfs.

A revisão funcional de Project-Holon/eidos/main em 03/12/2026 (HEAD 1263a35) confirma que o fluxo de gerenciamento separa mods habilitados/desabilitados por perfil, permite adicionar uma pasta ou pacote e não exige um índice remoto configurado para listar o estado local. A interface do Eidos também distingue as falhas de instalação do estado atual, preservando a instalação existente quando uma operação não termina.

O Arkeon adiciona o módulo original Rust `arkeon_engine::mod_manager`:

- Cada perfil usa uma raiz própria com subpastas `enabled/`, `disabled/` e `.staging/`.
- `scan()` enumera os dois estados, detecta IDs duplicados, recusa links simbólicos e valida cada raiz com o parser existente do DataVfs. Nome e prioridade continuam vindo de `arkeon.mod`; o formato não foi expandido nesta etapa.
- `install_from_folder(source, id)` importa uma pasta para a área temporária, compara recursivamente nomes, tipos e bytes de todos os arquivos e só depois renomeia o conteúdo validado para `disabled/<id>`. A importação não ativa o pacote automaticamente.
- `set_enabled(id, enabled, vfs)` move a pasta entre os diretórios e monta/desmonta a raiz no DataVfs. Se a montagem falhar, tenta retornar o pacote para a pasta de origem; se a restauração também falhar, retorna um erro explícito que contém as duas falhas.
- O ID usa somente letras ASCII minúsculas, dígitos, hífen e sublinhado, com limite de 64 bytes, para impedir separadores e ambiguidades de nome entre plataformas.
- O importador recusa links simbólicos e arquivos especiais. Ele copia arquivos comuns; não executa código nativo de mods.

**Testes sintéticos:** importação verificada e inativa por padrão; ativação que passa a fornecer um override ao VFS; desativação que remove o override; chamadas idempotentes; duplicidade de ID; manifesto inválido sem instalação parcial; caminhos de ID maliciosos; origem que sobrepõe o armazenamento; link simbólico recusado.

## Desinstalação local e recuperação de limpeza

`uninstall(id, vfs)` remove o pacote do catálogo do perfil. Para um mod habilitado, primeiro tenta desmontar sua raiz do `DataVfs`; em seguida renomeia atomicamente a pasta para uma entrada `uninstall-*` dentro de `.staging`, no mesmo armazenamento, e só então apaga a quarentena. Se a renomeação falhar após a desmontagem, tenta remontar a raiz original e informa explicitamente falha dupla se a restauração também falhar.

Quando a exclusão da quarentena falha, o pacote já está fora das pastas `enabled/` e `disabled/`, portanto não reaparece em `scan()`. O resultado `ModRemovalResult::CleanupPending` preserva o caminho e o motivo; `cleanup_pending_removals()` permite repetir a limpeza e atua somente em entradas de primeiro nível com o prefixo reservado `uninstall-`, sem apagar estágios `install-*` de importações incompletas. O teste dessa rotina usa uma quarentena sintética e confirma que outros estágios permanecem intactos.

A documentação do Eidos (`docs/mod-state.md`, seção “Removal”) deixa os dados persistentes próprios do mod no disco quando o pacote é removido, para permitir reativação sem apagar o progresso que o mod armazenou. O Arkeon ainda não implementa armazenamento de estado por mod; esta desinstalação apaga somente a pasta do pacote e não tenta apagar dados de save. Quando o estado por mod for desenvolvido, ele deverá ter namespace separado e política explícita de retenção/limpeza.

**Verificação sintética desta etapa:** remover pacote habilitado e confirmar que a camada deixa de aparecer no `DataVfs`; remover pacote desabilitado sem alterar o VFS; varrer e limpar quarentena pendente sem tocar em outros estágios.

**Limites restantes:** ainda não existe UI in-game, substituição/atualização atômica, importação de arquivo compactado, índice remoto configurável, download verificado, SHA-256/assinatura autenticada, declaração de Platinum/revisão/API no manifesto, ordenação manual persistida ou permissões por mod. A comparação byte a byte da importação local protege contra cópia incompleta, mas não autentica a origem. Mods de código continuam sem suporte e nenhum código nativo é executado.


## Atualização local transacional e recuperação

A revisão pública do Eidos em 03/12/2026 (HEAD `1263a35b4541e4342e60b5a81a1e67b05e07ec47`) documenta na página do launcher os comandos Install/Update para mods do índice `katalogos` e, no changelog, a verificação do download antes da extração. O Eidos também mantém as listas de mods associadas ao perfil. Essa referência descreve o fluxo remoto do Eidos; não implica que Arkeon já tenha índice, rede ou autenticação de pacotes.

**Implementação original do Arkeon:** `update_from_folder(source, id, vfs)` substitui uma instalação existente usando uma pasta local:

1. Copia os arquivos para `.staging/update-stage-*`, recusa links simbólicos/arquivos especiais, compara recursivamente nomes, tipos e bytes com a origem e valida o manifesto pelo DataVfs. A versão ativa não é tocada durante esta fase.
2. Preserva o bucket original (`enabled/` ou `disabled/`) e o estado real de montagem. Se estava montada, remove a raiz antiga do VFS antes da troca.
3. Renomeia a versão anterior para `.staging/update-backup-*` no mesmo armazenamento e coloca a pasta validada no caminho original. Se a raiz anterior estava montada, monta a nova versão e aplica o novo manifesto/prioridade.
4. Falhas de renomeação ou montagem tentam restaurar os diretórios e a montagem anteriores. Falha dupla retorna `RollbackFailed`, sem esconder o caminho que precisa de recuperação.
5. Se a exclusão do backup anterior falhar depois da ativação, retorna `ModUpdateResult::CleanupPending`. `cleanup_pending_updates()` só apaga o backup se o novo destino existir e passar novamente por `inspect_mod`; se o destino estiver ausente, retorna `UpdateRecoveryRequired` e preserva a cópia antiga.

**Recuperação após encerramento inesperado:** `ModManager::open()` examina os backups com nome e bucket válidos. Se o destino ainda não existe, restaura a versão anterior e descarta o staging correspondente. Se o destino existe e é válido, mantém a nova versão e deixa o backup isolado para limpeza explícita. Se o destino existe, mas não passa na validação, move-o para staging e tenta restaurar a versão anterior. Assim, uma interrupção entre as duas renomeações não apaga a única cópia anterior. A recuperação não toca em diretórios `install-*` nem em dados fora da raiz privada do perfil.

**Testes sintéticos adicionados:** atualização de mod habilitado com nova prioridade e override visível no VFS; atualização de mod desabilitado sem montagem; manifesto inválido mantendo versão e montagem anteriores; recuperação de backup quando o destino está ausente; manutenção da nova versão quando a troca terminou antes da interrupção; limpeza de backup concluído; recusa de limpar um backup quando falta o destino e restauração ao reabrir o perfil.

**Limites:** a entrada desta API é uma pasta local. Ainda não há índice remoto, download, extração de pacote compactado, SHA-256/assinatura autenticada, política de compatibilidade por revisão/região/idioma de Pokémon Platinum, ordenação manual persistida, permissões, logs por mod ou interface gráfica. A comparação de bytes verifica a cópia local, mas não autentica o distribuidor. Nenhum código nativo é carregado ou executado.


## Importação de pacotes ZIP

O método \`ModManager::install_from_archive(source, id)\` aceita um ZIP comum cujo conteúdo na raiz já corresponde à árvore do mod. O manifesto \`arkeon.mod\` continua sendo opcional e mantém somente as chaves reconhecidas pelo DataVfs (\`name\` e \`priority\`). Não é aceito um diretório de envelope que esconda a raiz do pacote.

A extração é feita pelo leitor próprio do Arkeon em \`mod_archive\`, sem usar a extração automática da biblioteca. O importador valida a tabela inteira antes de gravar: recusa caminhos absolutos, \`..\`, segmentos vazios, barras invertidas, nomes reservados do Windows, colisões sem distinção de maiúsculas/minúsculas, links simbólicos, criptografia e tipos POSIX especiais. Somente métodos Stored e Deflate são aceitos. Os limites atuais são 128 MiB por arquivo ZIP, 8192 entradas, 64 MiB por arquivo extraído, 256 MiB no total, razão de compressão máxima de 1000:1, caminhos de até 1024 bytes/32 níveis e componentes de até 255 bytes. A leitura até o fim de cada entrada valida o CRC-32 do ZIP. A extração vai para \`.staging\`, valida o manifesto e só então renomeia atomicamente para \`disabled/<id>\`; o mod não é ativado automaticamente nem executa código.

CRC-32 detecta corrupção acidental, mas não autentica editor, autor ou origem. Não há ainda assinatura digital, hash confiável de catálogo, índice remoto, download, atualização por ZIP ou interface para selecionar pacotes. A verificação de origem e distribuição confiável exige um modelo futuro de chaves públicas e assinatura do índice/artefato; não é substituída pelo CRC do contêiner.


## Atualização transacional a partir de ZIP

O método `ModManager::update_from_archive(source, id, vfs)` atualiza um mod já instalado a partir de ZIP padrão. O arquivo de origem precisa ser regular e estar fora do armazenamento do perfil. O importador limita a extração pelos mesmos critérios de `install_from_archive` e valida CRC ao ler as entradas. O pacote deve ter a árvore do mod diretamente na raiz.

A extração inicial ocorre em uma pasta temporária exclusiva do sistema; depois `update_from_folder` copia e compara a árvore para o staging privado do perfil, valida `arkeon.mod` e executa a troca transacional já existente. Assim, a versão habilitada continua habilitada e é remontada no DataVfs; a versão desabilitada continua fora do VFS. Falha na extração ou na validação não altera a instalação atual. A pasta temporária de entrada é removida ao sair da chamada, inclusive em retornos de erro.

**Testes sintéticos:** atualização ZIP de mod habilitado com verificação de novo override/prioridade e mount; atualização ZIP de mod desabilitado sem montagem; manifesto inválido em ZIP preservando pacote e mount anteriores. Os testes não usam dados reais de Platinum.

**Limites:** a API é local e recebe um ZIP já disponível no dispositivo. Não existe índice remoto, download, autenticação de editor, hash de catálogo confiável, assinatura digital, confirmação/UI ou atualização em segundo plano. CRC-32 indica corrupção acidental, não procedência. O suporte continua limitado a substituições de dados aceitas por DataVfs, sem execução de código nativo.


## Modelo de catálogo de mods (contrato de domínio v1)

A revisão pública de Project-Holon/eidos/main foi reconsultada em 03/12/2026, HEAD 3cb8b4339161581fd9a77020f46323e7b6f904ec. Foram conferidos docs/launcher.md (blob 57471d7ae826d48d3631b34212d841a4af595fd0), docs/mods.md (blob aae24188e65ed982db555702996a9b1dc73f9a58) e docs/mod-state.md (blob 4e85470378ac37bc6621c7db99a6d8d969fcb1e2). A documentação do launcher descreve mods por perfil, endereço de índice opcional nas configurações e estado explícito quando nenhum índice foi configurado. A camada de dados é separada da lista do launcher. Nenhum código, formato interno, ferramenta ou asset do Eidos foi reutilizado.

O Arkeon adiciona o módulo Rust arkeon_engine::mod_catalog com um modelo em memória versionado. Cada catálogo tem ID portátil, versão do contrato e entradas únicas. Cada entrada define ID, nome, versão SemVer, descrição opcional, ZIP com URL HTTPS, tamanho e SHA-256, e combinações explícitas de região/revisão de Pokémon Platinum. O filtro compara pares exatos de região e revisão; não presume que todas as revisões de uma região sejam compatíveis porque uma delas foi declarada.

A compatibilidade fica vinculada aos tipos PlatinumIdentity e PlatinumRegion já usados pelo identificador de cartucho. Hoje o código do Arkeon reconhece somente CPUE (Estados Unidos) e CPUF (França). O contrato não aceita declarar regiões que o detector atual ainda não reconhece. O limite de tamanho do arquivo é compartilhado com o importador ZIP local: 128 MiB. A validação de IDs foi unificada com a regra do gerenciador local para evitar divergência entre catálogo e armazenamento.

A validação também limita o catálogo a 2.048 entradas, recusa IDs duplicados, valida texto de apresentação, SemVer, endereços HTTPS com host DNS e caminho, SHA-256 em 64 caracteres hexadecimais minúsculos, tamanho não nulo e combinações Platinum repetidas. A visão ValidatedModCatalog fornece consulta somente leitura e filtragem por identidade já validada.

**Limite deliberado desta etapa:** o módulo é um contrato de domínio em memória, não define ainda um formato JSON/TOML de transporte, parser, cliente HTTP ou download. Não foi adicionada dependência de serialização sem o registro e a aprovação exigidos pelo CONTRIBUTING.md. A forma hexadecimal e o tamanho do SHA-256 são validados, mas os bytes do ZIP ainda não são calculados nem comparados. Um hash publicado pelo mesmo catálogo não autentica o catálogo; assinatura do documento e do artefato, chave pública confiável, download seguro, cache ETag, UI e integração com update_from_archive continuam pendentes. Nenhuma entrada é apresentada como confiável ou instalável apenas por passar nesta validação.


## Formato JSON de catálogo Arkeon v1

O leitor `ModCatalog::from_json(&[u8])` recebe um documento UTF-8 JSON e valida o contrato inteiro antes de devolver o modelo. A forma canônica usa os campos `schema_version`, `catalog_id` e `entries`; cada entrada contém `id`, `name`, `version`, `description` (string ou null, opcional), `compatibility.builds` e `archive` (`url`, `size_bytes`, `sha256`). Região é declarada como `united_states` ou `france`, com revisão numérica explícita.

Exemplo de documento sintético:

```json
{
  "schema_version": 1,
  "catalog_id": "community",
  "entries": [{
    "id": "sample-mod",
    "name": "Sample Mod",
    "version": "1.0.0",
    "description": null,
    "compatibility": {
      "builds": [
        { "region": "united_states", "revision": 0 },
        { "region": "united_states", "revision": 1 }
      ]
    },
    "archive": {
      "url": "https://mods.example.org/sample-mod.zip",
      "size_bytes": 4096,
      "sha256": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
    }
  }]
}
```

O parser próprio não adiciona dependências: limita o documento a 1 MiB, profundidade a 32 níveis e 50.000 valores JSON; recusa chaves duplicadas/desconhecidas, campos ausentes, tipos incorretos, números não inteiros, regiões ainda não reconhecidas, escapes/surrogates inválidos, UTF-8 inválido e conteúdo após o valor raiz. A validação de domínio permanece separada e verifica IDs, SemVer, URL HTTPS, tamanho ZIP, digest hexadecimal e compatibilidade.

**Limites de segurança:** a leitura do JSON não autentica o catálogo nem verifica o SHA-256 contra bytes de arquivo. O endereço é apenas metadado; não há requisição, redirecionamento, resolução DNS, download, armazenamento em cache ou instalação automática. O catálogo não deve ser tratado como confiável até existir assinatura digital com chave pública confiável e política de rotação/revogação. O módulo continua restrito a mods de substituição de dados.


## Assinatura Ed25519 do catálogo

O módulo arkeon_engine::mod_catalog_trust verifica uma assinatura destacada de 64 bytes identificada por key_id. CatalogTrustStore é construído pelo chamador com TrustedCatalogKey já provisionadas pela aplicação; o catálogo remoto nunca fornece a chave que o autentica. As chaves públicas são verificadas com a checagem de codificação canônica e de ordem fraca da biblioteca antes de entrarem no conjunto imutável. Conjuntos vazios e IDs duplicados são recusados.

verify_catalog_json(document, signature, trust_store) verifica Ed25519 sobre a concatenação de um contexto fixo de domínio (ARKEON\0MOD-CATALOG\0V1\0) e dos bytes exatos do JSON. Só depois da assinatura válida o documento é passado a ModCatalog::from_json, que executa o parsing estrito e a validação de compatibilidade Platinum. Alterar whitespace, ordem dos campos, conteúdo ou codificação invalida a assinatura. A versão assinada do catálogo é devolvida como VerifiedModCatalog, que mantém privado o modelo e o ID do signatário; o tipo só pode ser construído pela rotina de verificação.

**Provisionamento ainda pendente:** o repositório não inclui chave pública de produção nem um provedor oficial de catálogo. A aplicação deverá injetar chaves confiáveis por um canal de distribuição protegido e gerir rotação/revogação sem aceitar chaves vindas do próprio catálogo. A fixture de assinatura usada pelos testes é determinística e sintética; nenhuma chave privada de produção foi adicionada.

**Limites:** esta etapa autentica somente os bytes do documento JSON. Não faz HTTP, não segue redirecionamentos, não baixa arquivos, não calcula nem compara o SHA-256 declarado com os bytes do ZIP e não instala mods. Uma assinatura JSON válida não é prova de que o ZIP foi baixado corretamente ou de que o arquivo corresponde ao digest publicado. Antes da instalação remota, o próximo passo deverá limitar o download, calcular o SHA-256 dos bytes efetivamente recebidos e compará-lo com o digest assinado; somente então deve chamar a atualização transacional local. Não há carregamento de código nativo de mod.

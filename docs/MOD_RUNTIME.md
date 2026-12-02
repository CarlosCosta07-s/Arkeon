# Ciclo de vida de mods em runtime — Arkeon

## Referência funcional

A referência consultada é Project-Holon/eidos/main, SHA cdcc39691aa5cbb82cc329162f247b4841106a0f, em especial docs/files.md. O Eidos permite adicionar e limpar roots de mods durante o processo e descarta o cache de NARC quando a lista de roots muda.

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

Esses testes usam diretórios temporários e ROM/NARC sintéticos. A execução da CI para a implementação de membros NARC e para o novo ciclo de vida ainda está pendente; não marcar como validado até obter resultados atuais para Linux, Windows e Android arm64.

## Limites restantes

Esta etapa fornece a API de runtime para as raízes, não uma interface gráfica. Ainda faltam UI para instalar/ativar/desativar/remover mods, gerenciador de pacotes, atualização de mods por índice, dependências e compatibilidade declarada, permissões por mod, logs por mod, formatos legíveis/conversores, hooks de código, API de eventos e ABI C Nitro FS completa.
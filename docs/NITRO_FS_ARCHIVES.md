# Registry de tokens guest para FSArchive

## Motivação e referência

O campo \`FSFile.arc\` no Nintendo DS representa um endereço guest de \`FSArchive\`. O wire model C do Arkeon mantém esse campo como u32, porque um ponteiro de 32 bits do DS não pode ser tratado como ponteiro nativo num host x64.

O Eidos continua sendo a referência de comportamento para o ciclo de vida de arquivos e archives; sua implementação não foi copiada. Para Platinum, a superfície pública observada em \`include/nitro/fs/file.h\` inclui \`FSFileID { FSArchive *arc; u32 file_id; }\`, e \`FS_OpenFileFast\`/ \`FS_OpenFileDirect\` recebem uma referência ao archive. Portanto, resolver somente o File ID u16 do ROM principal não satisfaz o contrato completo.

## Implementação Arkeon

Módulo: \`arkeon_engine::nitro_fs_archive_registry\`.

### Tipos

- \`GuestArchiveToken\`: valor u32 não nulo e alinhado a quatro bytes, que pode ser armazenado em \`FSFile.arc\`.
- \`NitroFsSessionKey\`: chave u64 não nula fornecida pelo proprietário do runtime; correlaciona o archive com a sessão NitroFS correta.
- \`ArchiveRegistrationId\`: identidade monotônica de uma geração de registro. Se o mesmo endereço guest for reutilizado depois de unregister, recebe um ID diferente.
- \`ArchiveBinding\`: associação imutável entre token guest, sessão, tipo \`MainRom\` e ID de registro.
- \`FsArchiveLease\`: retém uma referência Arc ao binding enquanto um consumidor usa o archive.

### Operações

\`register_main_rom(token, session_key)\` registra a associação do cartucho principal. Rejeita token já registrado e uma segunda ROM principal na mesma sessão.

\`resolve(token)\` faz consulta pontual e devolve os metadados da associação. Como não retém a associação, não deve ser usada para uma operação longa ou concorrente.

\`acquire(token)\` devolve um lease. A futura ponte C/runtime deve manter esse lease durante a vida de cada arquivo aberto ou operação que dependa do archive.

\`unregister_main_rom(token, session_key)\` remove o binding apenas quando a chave confere e não existem leases ativos. A chamada não libera Main Arena, não fecha arquivos automaticamente e não destrói o backend NitroFS.

### Garantias

- Não converte tokens guest em ponteiros nativos.
- Não armazena endereços de host em objetos FSFile/FSArchive do jogo.
- Recusa token zero ou sem alinhamento de palavra.
- Recusa dois registros no mesmo token.
- Recusa dois archives ROM principais na mesma sessão.
- Isola unregister por chave da sessão proprietária.
- Impede unregister enquanto qualquer lease Arc estiver ativo.
- Não reutiliza o ID da geração de registro ao reciclar um endereço guest.
- Esgotamento do contador retorna erro, sem wrap.

## Testes sintéticos

O módulo testa tokens nulos/desalinhados, chaves inválidas, registro/resolução, duplicidades, isolamento de sessão, leases ativos, unregister, endereço reutilizado com nova geração e múltiplos leases simultâneos.

Nenhum ponteiro C é desreferenciado pelos testes e nenhum dado de ROM é incorporado ao repositório.

## O que ainda não está conectado

A tabela é uma fronteira de identidade, não a implementação de \`FSArchive\`. Ainda faltam:

1. Um proprietário do runtime que gere uma \`NitroFsSessionKey\` e a associe ao \`NitroFsRuntime\` ativo.
2. Criar e inicializar a representação host de archive \`rom\` depois do estado \`FS_Init\`, associando-a a um token guest válido e ao buffer FAT/FNT ativo.
3. Ligar \`FSFile.arc\` e \`FSFileID.arc\` recebidos na borda C à chamada \`acquire(token)\`.
4. Manter um \`FsArchiveLease\` por arquivo aberto e liberá-lo somente depois de \`FS_CloseFile\` ou do término/cancelamento de uma operação assíncrona.
5. Atualizar os campos inline/status do wire FSFile sem expor ponteiros host.
6. Implementar \`FS_OpenFileFast\` e \`FS_OpenFileDirect\` com resolução de archive, e não apenas com a FAT do ROM principal.
7. Validar chamadas concorrentes de open/read/close/unload e impedir que \`FS_UnloadTable\` ou \`FS_End\` ocorra enquanto arquivos/overlays ainda usam o archive.

O helper inline do wire model \`FS_GetAttachedArchive\` ainda produz um valor de ponteiro a partir do token. Esse resultado só pode ser usado como identificador opaco e passado de volta ao registry; não pode ser dereferenciado até existir uma representação host completa do archive.

A adição desta tabela não significa que \`FS_Init\`, \`FS_OpenFileFast\`, \`FS_OpenFileDirect\`, \`FS_UnloadTable\`, o archive \`rom\` ou o boot de Platinum já estejam funcionais.

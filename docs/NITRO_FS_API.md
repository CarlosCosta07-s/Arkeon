# Adaptador síncrono da API Nitro FS — Arkeon

## Referências consultadas

Consulta em 02/12/2026:

- Eidos main: https://github.com/Project-Holon/eidos
- SHA observado: f3c8433d06c32487f9453d8eac46cad5b27ba314
- Implementação Eidos de FS: https://github.com/Project-Holon/eidos/blob/f3c8433d06c32487f9453d8eac46cad5b27ba314/sdk/fs.c
- Boot Eidos: https://github.com/Project-Holon/eidos/blob/f3c8433d06c32487f9453d8eac46cad5b27ba314/docs/boot.md
- Contrato NitroSDK de FS_ReadFile: https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/fs/file/FS_ReadFile.html
- Contrato NitroSDK de FS_SeekFile: https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/fs/file/FS_SeekFile.html
- Contratos NitroSDK de FS_Init e tabelas: https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/fs/file/FS_Init.html e https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/fs/file/FS_GetTableSize.html

A regra de comportamento derivada da referência:
- FS_ReadFile devolve a quantidade efetivamente lida; no fim do arquivo, a leitura pode ser menor que a solicitada, e uma chamada no EOF devolve zero.
- FS_SeekFile calcula a posição com base no início, cursor atual ou fim; no NitroSDK, o resultado é limitado ao intervalo do arquivo. O comportamento TWL não deve ser confundido com o do NitroSDK.
- FS_GetLength e FS_GetPosition expõem comprimento e cursor em u32.
- FS_OpenFile usa caminho, FS_OpenFileFast usa File ID e FS_OpenFileDirect abre uma região; FS_CreateFileFromMemory abre um arquivo temporário.
- A assinatura C de FS_ReadFile usa comprimento s32 e devolve -1 em erro. O adaptador mantém Result tipado em Rust; a conversão para -1 pertence exclusivamente à futura borda C.

## Evidência de uso em Platinum

Na revisão de pret/pokeplatinum fixada em 79f40c44924565dc1e88a498db9728f633dabe01:
- src/pokemon.c abre poketool/personal/pms.narc, faz seek absoluto, lê 2 bytes e fecha.
- src/narc.c faz sequências de seek/leitura ao percorrer estruturas NARC.
- src/system.c usa FS_GetLength, lê o arquivo completo e verifica se a quantidade lida corresponde ao tamanho pedido.
- src/game_overlay.c usa carregamento assíncrono de overlay e espera pelo término antes de iniciar o overlay.

Esses callsites justificam fechar primeiro uma superfície síncrona correta e deixar explicitamente separada a futura camada assíncrona de overlays.

## Implementação Arkeon

O módulo novo arkeon_engine::nitro_fs_api é uma camada própria de comportamento, construída sobre:
- arkeon_engine::host_fs: leitura NitroFS, entrada FAT, regiões ROM e arquivos temporários em memória;
- arkeon_engine::host_fs_session: identidade da sessão, validação de handle e IDs públicos não reutilizados.

Operações disponíveis no adaptador:
- open_file(path), limitado nesta etapa ao espaço de caminhos do ROM principal;
- open_rom_file_id(file_id), somente para a FAT do ROM principal, sem a referência FSArchive do FSFileID completo;
- open_rom_range(start, end), janela contida numa única entrada FAT, não a operação ABI FS_OpenFileDirect;
- create_file_from_memory(bytes);
- read_file(handle, destination, requested_length);
- write_file(handle, source, requested_length), somente para arquivo temporário;
- seek_file(handle, signed_offset, origin), com clamp NitroSDK;
- get_length, get_position, close_file e contagem de arquivos abertos.

Os comprimentos assinados são validados antes de criar slices Rust. Um comprimento negativo ou maior que a capacidade do slice é um erro explícito, sem leitura/escrita fora dos limites. A leitura preserva a semântica de EOF curto. O seek calcula a posição em i128 e limita o resultado entre zero e o comprimento, evitando overflow aritmético.

O adaptador não afirma paridade completa com FS_OpenFileFast/FS_OpenFileDirect: ainda não há múltiplos FSArchive nem um FSFileID com ponteiro de archive/ID. A resolução de caminhos relativos e a mudança do diretório atual também precisam de contrato explícito antes de serem expostas como FS_OpenFile geral.

Os testes sintéticos cobrem:
1. leitura maior que o arquivo, leitura curta no EOF e retorno zero depois do EOF;
2. seek antes do início e depois do fim, em SET/CUR/END;
3. comprimento negativo e slice menor que o comprimento solicitado;
4. escrita limitada em memória e recusa de escrita no cartucho;
5. fechamento e rejeição de handles fechados.

## Associação com objetos FSFile do jogo

O módulo `arkeon_engine::nitro_fs_file_registry` agora mantém a tabela de associação entre:
- a identidade numérica do objeto FSFile fornecida pela futura borda C;
- o token `SessionFileHandle` da sessão hospedeira.

A API `NitroFsFileRegistry` oferece:
- `init_file(address)`: cria o estado lógico equivalente a FS_InitFile e rejeita a reutilização de objeto que ainda tem arquivo aberto;
- `open_file(address, path)` e `open_rom_file_id(address, file_id)`;
- `read_file`, `write_file`, `seek_file`, `get_length`, `get_position` e `close_file`;
- controle de duplicidade, estado inicializado/aberto e contagem de handles.

O endereço do FSFile é convertido para um número e usado somente como chave no HashMap. A camada não o desreferencia, não guarda ponteiro de host dentro da estrutura C e não altera flags/status/posições inline do objeto. A futura borda C terá que refletir os campos observáveis da ABI medida e converter os erros tipados para BOOL/`s32` de acordo com cada função.

Quatro testes sintéticos cobrem endereço nulo/não inicializado, associação/seek/read/close, abertura duplicada/reabertura e múltiplos FSFile independentes. A validação CI desta nova tabela ainda está pendente.

## Limite de ABI

Os módulos Rust **não** declaram FSFile, não escrevem bytes em estruturas do jogo e não exportam símbolos C NitroSDK. Os nomes open_file/open_file_fast/open_file_direct representam a semântica que será ligada à ABI depois que o layout verdadeiro de Platinum for medido.

O Eidos documenta FSFile 0x48 no build de Black/White. Platinum contém uma estrutura em src/overlay005/bdhc.c com um FSFile seguido pelo campo dummyAC; esse indício não basta para fixar o tamanho. O shim Nitro atual do Arkeon não contém FSFile/OSThreadQueue e o sparse checkout não traz os headers NitroSDK. Consulte HOST_FILE_SYSTEM_AUDIT.md. Nenhuma estrutura FSFile é inventada nesta etapa.

## Pendências

- medir sizeof/_Alignof/offsetof de FSFile de Platinum usando headers/flags apropriados;
- definir o layout de FSFile/flags/status conforme a medição Platinum, sem inserir ponteiros de host nele;
- exportar FS_InitFile, FS_OpenFile, FS_OpenFileFast, FS_OpenFileDirect, FS_ReadFile, FS_WriteFile, FS_SeekFile, FS_GetLength, FS_GetPosition e FS_CloseFile;
- ligar FS_Init(1), FS_GetTableSize e FS_LoadTable à Main Arena de Platinum;
- implementar o caminho assíncrono usado pelos overlays e sua espera conforme Nitro OS;
- conectar o serviço ao VFS privado/mods quando essa camada existir;
- executar cargo fmt, testes e Clippy; a validação CI deste incremento ainda está pendente.

A implementação nesta etapa é código novo do Arkeon. Eidos é a referência de comportamento, não fonte de código, assets ou subsistemas.

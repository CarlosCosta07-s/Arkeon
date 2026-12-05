# Resolução de grupos SDAT INFO GROUP

## Objetivo

O bloco INFO GROUP não contém File IDs FAT diretamente. Cada membro armazena um par `(tipo, índice)`, e o índice aponta para a tabela INFO correspondente. O resolvedor do Arkeon agora percorre essa relação até os bytes do recurso, sem copiar os dados.

## Tipos mapeados

| Tipo GROUP | Tabela INFO | Assinatura esperada |
|---:|---|---|
| `0x0700` | SEQ | `SSEQ` |
| `0x0803` | SEQARC | `SSAR` |
| `0x0601` | BANK | `SBNK` |
| `0x0402` | WAVEARC | `SWAR` |

A resolução executa, para cada membro:

1. Lê o tipo e o índice da entrada GROUP.
2. Converte o tipo para a tabela INFO correta.
3. Busca o registro INFO pelo índice, preservando a distinção entre índice INFO e File ID.
4. Extrai o File ID e acessa a entrada FAT/FILE.
5. Confere a assinatura do recurso antes de devolver os bytes emprestados.

Tipos GROUP ainda não mapeados resultam em erro explícito. O resolvedor não ignora silenciosamente membros desconhecidos nem presume que seu índice seja um File ID.

## API

- `SdatArchive::resolve_group(&SdatInfo, group_index)`
- `SdatGroupResource`: membro resolvido, com grupo, posição, categoria, índice INFO, File ID e bytes.
- `SdatGroupResourceKind`: categorias atualmente reconhecidas.
- `SdatGroupError`: erros de grupo ausente, tipo desconhecido, entrada INFO ausente, File ID ausente, FAT ausente ou assinatura incompatível.

A saída preserva a ordem original dos membros. Os bytes continuam emprestados do SDAT fornecido pelo chamador.

## Limites

Esta etapa resolve recursos declarados por INFO GROUP; ela não implementa o carregamento de heap de NitroSystem, os checkpoints de heap, a semântica de `NNS_SndArcLoadGroup`, callbacks, players, sequenciador ou mixer. Também não afirma que todos os tipos GROUP possíveis já estejam mapeados. A compatibilidade deve ser ampliada somente quando um tipo e seu contrato forem confirmados por fontes técnicas autorizadas e testes.

Os testes usam um SDAT sintético mínimo, sem dados do jogo. Eles exercitam a cadeia completa INFO GROUP → INFO SEQ → FAT → FILE para uma sequência SSEQ, além dos erros de grupo ausente, entrada INFO ausente, File ID FAT ausente, assinatura incompatível e tipo GROUP não suportado. Os quatro mapeamentos de tipo/tabela também são verificados. A fixture ainda não comprova a resolução ponta a ponta dos caminhos SSAR, SBNK e SWAR.

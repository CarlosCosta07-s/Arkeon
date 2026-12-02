# Overrides de membros NARC — Arkeon

## Referência e adaptação

A referência de comportamento consultada em 02/12/2026 é Project-Holon/eidos/main, SHA `cdcc39691aa5cbb82cc329162f247b4841106a0f`, documento [`docs/files.md`](https://github.com/Project-Holon/eidos/blob/cdcc39691aa5cbb82cc329162f247b4841106a0f/docs/files.md).

O comportamento adaptado ao Arkeon é:
- um mod pode substituir um NARC inteiro ou membros individuais;
- os membros individuais são identificados pelo índice numérico, com zeros à esquerda permitidos;
- um membro de camada posterior substitui o mesmo índice de uma camada anterior;
- um arquivo completo de camada posterior torna-se a nova base e descarta overrides de membros de camadas anteriores;
- membros podem ser acrescentados depois do último membro existente; lacunas não preenchidas permanecem vazias;
- conflitos duplicados dentro da mesma camada são recusados, sem escolher um arquivo silenciosamente.

O Eidos é referência de resultado e comportamento. O parser, empacotador, manifesto e VFS descritos abaixo são código e formatos próprios do Arkeon.

## Formato de mod do Arkeon

O manifesto opcional da raiz continua sendo `arkeon.mod`:

```ini
name = "Meu mod"
priority = 20
```

Prioridade maior vence. Em empate, a raiz montada por último vence.

Para substituir um membro do NARC NitroFS `a/0/1/6`, o mod contém:

```text
MeuMod/
  arkeon.mod
  a/
    0/
      1/
        6/
          12
          0013.nclr
```

O prefixo do nome precisa ser decimal. É aceito um nome sem extensão ou um nome com uma extensão simples, como `0013.nclr`; nomes não numéricos e nomes com extensões compostas, como `12.bin.bak`, são ignorados. O índice máximo aceito é 65534, pois a tabela BTAF não pode descrever mais de 65535 membros. Dois arquivos na mesma raiz que resultem no mesmo índice (por exemplo, `12` e `0012.bin`) provocam erro explícito.

Os caminhos e arquivos são canonicalizados e confinados à raiz do mod. Um link simbólico que escape da raiz é recusado.

## Resolução entre camadas

A resolução começa com o arquivo NARC da raiz de dados extraídos, se houver, e percorre mods em ordem crescente de prioridade e montagem. Um arquivo completo encontrado numa camada substitui a base atual e limpa os overrides acumulados antes daquela camada. O diretório de membros da camada, quando presente, é aplicado por índice. Mods seguintes continuam a aplicar substituições.

A implementação está em:
- `crates/engine/src/data_vfs.rs`: `DataVfs::resolve_narc_layers` e leitura segura dos membros;
- `crates/nds-format/src/narc.rs`: `NarcArchive::pack_members`;
- `crates/engine/src/host_fs.rs`: resolução dos overrides no serviço NitroFS e cache de imagens mescladas.

## Reconstrução e entrega ao jogo

O empacotador:
- refaz BTAF e os offsets relativos ao GMIF;
- preserva o chunk BTNF original, quando presente;
- remonta GMIF com os membros selecionados;
- alinha cada membro a quatro bytes e usa padding `0xFF`;
- mantém a contagem limitada a 65535 e valida overflow de tamanho/offset.

O serviço entrega o NARC mesclado em aberturas por caminho, File ID e extensão FAT completa. Uma subfaixa ROM estrita continua lendo os bytes físicos originais, para não alterar a semântica de leituras que dependem de offsets da imagem.

As imagens mescladas são mantidas por um cache de referências fracas indexado pelo caminho NitroFS. Cada handle aberto segura uma referência forte; quando todos os handles fecham, a imagem pode ser liberada. A sessão permite adicionar/remover/limpar roots e trocar a raiz de dados; cada mudança limpa o cache para novas aberturas. Handles já abertos mantêm a imagem ou stream anterior até close.

## Verificação

Os testes usam apenas NARC e ROM sintéticos criados em memória ou em diretórios temporários. Eles cobrem:
- reconstrução de NARC com membro substituído, membro adicional e lacuna vazia;
- preservação de BTNF, alinhamento e offsets BTAF;
- recusa de contagem acima do limite u16;
- precedência entre dados, mods e arquivo-base posterior;
- remoção de overrides anteriores quando um mod posterior substitui o NARC inteiro;
- nomes duplicados para o mesmo índice e índices fora do limite;
- entrega mesclada por caminho, File ID e faixa FAT completa;
- preservação de leituras de subfaixa física da ROM.

A CI da etapa anterior do VFS foi aprovada em Linux, Windows e Android arm64. A CI desta implementação de membros NARC ainda precisa concluir antes de a etapa ser considerada validada.

## Limites restantes

Ainda faltam interface de gerenciamento de mods, instalação/atualização de pacotes, formatos/conversores legíveis, archive guest arbitrário, integração completa com a tabela de archives do jogo e ABI C Nitro FS. Overrides de dados não equivalem a mods de código, hooks, eventos ou regras de gameplay; esses recursos exigem desenho e fronteiras de segurança próprias.

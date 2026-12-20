# Prova local de compilação C para host

## Estado

**Experimento local aprovado; ainda não integrado ao Arkeon.**

A finalidade deste experimento foi verificar se uma unidade pequena da descompilação poderia ser compilada como objeto nativo de PC sem utilizar compilador ARM ou modificar a fonte original.

## Unidade escolhida

- Fonte examinada: `pret/pokeplatinum/src/coins.c`.
- Cabeçalho correspondente: `include/coins.h`.
- Motivo da escolha: módulo pequeno, com seis funções de operações de moedas e sem chamadas diretas a renderização, áudio, registradores ou serviços de hardware.
- Dependências observadas na unidade: tipos escalares do SDK (`u16`, `u32`, `BOOL`), constantes booleanas e a macro de asserção `GF_ASSERT`.

## Ambiente e procedimento

- Compilador: Clang 17.0.0.
- Destino: objeto ELF x86-64 Linux.
- Foi criado um cabeçalho temporário de compatibilidade, apenas no diretório local `/tmp/arkeon-native-probe`, para declarar tipos escalares de largura fixa, booleanos e a macro de asserção exigida pela unidade.
- A compilação usou `-std=c11 -Wall -Wextra -Werror`.
- Um harness C temporário chamou as seis funções exportadas e verificou operações comuns: inicialização, leitura, alteração do saldo, adição, verificação de capacidade, subtração e limite máximo.

O resultado foi um objeto ELF x86-64 com os seis símbolos esperados (`Coins_Init`, `Coins_SetValue`, `Coins_GetValue`, `Coins_Add`, `Coins_CanAdd` e `Coins_Subtract`). `readelf` confirmou ELF64 para x86-64, e o harness terminou com `coins.c host probe: all assertions passed`.

O harness verificou inicialização para zero, definir e ler saldo, adicionar e subtrair, rejeitar subtração insuficiente, prever uma adição que ultrapassaria o limite e saturar uma adição em 50.000 moedas. A unidade e seu cabeçalho foram extraídos do ZIP apenas para o diretório temporário; nenhum arquivo da fonte foi adicionado ao Git.

## Limites do resultado

Este teste **não** significa que a fonte foi integrada ao Arkeon. Ele não foi executado na CI, não foi ligado ao runtime Rust e não demonstra compatibilidade do jogo completo.

O cabeçalho temporário foi uma camada mínima criada para a prova, não uma implementação certificada de NitroSDK. Ainda precisam ser confirmados:

- larguras, alinhamentos e convenções do ABI contra a versão correta do SDK;
- semântica exata de `GF_ASSERT` e demais macros;
- tipos e estruturas compartilhados em cada unidade selecionada;
- dependências reais de outros símbolos C;
- licença e permissão para integrar a fonte da descompilação.

Nenhum arquivo C, header, biblioteca ou dado da descompilação foi copiado para o repositório Arkeon. O experimento permaneceu fora do Git e não foi enviado à CI.

## Próximo passo

1. Manter `coins.c` como candidato de piloto.
2. Definir um contrato ABI independente no Arkeon, com teste de tamanho e alinhamento.
3. Limitar chamadas não seguras a uma fronteira FFI pequena, com wrappers seguros em Rust.
4. Só preparar integração automática da fonte externa após esclarecer a licença e os termos de uso.
5. Repetir o teste com um harness Rust/C reproduzível, usando uma dependência externa local e sem versioná-la.
6. Ler [COINS_UNIT_AUDIT.md](COINS_UNIT_AUDIT.md) antes de tratar a prova como candidata à integração: o pré-cabeçalho e o contrato de chamadas ainda estão pendentes.

## Nota sobre o repositório de referência

A árvore fornecida inclui um `AGENTS.md` que exige compreensão humana do trabalho e interações diretas com mantenedores, além de proibir postagem automatizada de PRs, issues ou comentários. Arkeon não alterou o repositório de referência nem automatizou qualquer interação com seus mantenedores.

# Auditoria da unidade candidata: Coins

## Escopo

Esta auditoria foi feita sobre o ZIP local `pokeplatinum-main.zip`, sem alterar o projeto de referência e sem copiar seus arquivos para Arkeon.

Arquivos examinados:
- `include/coins.h`
- `src/coins.c`
- `include/pch/global_pch.h`
- `include/global/assert.h`
- `meson.build`
- `src/scrcmd_coins.c`

## Dependências reais de compilação

`coins.h` declara as funções usando `u16`, `u32` e `BOOL`, mas não declara esses tipos. No build de referência, eles chegam pelo pré-cabeçalho global:

- `meson.build` define `c_pch: 'include/pch/global_pch.h'`;
- `global_pch.h` inclui `<nitro.h>` antes de incluir os headers de jogo;
- o mesmo pré-cabeçalho ativa o modo Thumb e inclui `<nnsys.h>`, além dos headers de asserção e configuração;
- o build do executável aplica `PM_KEEP_ASSERTS`.

Portanto, `coins.c` é pequeno em dependências de lógica, mas **não é uma unidade C autossuficiente**. A primeira prova Clang usou declarações temporárias de tipos e booleanos como shim porque os headers reais do NitroSDK não acompanham o ZIP na forma necessária para uma compilação host independente.

O shim de teste também implementou `GF_ASSERT` com `assert()`. Isso confirma apenas a compilação da expressão e a interrupção em falha no harness; não replica a rotina `ErrorHandling_AssertFail` nem o ciclo de vida de erro do jogo.

## Chamadores examinados

`src/scrcmd_coins.c` liga parte das operações ao sistema de scripts:
- leitura e gravação do saldo usam `Coins_GetValue`, `Coins_Add` e `Coins_Subtract`;
- o comando de verificação de capacidade chama `Coins_CanAdd`;
- `ScrCmd_AddCoins` chama `Coins_Add` diretamente e não consulta o retorno da função.

Isso significa que não basta portar as seis funções isoladamente: precisamos entender quais scripts precedem a adição e quais intervalos de valor são permitidos.

## Caso de borda reproduzido

Com o shim temporário utilizado na prova (`u16 = uint16_t`), foi executado um caso adicional:

| Operação | Resultado |
| --- | ---: |
| Saldo inicial | 40.000 |
| Tentativa consultada por `Coins_CanAdd(40.000, 30.000)` | `FALSE` |
| Chamada direta a `Coins_Add(40.000, 30.000)` | `TRUE` |
| Saldo observado após a chamada | 4.464 |

A soma intermediária ultrapassa a faixa de 16 bits; a conversão de volta para `u16` ocorre antes da comparação subsequente com `MAX_COINS`. Assim, o teste de saturação não vê o valor matemático original.

Este é um comportamento observado na compilação com o shim de tipos da prova. **Não foi corrigido**: antes de decidir se é um bug, uma restrição conhecida ou um caso inalcançável, é necessário mapear os scripts que chamam o comando e os limites de seus argumentos. Um port fiel não deve substituir essa semântica por uma versão “mais correta” sem evidência.

## Consequências para a integração host

1. Os tipos e convenções vindos do NitroSDK precisam de um contrato explícito; não basta declarar aliases por conveniência.
2. `GF_ASSERT` precisa de uma política host documentada, incluindo falha e diagnóstico; o `assert()` temporário não é a implementação final.
3. O grafo de chamadas de script deve ser examinado antes de integrar `Coins_Add`.
4. Os casos de truncamento de 16 bits precisam entrar nos testes de equivalência caso a unidade seja autorizada para integração.
5. A prova local de compilação continua sendo apenas uma prova de viabilidade, não uma confirmação de ABI oficial nem de comportamento completo.

A fonte upstream não é copiada para o Git do Arkeon: o script obtém a revisão autorizada no diretório local ignorado `external/pokeplatinum`. O crate `arkeon-pokeplatinum` compila diretamente `src/coins.c` e inclui `include/coins.h` desse checkout. O wrapper C, a shim Nitro mínima e a fronteira Rust são código do Arkeon; a implementação de moedas permanece identificada como trabalho upstream do pret. Nenhum dado extraído de ROM é usado pelo crate.

# Contrato ABI C/Rust do Arkeon

## Objetivo

Este documento define a fronteira inicial para compilar unidades C como código nativo do host e chamá-las a partir do runtime Rust.

O crate `arkeon-ffi-probe` é uma prova automatizada do mecanismo. Sua unidade C é sintética e original; não é código de Pokémon Platinum.

## Regras da fronteira

1. Estruturas compartilhadas usam `#[repr(C)]` em Rust e `struct` equivalentes em C.
2. Tipos compartilhados devem ter largura fixa: `u8/u16/u32/u64` e os equivalentes `uint8_t/uint16_t/uint32_t/uint64_t`.
3. Não atravessam a ABI Rust `String`, `Vec`, referências Rust, trait objects, enums sem representação explícita, closures ou `bool`.
4. Propriedade de memória não atravessa a fronteira no piloto. O ponteiro de estado permanece emprestado durante a chamada e não pode ser armazenado pelo código C.
5. A função C retorna códigos de status inteiros. Exceções, unwinding e panic não atravessam a ABI.
6. O código `unsafe` fica concentrado no módulo privado `ffi`. O restante do crate nega `unsafe_code`.
7. Tamanho, alinhamento e offsets são consultados no compilador C e comparados com os valores medidos por Rust em testes.
8. Cada chamada futura precisa documentar ponteiros, mutabilidade, duração, alinhamento, ownership, códigos de erro e comportamento em overflow.

## Implementação de referência

A fixture usa uma estrutura de 8 bytes com:
- um `uint32_t` no offset 0;
- um `uint16_t` no offset 4;
- um `uint16_t` no offset 6.

O C aplica uma soma verificada ao acumulador. O wrapper seguro Rust converte o status retornado em `Result`. O C inclui `_Static_assert` para detectar alteração inesperada no layout.

O build usa o crate `cc` como dependência apenas de build. Ele respeita o compilador e o alvo definidos pelo ambiente Cargo. A CI executa a fixture, os testes do crate de formatos e o Clippy em Linux x64 e Windows x64; para Android arm64, instala o Android NDK LTS r30 (`30.0.16248370`) e executa `cargo test --no-run --locked --target aarch64-linux-android -p arkeon-ffi-probe -p arkeon-cartridge --all-targets`, compilando e ligando os dois conjuntos de testes sem executá-los.

## Comandos

```bash
cargo test -p arkeon-ffi-probe --all-targets
cargo clippy -p arkeon-ffi-probe --all-targets -- -D warnings
```

## Limites

Esta prova confirma que o Arkeon consegue compilar uma unidade C original, chamar uma função C a partir de Rust e comparar o layout dos tipos. Os testes são executados em Linux x64 e Windows x64; os binários de teste do crate ABI e do crate de formatos também são compilados e ligados para Android arm64, mas não são executados em dispositivo. Ela não valida ABI do NitroSDK, estruturas reais do jogo, convenções de chamada Metrowerks, símbolos externos nem integração de `coins.c`.

A unidade real de jogo permanece fora do repositório até que os termos de uso e a permissão de integração estejam esclarecidos.
